use super::apply_init;
use crate::AdoptError;
use crate::Ownership;
use crate::build_output;
use crate::scaffold::Applied;
use crate::scaffold::FileKind;
use crate::scaffold::ScaffoldFile;
use crate::scaffold::apply::apply_scaffold;
use crate::scaffold::entries;
use crate::scaffold::plan::ENVRC_CONTENT;
use crate::scaffold::plan::devcontainer_json;
use crate::scaffold::plan::generated_patterns;
use crate::scaffold::plan::plan_init_files;
use crate::scaffold::plan::validate_init_module;
use crate::scaffold::plan::{Deployments, plan_init_files_at};
use crate::scaffold::with_header;
use crate::scaffold::workflow::CONSUMER_WORKFLOW_OWNER;
use crate::scaffold::workflow::CONSUMER_WORKFLOW_PATH;
use crate::scaffold::workflow::CONSUMER_WORKFLOW_PIN;
use crate::scaffold::workflow::CONSUMER_WORKFLOW_REPO;
use crate::scaffold::workflow::CiProvider;
use crate::scaffold::workflow::render_consumer_caller;
use crate::source_tree::empty_configs;
use dx_module_bazel::{IgnoredDirs, RULES_DX};
use dx_path::state::{DX_DIR, LOCAL_DIR};
#[cfg(unix)]
use dx_testing::CommandExt as _;
use serde_json::{Value, from_str};
use std::env;
use std::fs;
#[cfg(unix)]
use std::process::Command;

#[test]
fn envrc_scaffold_adds_the_managed_bin_without_running_dx() {
    let files = plan_init_files("demo").expect("init plans");
    let envrc = files
        .iter()
        .find(|file| file.path == ".envrc")
        .expect("envrc scaffold");
    assert!(envrc.content.ends_with(ENVRC_CONTENT));
    assert!(envrc.content.contains("PATH_add .cache/dx/bin\n"));
    assert!(envrc.content.contains("watch_file .cache/dx/current\n"));
    assert!(!envrc.content.contains("tools/dx"));
}

#[cfg(unix)]
#[test]
fn envrc_adds_the_managed_bin_without_running_the_pinned_dx() {
    let scratch = dx_test_scratch::tempdir("dx-adopt-envrc-");
    let root = scratch.path();
    fs::create_dir_all(root.join("tools")).expect("tools");
    fs::write(root.join(".envrc"), ENVRC_CONTENT).expect("envrc");
    let stub = root.join("tools/dx");
    dx_testing::executable_script(&stub, "#!/bin/sh\ntouch dx-ran\n");
    let script = "PATH_add() { PATH=\"$PWD/$1:$PATH\"; export PATH; }\nwatch_file() { :; }\n. ./.envrc\ns=$?\nprintf %s \"$PATH\"\nexit $s";
    let output = Command::new("/bin/sh")
        .arg("-c")
        .arg(script)
        .current_dir(root)
        .env("PATH", "/fake/bin")
        .run_output()
        .expect("sh runs");
    let path = String::from_utf8_lossy(&output.stdout).into_owned();
    let dx_ran = root.join("dx-ran").exists();
    scratch.close().expect("cleanup");
    dx_testing::assert_success(&output);
    assert!(path.ends_with("/.cache/dx/bin:/fake/bin"), "{path}");
    assert!(!dx_ran);
}

