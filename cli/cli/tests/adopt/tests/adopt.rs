extern crate alloc;

use alloc::collections::{BTreeMap, BTreeSet};
use core::str;
use dx_test_scratch::{TempDir, tempdir};
use dx_testing::CommandExt as _;
use dx_testing::cli::{events_of_kind, json_events};
use dx_testing::{dx_binary, env_file, resolve_runfiles};
use dx_testing::{read, write};
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

struct Out {
    code: i32,
    stderr: String,
    stdout: String,
}

fn dx(root: &Path, home: &Path, args: &[&str]) -> Out {
    dx_with_env(root, home, args, &[])
}

fn dx_command(root: &Path, home: &Path, args: &[&str]) -> Command {
    let bin = dx_binary();
    let path = dx_testing::fake_generate_bazel_path(
        &home.parent().expect("base").join("fake-bin"),
        &env_file("DX_FAKE_GENERATE"),
    );
    let mut command = Command::new(bin);
    let _configured = dx_testing::hermetic_env(&mut command, home)
        .env("PATH", path)
        .env(
            "DX_UV_BIN",
            home.parent()
                .expect("base")
                .join("fake-bin")
                .join(dx_path::host::host_filename("uv")),
        )
        .env(
            "DX_UV_PYTHON",
            home.parent()
                .expect("base")
                .join("fake-bin")
                .join(dx_path::host::host_filename("python")),
        )
        .env("DX_RELEASE_BASE_URL", dx_testing::http::release_base())
        .args(args)
        .args(
            if args.starts_with(&["init"]) && args.contains(&"--apply") {
                dx_testing::cli::host_license_args()
            } else {
                Vec::new()
            },
        )
        .arg("--workspace")
        .arg(root)
        .current_dir(root)
        .env(
            "GIT_CEILING_DIRECTORIES",
            env::join_paths([home, root].map(|dir| dir.parent().expect("base"))).expect("ceilings"),
        );
    command
}

fn dx_with_env(root: &Path, home: &Path, args: &[&str], env: &[(&str, &str)]) -> Out {
    let output = dx_command(root, home, args)
        .envs(env.iter().copied())
        .run_output()
        .unwrap_or_else(|error| panic!("spawn dx: {error}"));
    Out {
        code: output.status.code().unwrap_or(-1),
        stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
        stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
    }
}

fn tree(dir: &Path, root: &Path, out: &mut BTreeMap<PathBuf, Vec<u8>>) {
    for entry in fs::read_dir(dir).expect("read_dir") {
        let path = entry.expect("entry").path();
        if path == root.join(".cache") {
            continue;
        }
        if path.is_dir() {
            tree(&path, root, out);
        } else {
            let rel = path.strip_prefix(root).expect("under root").to_path_buf();
            drop(out.insert(rel, fs::read(&path).expect("read")));
        }
    }
}

fn snapshot(root: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut out = BTreeMap::new();
    tree(root, root, &mut out);
    out
}

fn changed_paths(
    before: &BTreeMap<PathBuf, Vec<u8>>,
    after: &BTreeMap<PathBuf, Vec<u8>>,
) -> BTreeSet<PathBuf> {
    before
        .keys()
        .chain(after.keys())
        .filter(|&path| before.get(path) != after.get(path))
        .cloned()
        .collect()
}

fn setup(name: &str) -> (TempDir, PathBuf, PathBuf) {
    let guard = tempdir(name);
    let base = guard.path().to_path_buf();
    let home = base.join("home");
    let root = base.join("app");
    fs::create_dir_all(&home).expect("home");
    fs::create_dir_all(&root).expect("root");
    (guard, root, home)
}

fn init(root: &Path, home: &Path) {
    let out = dx(root, home, &["init", "--apply"]);
    assert_eq!(out.code, 0i32, "{}", out.stderr);
}