#[test]
fn devcontainer_scaffold_is_pinned_and_thin() {
    let files = plan_init_files("demo").expect("init plans");
    let scaffold = files
        .iter()
        .find(|file| file.path == ".devcontainer/devcontainer.json")
        .expect("devcontainer scaffold");
    assert_eq!(scaffold.content, devcontainer_json(RULES_DX));
    let parsed: Value = from_str(&scaffold.content).expect("valid JSON");
    let image = parsed["image"].as_str().expect("image string");
    let (_, digest) = image
        .split_once("@sha256:")
        .expect("image pinned by digest");
    assert_eq!(digest.len(), 64, "{image}");
    for (feature, _) in parsed["features"].as_object().expect("features") {
        let (_, version) = feature.rsplit_once(':').expect("feature version");
        assert_eq!(version.split('.').count(), 3, "exact version: {feature}");
    }
    assert!(parsed.get("name").is_none());
    assert!(parsed["customizations"].is_null());
    assert!(
        parsed["mounts"][0]
            .as_str()
            .expect("cache mount")
            .contains("type=volume")
    );
}

#[cfg(unix)]
#[test]
fn devcontainer_setup_needs_only_bazel() {
    let parsed: Value = from_str(&devcontainer_json(RULES_DX)).expect("valid JSON");
    let scratch = dx_test_scratch::tempdir("dx-adopt-devcontainer-setup-");
    let root = scratch.path();
    let bin = root.join("bin");
    fs::create_dir_all(&bin).expect("bin");
    dx_testing::executable_script(
        &bin.join("bazel"),
        "#!/bin/sh\nprintf '%s\\n' \"$@\" > args\n",
    );
    let output = Command::new("/bin/sh")
        .arg("-c")
        .arg(parsed["postCreateCommand"].as_str().expect("command"))
        .current_dir(root)
        .env("PATH", &bin)
        .run_output()
        .expect("sh runs");
    dx_testing::assert_success(&output);
    let args = fs::read_to_string(root.join("args")).expect("bazel ran");
    scratch.close().expect("cleanup");
    assert_eq!(
        args.lines().collect::<Vec<_>>(),
        ["run", dx_families::DX, "--", "sync"]
    );
}

fn root_builds(files: &[(&str, &str)]) -> Vec<(String, FileKind)> {
    let scratch = dx_test_scratch::tempdir("dx-adopt-root-build-");
    for &(path, text) in files {
        fs::write(scratch.path().join(path), text).expect("file");
    }
    let plan = plan_init_files_at(scratch.path(), "demo", None, Deployments::InBuildFiles)
        .expect("init plans");
    scratch.close().expect("cleanup");
    plan.into_iter()
        .filter(|file| file.path == "BUILD.bazel")
        .map(|file| (file.content, file.kind))
        .collect()
}

#[test]
fn init_writes_a_root_build_once_when_there_is_none() {
    assert_eq!(
        root_builds(&[("README.md", "hi\n")]),
        [(
            with_header(Ownership::Once, "BUILD.bazel", ""),
            FileKind::WriteOnce
        )]
    );
}

#[test]
fn staged_release_consumer_is_a_generate_fixed_point() {
    let template_path = env::var("DX_CONSUMER_TEMPLATE").expect("template path");
    let lib_path = env::var("DX_CONSUMER_LIB").expect("lib path");
    let template = fs::read_to_string(template_path).expect("template");
    let scratch = dx_test_scratch::tempdir("dx-adopt-consumer-");
    let root = scratch.path();
    fs::create_dir_all(root.join("src")).expect("src dir");
    fs::write(root.join("BUILD.bazel"), &template).expect("root build");
    let _: u64 = fs::copy(lib_path, root.join("src/lib.rs")).expect("lib");
    fs::write(
        root.join("MODULE.bazel"),
        "module(name = \"dx_release_consumer\")\nbazel_dep(name = \"rules_dx\", version = \"0.0.0\")\n",
    )
    .expect("module");
    let files = plan_init_files_at(root, "dx_release_consumer", None, Deployments::InBuildFiles)
        .expect("plan");
    apply_scaffold(root, &files, &mut Applied::default()).expect("apply");
    assert_eq!(
        fs::read_to_string(root.join("BUILD.bazel")).expect("build"),
        template,
        "init rewrote the root BUILD.bazel"
    );
    let planned = dx_generate::plan(root, &empty_configs(), &mut || {
        crate::detected(&crate::SourceTree::changing(root))
    })
    .expect("generate");
    assert!(
        crate::unlocked_manifests(&crate::SourceTree::changing(root))
            .expect("unlocked")
            .manifests
            .is_empty(),
        "generate would seed a lock file"
    );
    let hubs = crate::plan_lock_hubs(&crate::SourceTree::changing(root)).expect("lock hubs");
    assert!(hubs.edit.is_none(), "generate would wire lock labels");
    for entry in &planned {
        let target = root.join(entry.0);
        fs::create_dir_all(target.parent().expect("parent")).expect("mkdir");
        fs::write(target, entry.1).expect("write generated file");
    }
    let gazelle = dx_testing::env_file("DX_GAZELLE");
    let repo_root = format!("-repo_root={}", root.display());
    let dir = root.to_string_lossy().into_owned();
    let run =
        dx_testing::run(&gazelle, &[repo_root.as_str(), dir.as_str()], &[]).expect("gazelle runs");
    dx_testing::assert_success(&run);
    assert_eq!(
        fs::read_to_string(root.join("BUILD.bazel")).expect("build"),
        template,
        "gazelle rewrote the root BUILD.bazel"
    );
    scratch.close().expect("cleanup");
}

#[test]
fn init_keeps_an_existing_root_build() {
    assert_eq!(
        root_builds(&[("BUILD", "")]),
        Vec::<(String, FileKind)>::new()
    );
    assert_eq!(
        root_builds(&[("BUILD.bazel", "")]),
        Vec::<(String, FileKind)>::new()
    );
}

#[test]
fn init_plans_one_empty_root_build_next_to_sources() {
    let builds = root_builds(&[("main.py", "print(1)\n")]);
    assert_eq!(builds.len(), 1);
    assert!(!builds[0].0.contains("exports_files(["));
}

#[test]
fn apply_init_writes_absent_only_and_refuses_existing() {
    let scratch = dx_test_scratch::tempdir("dx-adopt-init-");
    let root = scratch.path().to_path_buf();
    fs::create_dir_all(&root).expect("tmp");
    let first = entries(|sink| apply_init(&root, "demo", sink)).expect("init");
    assert!(first.iter().any(|item| item == ".gitattributes"));
    fs::write(root.join(".envrc"), "custom\n").expect("custom");
    let second = entries(|sink| apply_init(&root, "demo", sink)).expect("init again");
    assert!(second.iter().any(|item| item == "refused:.envrc"));
    assert_eq!(
        fs::read_to_string(root.join(".envrc")).expect("read"),
        "custom\n"
    );
    scratch.close().expect("cleanup");
}

#[test]
fn gitattributes_is_written_once() {
    let scratch = dx_test_scratch::tempdir("dx-adopt-editor-files-");
    let root = scratch.path().to_path_buf();
    fs::create_dir_all(&root).expect("tmp");
    let first = entries(|sink| apply_init(&root, "demo", sink)).expect("init");
    assert!(first.iter().any(|item| item == ".gitattributes"));
    fs::write(root.join(".gitattributes"), "mine\n").expect("custom");
    let second = entries(|sink| apply_init(&root, "demo", sink)).expect("init again");
    assert!(second.iter().any(|item| item == "refused:.gitattributes"));
    assert_eq!(
        fs::read_to_string(root.join(".gitattributes")).expect("read"),
        "mine\n"
    );
    scratch.close().expect("cleanup");
}

fn with_attribute(attributes: &str, attribute: &str, value: &str, paths: &[&str]) -> Vec<String> {
    let scratch = dx_test_scratch::tempdir("dx-adopt-attributes-");
    dx_testing::write(&scratch.path().join(".gitattributes"), attributes);
    dx_test_git::paths_with_attribute(scratch.path(), attribute, value, paths)
}