#[test]
fn init_in_an_empty_dir() {
    let (_guard, root, home) = setup("adopt-empty");
    init(&root, &home);
    for file in [
        "MODULE.bazel",
        ".bazelversion",
        "AGENTS.md",
        ".github/workflows/ci.yml",
    ] {
        assert!(root.join(file).is_file(), "missing {file}");
    }
    for file in [
        "security.toml",
        "license.toml",
        "ruff.toml",
        "rustfmt.toml",
        "eslint.config.js",
    ] {
        assert!(!root.join(file).exists(), "init wrote {file}");
    }
    assert!(root.join("biome.json").is_file(), "init writes JSON files");
    assert!(
        read(&root.join(".gitignore"))
            .lines()
            .any(|line| line == "/biome.json"),
        "git ignores the biome.json that dx made"
    );
    assert!(
        read(&root.join(".bazelversion")).starts_with("devhusdk/"),
        "a fresh consumer pins the patched Bazel"
    );
    let check = dx(&root, &home, &["init"]);
    assert_eq!(check.code, 0i32, "{}", check.stderr);
    let before = snapshot(&root);
    init(&root, &home);
    assert_eq!(before, snapshot(&root));
}

#[test]
fn init_prints_one_patch_line_and_next_steps_after_generate() {
    let (_guard, root, home) = setup("adopt-output-order");
    let out = dx(&root, &home, &["init", "--apply"]);
    assert_eq!(out.code, 0i32, "{}", out.stderr);
    let lines: Vec<&str> = out.stderr.lines().collect();
    assert!(
        !lines.iter().any(|line| line.contains(".patch")),
        "{}",
        out.stderr
    );
    let patched = lines
        .iter()
        .position(|line| line.ends_with(" patch files to third_party/rules_dx/"))
        .expect("one line for the patches");
    let first_step = lines
        .iter()
        .position(|line| line.starts_with("next: "))
        .expect("next steps");
    assert!(patched < first_step, "{}", out.stderr);
}

#[test]
fn init_lists_the_imports_that_generate_cannot_place() {
    let (_guard, root, home) = setup("adopt-unresolved");
    let env = [("DX_FAKE_UNRESOLVED", "Acme.Tools")];
    let out = dx_with_env(&root, &home, &["init", "--apply"], &env);
    assert_eq!(out.code, 0i32, "{}{}", out.stdout, out.stderr);
    assert!(
        out.stdout.contains("unresolved import Acme.Tools"),
        "{}{}",
        out.stdout,
        out.stderr
    );
    assert!(
        !out.stderr.contains("unresolved import Acme.Tools"),
        "{}",
        out.stderr
    );
    let generated = dx_with_env(&root, &home, &["generate", "--apply"], &env);
    assert_ne!(generated.code, 0i32, "{}", generated.stdout);
    assert!(
        generated
            .stderr
            .contains("Generation failed:\nunresolved import Acme.Tools"),
        "{}",
        generated.stderr
    );
}

#[test]
fn init_maps_the_imports_that_a_locked_wheel_holds() {
    let (_guard, root, home) = setup("adopt-mapped");
    write(
        &root.join("MODULE.bazel"),
        "module(name = \"app\")\nuv = use_extension(\"@rules_py//uv:extensions.bzl\", \"uv\")\nuv.project(hub_name = \"pypi\", lock = \"//:uv.lock\", pyproject = \"//:pyproject.toml\")\nuse_repo(uv, \"pypi\")\n",
    );
    write(&root.join("BUILD.bazel"), "");
    write(
        &root.join("pyproject.toml"),
        "[project]\nname = \"app\"\nversion = \"1\"\n",
    );
    write(
        &root.join("uv.lock"),
        "version = 1\n[[package]]\nname = \"markdown-it-py\"\nversion = \"1\"\nsource = { path = \"markdown.whl\" }\n",
    );
    let mut wheel = dx_archive::ZipWriter::new();
    wheel
        .add_file("markdown_it/__init__.py", b"", 0o644)
        .expect("adds");
    fs::write(root.join("markdown.whl"), wheel.finish().expect("finishes")).expect("writes");
    let env = [("DX_FAKE_UNRESOLVED", "markdown_it")];
    let out = dx_with_env(&root, &home, &["init", "--apply"], &env);
    assert_eq!(out.code, 0i32, "{}{}", out.stdout, out.stderr);
    assert_eq!(
        read(&root.join("BUILD.bazel")),
        "# gazelle:resolve python markdown_it @pypi//markdown_it_py\n"
    );
    assert!(
        !out.stdout.contains("unresolved import"),
        "{}{}",
        out.stdout,
        out.stderr
    );
}