#[test]
fn scaffolded_attributes_mark_only_generated_files() {
    let generated = [
        "MODULE.bazel.lock",
        "services/api/uv.lock",
        "services/api/poetry.lock",
        "infra/.terraform.lock.hcl",
        "third_party/ocaml/app.opam.locked",
    ];
    let by_hand = [
        ".bazelrc",
        "BUILD.bazel",
        "MODULE.bazel",
        "services/api/pyproject.toml",
        "third_party/BUILD.bazel",
        "vcpkg.json",
    ];
    let paths = [&generated[..], &by_hand[..]].concat();
    for (provider, gitlab) in [
        (CiProvider::Github, &[][..]),
        (CiProvider::Gitlab, &generated[..]),
    ] {
        let scratch = dx_test_scratch::tempdir("dx-adopt-generated-");
        let files = plan_init_files_at(
            scratch.path(),
            "demo",
            Some(provider),
            Deployments::InBuildFiles,
        )
        .expect("plan");
        let attributes = &files
            .iter()
            .find(|file| file.path == ".gitattributes")
            .expect("gitattributes")
            .content;
        assert_eq!(
            with_attribute(attributes, "linguist-generated", "true", &paths),
            generated
        );
        assert_eq!(
            with_attribute(attributes, "gitlab-generated", "set", &paths),
            gitlab
        );
    }
}

#[test]
fn rules_dx_marks_its_own_lock_files() {
    let attributes =
        fs::read_to_string(dx_testing::env_file("DX_GITATTRIBUTES")).expect("attributes");
    let names: Vec<String> = generated_patterns()
        .iter()
        .map(|pattern| pattern.replace('*', "app"))
        .collect();
    let generated: Vec<&str> = names.iter().map(String::as_str).collect();
    let paths = [generated.as_slice(), &[".bazelrc", "MODULE.bazel"]].concat();
    assert_eq!(
        with_attribute(&attributes, "linguist-generated", "true", &paths),
        generated
    );
}

#[test]
fn scaffolded_eol_and_indent_rules_match_the_formatters() {
    let files = plan_init_files("demo").expect("init plans");
    let text = |path: &str| {
        files
            .iter()
            .find(|file| file.path == path)
            .expect(path)
            .content
            .clone()
    };
    let attributes = text(".gitattributes");
    for line in [
        "* text=auto eol=lf",
        "*.bat text eol=crlf",
        "*.cmd text eol=crlf",
        "*.ps1 text eol=crlf",
    ] {
        assert!(attributes.lines().any(|row| row == line), "{line}");
    }
}

#[test]
fn init_module_names_are_lowercase_module_shaped() {
    assert_eq!(validate_init_module("").expect("default"), "my_project");
    for valid in ["demo", "my_project", "a.b-c_d", "x"] {
        assert_eq!(
            validate_init_module(valid).expect("valid"),
            valid,
            "{valid}"
        );
    }
    for hostile in [
        "MyApp",
        "UPPER",
        "-lead",
        "has space",
        "with/slash",
        "with\nnewline",
        "with\"quote",
        "semi;colon",
    ] {
        assert!(
            validate_init_module(hostile).is_err(),
            "{hostile:?} must not be a module"
        );
        assert!(
            plan_init_files(hostile).is_err(),
            "{hostile:?} must not plan"
        );
    }
    assert_eq!(
        validate_init_module("9lives").expect("leading digit"),
        "9lives"
    );
    assert_eq!(
        validate_init_module("Bad Name").unwrap_err().to_string(),
        "invalid module name for dx init: \"Bad Name\": module names start with [a-z0-9] and use [a-z0-9._-] only"
    );
}