#[test]
fn init_copies_project_settings_when_generate_fails() {
    let (_guard, root, home) = setup("adopt-failed-generate");
    fs::create_dir_all(root.join("lib")).expect("lib");
    write(
        &root.join("lib/Lib.csproj"),
        "<Project Sdk=\"Microsoft.NET.Sdk\"><PropertyGroup><TargetFramework>net10.0</TargetFramework><Nullable>disable</Nullable></PropertyGroup></Project>",
    );
    write(
        &root.join("lib/BUILD.bazel"),
        "csharp_library(\n    name = \"lib\",\n)\n",
    );
    let imported = "{\"manifest\":\"Directory.Packages.props\",\"unmoved\":[],\"attributes\":{\"lib\":[{\"name\":\"nullable\",\"on\":{\"every\":[\"csharp_library\"]},\"value\":\"disable\"}]}}";
    let env = [
        ("DX_FAKE_GAZELLE", "missing-gazelle"),
        ("DX_FAKE_IMPORT", imported),
    ];
    let out = dx_with_env(&root, &home, &["init", "--apply"], &env);
    assert_ne!(out.code, 0i32, "{}{}", out.stdout, out.stderr);
    assert!(
        read(&root.join("lib/BUILD.bazel")).contains("nullable = \"disable\""),
        "{}{}",
        out.stdout,
        out.stderr
    );
}

#[test]
fn init_apply_streams_events_in_an_agent_session() {
    let (_guard, root, home) = setup("adopt-agent");
    let agent = [("CLAUDECODE", "1")];
    let first = dx_with_env(&root, &home, &["init", "--apply"], &agent);
    assert_eq!(first.code, 0i32, "{}", first.stderr);
    let events = json_events(&first.stdout);
    assert_eq!(events[0]["event"], "command_started");
    let phases: Vec<&str> = events_of_kind(&events, "phase_finished")
        .iter()
        .filter_map(|event| event["phase"].as_str())
        .collect();
    assert_eq!(phases, ["files", "import", "generate"]);
    assert_eq!(events_of_kind(&events, "command_finished").len(), 1usize);
    let finished = events.last().expect("last event");
    assert_eq!(finished["event"], "command_finished");
    assert_eq!(finished["exit_code"], 0i32);
}

#[test]
fn init_in_an_existing_module() {
    let (_guard, root, home) = setup("adopt-existing");
    let module = "module(name = \"app\")\n";
    write(&root.join("MODULE.bazel"), module);
    write(&root.join("BUILD.bazel"), "");
    init(&root, &home);
    assert_eq!(read(&root.join("MODULE.bazel")), module);
    let check = dx(&root, &home, &["init"]);
    assert_eq!(check.code, 0i32, "{}", check.stderr);
}

#[test]
fn init_keeps_existing_module_and_bazelrc_stanzas() {
    let (_guard, root, home) = setup("adopt-stanzas");
    let module = "module(name = \"app\")\n\nbazel_dep(name = \"rules_cc\", version = \"0.1.1\")\n\ncc_deps = use_extension(\"@rules_cc//cc:extensions.bzl\", \"cc_deps\")\n";
    let bazelrc = "build --jobs=7\ncommon --enable_bzlmod\n";
    write(&root.join("MODULE.bazel"), module);
    write(&root.join("BUILD.bazel"), "");
    write(&root.join(".bazelrc"), bazelrc);
    init(&root, &home);
    assert_eq!(read(&root.join("MODULE.bazel")), module);
    let after = read(&root.join(".bazelrc"));
    assert!(after.contains(bazelrc), "{after}");
    let before = snapshot(&root);
    init(&root, &home);
    assert_eq!(before, snapshot(&root));
}