#[test]
fn init_module_names_never_become_the_workflow_owner() {
    let uses = format!(
        "uses: {CONSUMER_WORKFLOW_OWNER}/{CONSUMER_WORKFLOW_REPO}/{CONSUMER_WORKFLOW_PATH}@{CONSUMER_WORKFLOW_PIN}"
    );
    for module in ["demo", "my_project", "a.b-c_d"] {
        let files = plan_init_files(module).expect("init plans");
        let ci = files
            .iter()
            .find(|file| file.path == ".github/workflows/ci.yml")
            .expect("ci scaffold");
        assert_eq!(ci.content, render_consumer_caller(), "{module}");
        let line = ci
            .content
            .lines()
            .find(|line| line.trim_start().starts_with("uses:"))
            .expect("caller has a uses line");
        assert_eq!(line.trim(), uses, "{module}");
        assert!(
            !line.contains(module),
            "module name must not guess the workflow owner: {line}"
        );
    }
}

#[test]
fn repo_bazel_ignores_dx_state_and_keeps_what_the_user_wrote() {
    let repo_bazel = |seed: Option<&str>| {
        let scratch = dx_test_scratch::tempdir("dx-init-repo-bazel-");
        let root = scratch.path();
        if let Some(text) = seed {
            fs::write(root.join("REPO.bazel"), text).expect("seed");
        }
        let files: Vec<ScaffoldFile> = plan_init_files("demo")
            .expect("plan")
            .into_iter()
            .filter(|file| file.kind == FileKind::RepoBazel)
            .collect();
        let mut applied = Applied::default();
        apply_scaffold(root, &files, &mut applied).expect("apply");
        let text = fs::read_to_string(root.join("REPO.bazel")).expect("read");
        (text, applied.refused, IgnoredDirs::read(root))
    };
    let own = "# mine\nrepo(default_visibility = [\"//visibility:private\"])\n";
    let listed = "ignore_directories([\"vendor\"])\n";
    for seed in [None, Some(own), Some(listed)] {
        let (text, refused, ignored) = repo_bazel(seed);
        assert!(refused.is_empty(), "{text}");
        let ignored = ignored.expect("reads");
        for dir in [LOCAL_DIR, "node_modules", "web/app/node_modules"] {
            assert!(ignored.ignores(dir), "{dir}: {text}");
        }
        assert!(!ignored.ignores(DX_DIR), "{text}");
        assert_eq!(ignored.ignores("vendor"), seed == Some(listed), "{text}");
        assert!(seed != Some(own) || text.starts_with(own), "{text}");
    }
    let covered = "ignore_directories([\"**/node_modules\", \".cache\"])\n";
    assert_eq!(repo_bazel(Some(covered)).0, covered);
    let computed = "ignore_directories(DIRS)\n";
    let (text, refused, _ignored) = repo_bazel(Some(computed));
    assert_eq!(
        (text.as_str(), refused),
        (computed, vec!["REPO.bazel".to_owned()])
    );
    assert!(build_output::IGNORE_LINES.contains(&format!("/{LOCAL_DIR}/").as_str()));
}

#[test]
fn apply_init_writes_nothing_for_invalid_modules() {
    for hostile in ["Bad Name", "../evil", "with\nnewline"] {
        let scratch = dx_test_scratch::tempdir("dx-adopt-init-reject-");
        let root = scratch.path().to_path_buf();
        fs::write(root.join("sentinel"), "stay").expect("sentinel");
        assert!(
            entries(|sink| apply_init(&root, hostile, sink)).is_err(),
            "{hostile:?} must fail"
        );
        let mut entries: Vec<String> = Vec::new();
        for entry in fs::read_dir(&root).expect("read") {
            entries.push(
                entry
                    .expect("entry")
                    .file_name()
                    .to_string_lossy()
                    .into_owned(),
            );
        }
        assert_eq!(entries, vec!["sentinel".to_owned()], "{hostile:?}");
        scratch.close().expect("cleanup");
    }
}