#[test]
fn upgrade_moves_an_older_pin_to_this_dx() {
    let (_guard, root, home) = setup("adopt-upgrade");
    init(&root, &home);
    let stub_args = root.parent().expect("base").join("bazel-args");
    let stub_args_text = stub_args.display().to_string();
    let env = [
        ("DX_FAKE_BAZEL_LOG", stub_args_text.as_str()),
        ("DX_FAKE_BAZEL_MOD_ONLY", "1"),
    ];
    let module_file = root.join("MODULE.bazel");
    let module = read(&module_file);
    let built = pinned_version(&root);
    let older_module = [("\"", "\""), ("rules_dx-", ""), ("/v", "/")]
        .into_iter()
        .fold(module.clone(), |text, (before, after)| {
            text.replace(
                &format!("{before}{built}{after}"),
                &format!("{before}0.0.0-older{after}"),
            )
        });
    write(&module_file, older_module);
    let check = dx_with_env(&root, &home, &["upgrade", "--to", &built], &env);
    assert_eq!(check.code, 1i32, "{}", check.stderr);
    assert!(check.stderr.contains("upgrade_pending"), "{}", check.stderr);
    let kept = || {
        let mut files = BTreeMap::new();
        for rel in [".bazelrc", ".gitignore", ".dx/bazelrc"] {
            drop(files.insert(PathBuf::from(rel), fs::read(root.join(rel)).expect(rel)));
        }
        files
    };
    let before = kept();
    let apply = dx_with_env(&root, &home, &["upgrade", "--to", &built, "--apply"], &env);
    assert_eq!(apply.code, 0i32, "{}", apply.stderr);
    assert_eq!(before, kept());
    assert_eq!(read(&module_file), module);
    let calls = read(&stub_args);
    assert!(calls.contains("mod deps --lockfile_mode="), "{calls}");
    assert!(!calls.contains(" run "), "{calls}");
}

#[test]
fn fresh_clone_regenerates_dx_on_first_command() {
    let (_guard, root, home) = setup("adopt-fresh-clone");
    init(&root, &home);
    let dot_dx = root.join(".dx");
    let generated = || {
        let mut files = BTreeMap::new();
        tree(&dot_dx, &root, &mut files);
        files.retain(|path, _| !path.starts_with(".cache/dx"));
        files
    };
    let before = generated();
    assert!(
        before.contains_key(Path::new(".dx/bazelrc")),
        "{:?}",
        before.keys()
    );
    for entry in fs::read_dir(&dot_dx).expect("read .dx") {
        let path = entry.expect("entry").path();
        if path.is_dir() {
            fs::remove_dir_all(&path).expect("remove dir");
        } else {
            fs::remove_file(&path).expect("remove file");
        }
    }
    let out = dx(&root, &home, GENERATE);
    assert_eq!(out.code, 0i32, "{}", out.stderr);
    let after = generated();
    assert_eq!(before, after);
    for (path, bytes) in &after {
        let text = str::from_utf8(bytes).expect("utf-8");
        assert!(!text.trim().is_empty(), "{} is empty", path.display());
    }
    let paths: Vec<String> = after.keys().map(|path| dx_path::posix(path)).collect();
    assert_eq!(paths, [".dx/.gitattributes", ".dx/bazelrc"]);
}

#[test]
fn init_leaves_polyglot_locks_untouched_and_is_idempotent() {
    let (_guard, root, home) = setup("adopt-polyglot");
    let names = [
        "Cargo.toml",
        "Cargo.lock",
        "crates/api/Cargo.toml",
        "crates/support/Cargo.toml",
        "crates/worker/Cargo.toml",
        "package.json",
        "pnpm-lock.yaml",
        "pyproject.toml",
        "uv.lock",
    ];
    let mut originals = BTreeMap::new();
    for name in names {
        let rel = env::var(format!(
            "DX_POLYGLOT_{}",
            name.replace(['.', '-', '/'], "_").to_uppercase()
        ))
        .unwrap_or_else(|_| panic!("missing path for {name}"));
        let text = fs::read(resolve_runfiles(&rel)).expect("read fixture");
        let staged = root.join(name);
        fs::create_dir_all(staged.parent().expect("parent")).expect("fixture dir");
        fs::write(staged, &text).expect("stage fixture");
        drop(originals.insert(name, text));
    }
    init(&root, &home);
    for (name, text) in &originals {
        assert_eq!(
            &fs::read(root.join(name)).expect("read"),
            text,
            "init changed {name}"
        );
    }
    let before = snapshot(&root);
    init(&root, &home);
    let changed = changed_paths(&before, &snapshot(&root));
    assert!(changed.is_empty(), "second init changed {changed:?}");
    let check = dx(&root, &home, &["init"]);
    assert_eq!(check.code, 0i32, "{}", check.stderr);
}

fn assert_init_is_idempotent_beside(name: &str, text: &str) {
    let (_guard, root, home) = setup(&format!("adopt-lang-{}", name.replace('.', "-")));
    write(&root.join(name), text);
    init(&root, &home);
    assert_eq!(read(&root.join(name)), text, "init changed {name}");
    assert!(
        root.join("MODULE.bazel").is_file(),
        "{name}: no MODULE.bazel"
    );
    let before = snapshot(&root);
    init(&root, &home);
    let changed = changed_paths(&before, &snapshot(&root));
    assert!(
        changed.is_empty(),
        "{name}: second init changed {changed:?}"
    );
    let check = dx(&root, &home, &["init"]);
    assert_eq!(check.code, 0i32, "{name}: {}", check.stderr);
}

#[test]
fn init_is_idempotent_beside_the_manifest_of_one_language() {
    for (name, text) in [
        (
            "Cargo.toml",
            "[package]\nname = \"app\"\nversion = \"0.1.0\"\nedition = \"2024\"\n",
        ),
        (
            "package.json",
            "{\n  \"name\": \"app\",\n  \"version\": \"0.1.0\",\n  \"private\": true\n}\n",
        ),
        (
            "pyproject.toml",
            "[project]\nname = \"app\"\nversion = \"0.1.0\"\nrequires-python = \">=3.12\"\n",
        ),
    ] {
        assert_init_is_idempotent_beside(name, text);
    }
}

const MIRROR: &str = "common --registry=file:///mirror\n";
const PRIVATE: &str = "common --registry=file:///private\n";
const USER_IMPORT: &str = "try-import %workspace%/user.bazelrc\n";
const GENERATE: &[&str] = &["generate", "--apply"];

fn dx_logged(root: &Path, home: &Path, words: &[&str]) -> (Out, String) {
    let log = home.join("bazel.log");
    write(&log, "");
    let log_path = log.display().to_string();
    let env = [("BAZEL_TEST", ""), ("DX_FAKE_BAZEL_LOG", log_path.as_str())];
    let out = dx_with_env(root, home, words, &env);
    (out, read(&log))
}

fn without_dx_state(root: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut files = snapshot(root);
    files.retain(|path, _| !path.starts_with(".cache/dx") && !path.starts_with(".dx"));
    files
}

fn locked_module(root: &Path) {
    write(&root.join("MODULE.bazel"), "module(name = \"app\")\n");
    write(&root.join("BUILD.bazel"), "");
    write(&root.join("MODULE.bazel.lock"), "{}\n");
}

fn pinned_version(root: &Path) -> String {
    read(&root.join("MODULE.bazel"))
        .split("bazel_dep(name = \"rules_dx\", version = \"")
        .nth(1)
        .and_then(|rest| rest.split('"').next())
        .expect("MODULE.bazel pins rules_dx")
        .to_owned()
}

#[test]
fn a_registry_of_one_machine_stops_dx_before_bazel_runs() {
    let config = "common:m --registry=file:///mirror\n";
    let with_config: &[&str] = &["generate", "--apply", "--", "--config=m"];
    for (name, home_rc, workspace_rc, user_rc, words, in_home) in [
        ("update", MIRROR, "", "", &["update", "--apply"][..], true),
        ("generate", MIRROR, "", "", GENERATE, true),
        ("config", config, "", "", with_config, true),
        ("user", "", USER_IMPORT, MIRROR, GENERATE, false),
        (
            "user-update",
            "",
            USER_IMPORT,
            MIRROR,
            &["update", "--apply"][..],
            false,
        ),
    ] {
        let (_guard, root, home) = setup(&format!("adopt-registry-{name}"));
        locked_module(&root);
        write(&root.join(".bazelrc"), workspace_rc);
        write(&root.join("user.bazelrc"), user_rc);
        write(&home.join(".bazelrc"), home_rc);
        let before = without_dx_state(&root);
        let (out, calls) = dx_logged(&root, &home, words);
        assert_eq!(out.code, 1i32, "{name}: {}", out.stderr);
        assert_eq!(calls, "", "{name}");
        let named = if in_home {
            home.join(".bazelrc")
        } else {
            root.join("user.bazelrc")
        };
        let line = format!("{}:1", named.display());
        assert!(out.stderr.contains(&line), "{name}: {}", out.stderr);
        assert!(!out.stderr.contains("file:///"), "{name}: {}", out.stderr);
        assert_eq!(before, without_dx_state(&root), "{name}");
    }
}