#[test]
fn apply_scaffold_refuses_a_file_parent_before_writing() {
    let scratch = dx_test_scratch::tempdir("dx-adopt-file-parent-");
    let root = scratch.path().to_path_buf();
    fs::write(root.join(".vscode"), "file\n").expect("blocker");
    let mut applied = Applied::default();
    let err = apply_init(&root, "demo", &mut applied).expect_err("file parent refused");
    assert_eq!(
        err,
        AdoptError::NotADirectory {
            path: ".vscode".to_owned()
        }
    );
    assert_eq!(err.to_string(), ".vscode is not a directory");
    assert_eq!(applied, Applied::default());
    let names: Vec<String> = fs::read_dir(&root)
        .expect("read")
        .map(|res| {
            res.expect("entry")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    assert_eq!(names, vec![".vscode".to_owned()]);
    scratch.close().expect("cleanup");
}

#[test]
fn a_failed_apply_reports_only_the_files_it_wrote() {
    let unwritable = "n".repeat(300);
    for (last, fails_on_write, written) in [
        ("taken", false, vec![]),
        (unwritable.as_str(), true, vec!["first", "sub/second"]),
    ] {
        let scratch = dx_test_scratch::tempdir("dx-adopt-failed-apply-");
        let root = scratch.path();
        fs::create_dir_all(root.join("taken")).expect("directory in the way");
        fs::write(root.join("outdated"), "old\n").expect("outdated");
        let files = ["first", "sub/second", last, "outdated"].map(|path| ScaffoldFile {
            content: "text\n".to_owned(),
            kind: FileKind::Generated,
            path: path.to_owned(),
        });
        let mut applied = Applied::default();
        let error = apply_scaffold(root, &files, &mut applied).expect_err("one file fails");
        assert_eq!(
            matches!(error, AdoptError::WriteFile { .. }),
            fails_on_write,
            "{error:?}"
        );
        let on_disk: Vec<String> = files
            .iter()
            .filter(|file| {
                fs::read_to_string(root.join(&file.path)).is_ok_and(|text| text == file.content)
            })
            .map(|file| file.path.clone())
            .collect();
        assert_eq!(on_disk, written, "{error:?}");
        assert_eq!(applied.wrote, written, "{error:?}");
        assert!(applied.refused.is_empty(), "{applied:?}");
    }
}

#[test]
fn init_leaves_existing_files_untouched() {
    let scratch = dx_test_scratch::tempdir("dx-adopt-shared-collision-");
    let root = scratch.path().join("root");
    fs::create_dir_all(&root).expect("root");
    fs::write(root.join(".envrc"), "mine\n").expect("handwritten");
    let init = entries(|sink| apply_init(&root, "demo", sink)).expect("init");
    assert!(init.contains(&"refused:.envrc".to_owned()), "{init:?}");
    assert!(init.contains(&".gitattributes".to_owned()), "{init:?}");
    assert_eq!(fs::read_to_string(root.join(".envrc")).unwrap(), "mine\n");
    scratch.close().expect("cleanup");
}

#[test]
fn scaffolded_commands_use_the_name_the_workspace_gives_rules_dx() {
    let labels = |module: &str| {
        let dir = dx_test_scratch::tempdir("dx-adopt-renamed-");
        fs::write(dir.path().join("MODULE.bazel"), module).expect("module");
        let files = plan_init_files_at(
            dir.path(),
            "demo",
            Some(CiProvider::Github),
            Deployments::InBuildFiles,
        )
        .expect("plan");
        [
            ".devcontainer/devcontainer.json",
            ".github/workflows/dx-update.yml",
        ]
        .map(|path| {
            files
                .iter()
                .find(|file| file.path == path)
                .expect("scaffold")
                .content
                .clone()
        })
    };
    let plain = labels("bazel_dep(name = \"rules_dx\", version = \"1.0.0\")\n");
    let renamed =
        labels("bazel_dep(name = \"rules_dx\", version = \"1.0.0\", repo_name = \"dx\")\n");
    assert_ne!(renamed, plain);
    assert_eq!(
        renamed,
        plain.map(|text| text.replace("@rules_dx//", "@dx//"))
    );
}