#[test]
fn a_registry_in_an_imported_file_stops_dx_only_when_git_ignores_the_file() {
    for (name, ignored) in [("shared", ""), ("ignored", "local.bazelrc\n")] {
        let (_guard, root, home) = setup(&format!("adopt-registry-git-{name}"));
        locked_module(&root);
        dx_test_git::init_main(&root, &home);
        write(&root.join(".gitignore"), ignored);
        write(&root.join(".bazelrc"), "import %workspace%/local.bazelrc\n");
        write(&root.join("local.bazelrc"), PRIVATE);
        let bin = home.parent().expect("base").join("fake-bin");
        let path = dx_test_git::path_with_git([bin]);
        let path_text = path.to_str().expect("utf-8 PATH");
        let env = [("BAZEL_TEST", ""), ("PATH", path_text)];
        let out = dx_with_env(&root, &home, &["update", "--apply"], &env);
        let line = format!("{}:1", root.join("local.bazelrc").display());
        let stops = !ignored.is_empty();
        assert_eq!(out.code, i32::from(stops), "{name}: {}", out.stderr);
        assert_eq!(out.stderr.contains(&line), stops, "{name}: {}", out.stderr);
    }
}

#[test]
fn init_works_in_a_folder_that_an_outer_repository_ignores() {
    let (_guard, root, home) = setup("adopt-ignored-workspace");
    let base = home.parent().expect("base");
    dx_test_git::init_main(base, &home);
    write(&base.join(".gitignore"), "/app/\n");
    let path = dx_test_git::path_with_git([base.join("fake-bin")]);
    let path_text = path.to_str().expect("utf-8 PATH");
    let ceiling = base.parent().and_then(Path::to_str).expect("utf-8 base");
    let env = [
        ("BAZEL_TEST", ""),
        ("GIT_CEILING_DIRECTORIES", ceiling),
        ("PATH", path_text),
    ];
    let out = dx_with_env(&root, &home, &["init", "--apply"], &env);
    assert_eq!(out.code, 0i32, "{}", out.stderr);
}

#[test]
fn a_registry_of_the_workspace_keeps_the_lock_refreshing() {
    for (name, words) in [
        ("update", &["update", "--apply"][..]),
        ("generate", GENERATE),
    ] {
        let (_guard, root, home) = setup(&format!("adopt-private-{name}"));
        locked_module(&root);
        write(&root.join(".bazelrc"), PRIVATE);
        write(&home.join(".bazelrc"), MIRROR);
        let (out, calls) = dx_logged(&root, &home, words);
        assert!(
            calls.contains("--lockfile_mode=update"),
            "{name}: {}",
            out.stderr
        );
        assert_eq!(read(&root.join(".bazelrc")), PRIVATE, "{name}");
    }
}

#[test]
fn an_upgrade_to_the_same_version_stops_before_it_refreshes_files() {
    let (_guard, root, home) = setup("adopt-registry-upgrade");
    init(&root, &home);
    let version = pinned_version(&root);
    write(&root.join("MODULE.bazel.lock"), "{}\n");
    write(&root.join(".bazelrc"), "");
    write(&home.join(".bazelrc"), MIRROR);
    let words = ["upgrade", "--to", version.as_str(), "--apply"];
    let (out, calls) = dx_logged(&root, &home, &words);
    assert_eq!(out.code, 1i32, "{}", out.stderr);
    let line = format!("{}:1", home.join(".bazelrc").display());
    assert!(out.stderr.contains(&line), "{}", out.stderr);
    assert_eq!(calls, "");
    assert_eq!(read(&root.join(".bazelrc")), "");
    assert_eq!(read(&root.join("MODULE.bazel.lock")), "{}\n");
}

#[test]
fn init_beside_a_home_registry_lists_the_central_one_and_refreshes_the_lock() {
    let (_guard, root, home) = setup("adopt-registry-init");
    init(&root, &home);
    let pin = read(&root.join(".bazelversion"));
    let (_other, repo, _) = setup("adopt-registry-init-old");
    locked_module(&repo);
    write(&repo.join(".bazelversion"), "devhusdk/9.0.0-dx1\n");
    write(&home.join(".bazelrc"), MIRROR);
    let (out, calls) = dx_logged(&repo, &home, &["init", "--apply"]);
    assert_eq!(out.code, 0i32, "{}", out.stderr);
    assert_eq!(read(&repo.join(".bazelversion")), pin);
    assert!(calls.contains("--lockfile_mode=update"), "{calls}");
    let rc = read(&repo.join(".bazelrc"));
    assert!(
        rc.contains("common --registry=https://bcr.bazel.build\n"),
        "{rc}"
    );
}

#[test]
fn init_keeps_the_registries_of_a_repo_that_lists_its_own() {
    let (_guard, root, home) = setup("adopt-registry-init-private");
    locked_module(&root);
    write(&root.join(".bazelrc"), PRIVATE);
    init(&root, &home);
    let rc = read(&root.join(".bazelrc"));
    assert_eq!(rc.matches("--registry").count(), 1, "{rc}");
    assert!(rc.contains(PRIVATE), "{rc}");
}

#[cfg(unix)]
mod terminal {
    use super::{dx_command, setup, snapshot};
    use dx_os_sys::{process, spawn, tty};
    use dx_test_scratch::KillOnDrop;
    use dx_test_wait::{child_exits, time_left};
    use std::ffi::OsStr;
    use std::fs::File;
    use std::io::{Read as _, Write as _};
    use std::os::unix::ffi::OsStrExt as _;
    use std::path::Path;

    struct Terminal {
        child: KillOnDrop,
        master: File,
        screen: String,
    }

    impl Terminal {
        fn init(root: &Path, home: &Path) -> Self {
            let (master, slave) = tty::open_pty().expect("pty");
            let stream = || {
                File::options()
                    .read(true)
                    .write(true)
                    .open(OsStr::from_bytes(slave.to_bytes()))
                    .expect("terminal")
            };
            let mut command = dx_command(root, home, &["init"]);
            let _configured = command
                .env("TERM", "xterm")
                .stdin(stream())
                .stdout(stream())
                .stderr(stream());
            for agent in ["CI", "CLAUDECODE", "NO_COLOR"] {
                let _removed = command.env_remove(agent);
            }
            spawn::in_terminal(&mut command, slave.clone());
            let child = KillOnDrop::new(command.spawn().expect("dx"));
            Self {
                child,
                master: File::from(master),
                screen: String::new(),
            }
        }

        fn answer(&mut self, question: &str, keys: &[u8]) {
            let mut chunk = [0u8; 4096];
            while !self.screen.contains(question) {
                let count = self.master.read(&mut chunk).unwrap_or(0);
                assert!(count > 0, "no {question:?} in:\n{}", self.screen);
                self.screen
                    .push_str(&String::from_utf8_lossy(&chunk[..count]));
            }
            self.screen.clear();
            self.master.write_all(keys).expect("keys");
        }

        fn exit(mut self) -> Option<i32> {
            let mut master = self.master;
            let drain = std::thread::spawn(move || {
                let mut chunk = [0u8; 4096];
                while master.read(&mut chunk).is_ok_and(|count| count > 0) {}
            });
            let status = child_exits(&mut self.child, time_left()).expect("dx exits");
            drain.join().expect("drain");
            status.code()
        }
    }

    #[test]
    fn init_asks_at_a_terminal() {
        let (_guard, root, home) = setup("adopt-terminal");
        let mut stopped = Terminal::init(&root, &home);
        stopped.answer("(arrows move, space", b" \r");
        stopped.answer("(arrows move, Enter", b"\x1b");
        assert_eq!(stopped.exit(), Some(130i32));
        assert!(snapshot(&root).is_empty());

        let mut ended = Terminal::init(&root, &home);
        ended.answer("(arrows move, space", b"");
        let pid = i32::try_from(ended.child.id()).expect("pid");
        process::signal(pid, 15i32).expect("signal");
        assert_eq!(ended.exit(), Some(143i32));
        assert!(snapshot(&root).is_empty());

        let mut finished = Terminal::init(&root, &home);
        finished.answer("(arrows move, space", b" \r");
        finished.answer("(arrows move, Enter", b"\x1b[B\r");
        finished.answer("after init?", b"no\ry\r");
        finished.answer("Write these files?", b"y\r");
        assert_eq!(finished.exit(), Some(0i32));
        assert!(root.join(".claude/settings.json").is_file());
        assert!(root.join(".gitlab-ci.yml").is_file());
        assert!(!root.join(".github").exists());
    }
}
