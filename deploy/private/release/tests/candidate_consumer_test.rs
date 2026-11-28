//! Builds a release candidate archive from the working tree and consumes it through a local
//! registry in a nested Bazel workspace, with no `rules_dx` override.

use std::path::{Path, PathBuf};

use dx_nested::compose::{
    llvm_override, rules_dx_from_source, rules_flutter_override, rules_py_override,
    rules_rust_override, windows_support_override, write_llvm_patches, write_root_patch_override,
    write_rules_py_patches, write_rules_rust_patches, write_windows_support_patches,
};
use dx_nested::{self as nested, Case};
use dx_release_tools::candidate::{
    Candidate, build_source_archive, file_url, source_archive_error, stage_local_registry,
};
use dx_testing::{Run, resolve_runfiles, rules_dx_source};

use release_consumer::{bazel, ok};

const VERSION: &str = "1.2.3-rc1";

const BUILD: &str = r#"load("@my_dx//core:defs.bzl", "dx_generated_policy")
load("@my_dx//rust:defs.bzl", "rust_binary", "rust_test")

rust_binary(
    name = "app",
    srcs = ["main.rs"],
)

rust_test(
    name = "app_test",
    size = "small",
    srcs = ["app_test.rs"],
)

dx_generated_policy(
    name = "policy",
    defaults = False,
    families = {
        "rust": {
            "format": ["rustfmt"],
            "lint": ["clippy"],
            "typecheck": ["rustc"],
        },
    },
    tier = "standard",
)
"#;

fn write(path: &Path, bytes: &[u8]) {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).unwrap_or_else(|error| panic!("mkdir {parent:?}: {error}"));
    }
    std::fs::write(path, bytes).unwrap_or_else(|error| panic!("write {path:?}: {error}"));
}

/// Commits the source tree in a scratch git dir that reuses a checkout's objects and index. Returns the scratch git dir and the commit.
fn snapshot_commit(root: &Path, scratch: &Path) -> (PathBuf, String) {
    let git = |dir: &Path, args: &[&str]| dx_test_scratch::git(dir, scratch, args).unwrap();
    let git_dir = scratch.join("snapshot.git");
    std::fs::create_dir_all(&git_dir).unwrap_or_else(|error| panic!("mkdir: {error}"));
    git(&git_dir, &["init", "--bare", "--quiet", "."]);
    write(&git_dir.join("info/exclude"), b"/bazel-*\n/.dx/\n/.git/\n");
    let tree_root = root.to_string_lossy().into_owned();
    git(&git_dir, &["config", "core.bare", "false"]);
    git(&git_dir, &["config", "core.worktree", tree_root.as_str()]);
    if root.join(".git").exists() {
        let paths = git(
            root,
            &[
                "rev-parse",
                "--path-format=absolute",
                "--git-path",
                "objects",
                "--git-path",
                "index",
            ],
        );
        let Some((objects, index)) = paths.split_once('\n') else {
            panic!("git rev-parse --git-path in {root:?} printed {paths:?}");
        };
        let index = index.trim();
        write(
            &git_dir.join("objects/info/alternates"),
            format!("{objects}\n").as_bytes(),
        );
        std::fs::copy(index, git_dir.join("index"))
            .unwrap_or_else(|error| panic!("copy {index}: {error}"));
        let ignored = git(
            &git_dir,
            &[
                "ls-files",
                "--cached",
                "--ignored",
                "--exclude-standard",
                "-z",
            ],
        );
        if !ignored.is_empty() {
            let list = scratch.join("ignored");
            write(&list, ignored.as_bytes());
            let from = format!("--pathspec-from-file={}", list.to_string_lossy());
            git(
                &git_dir,
                &[
                    "--literal-pathspecs",
                    "rm",
                    "--cached",
                    "--quiet",
                    from.as_str(),
                    "--pathspec-file-nul",
                ],
            );
        }
    }
    git(&git_dir, &["add", "-A"]);
    let tree = git(&git_dir, &["write-tree"]);
    let sha = git(&git_dir, &["commit-tree", tree.as_str(), "-m", "candidate"]);
    (git_dir, sha)
}

const GCC_BUILD: &str = r#"load("@my_dx//cc:defs.bzl", "cc_binary")

cc_binary(
    name = "app",
    srcs = ["main.cc"],
    tags = ["manual"],
)

cc_binary(
    name = "c_app",
    srcs = ["main.c"],
    tags = ["manual"],
)
"#;

/// Stages a registry for the archive and returns its guard and directory.
fn stage_registry(candidate: &Candidate, archive: &Path) -> (dx_test_scratch::TempDir, PathBuf) {
    let dir = dx_test_scratch::scratch("candidate-registry").unwrap();
    let registry = stage_local_registry(dir.path(), candidate, archive)
        .unwrap_or_else(|error| panic!("{error}"));
    (dir, registry)
}

/// Writes a consumer that reaches `rules_dx` only through the staged registry.
fn consumer(candidate: &Candidate, archive: &Path, registry: &Path) -> Case {
    let prefix = candidate.strip_prefix();
    let member = |rel: &str| {
        dx_deploy_tools::archive_read_member(archive, &format!("{prefix}/{rel}"))
            .unwrap_or_else(|error| panic!("archive {rel}: {error}"))
    };
    let case = nested::case("candidate_consumer");
    let root = case.root().to_path_buf();
    write(&root.join(".bazelversion"), &member(".bazelversion"));
    let mut rc: Vec<u8> = dx_testing::preset_rc()
        .replace("@rules_dx//", "@my_dx//")
        .into_bytes();
    rc.extend_from_slice(
        format!(
            "\ncommon --registry={}\ncommon --registry=https://bcr.bazel.build\n",
            file_url(registry)
        )
        .as_bytes(),
    );
    rc.extend_from_slice(release_consumer::WINDOWS_SYMLINKS.as_bytes());
    write(&root.join(".bazelrc"), &rc);
    let source = rules_dx_source().unwrap_or_else(|error| panic!("{error}"));
    // The nested server has no PATH, so the macOS python toolchain repo needs the root's
    // install_name_tool patch, as the hermetic and Apple consumers repeat it.
    let rules_python = write_root_patch_override(
        &root,
        &source,
        "rules_python",
        &release_consumer::RULES_PYTHON_SKIP,
    )
    .unwrap_or_else(|error| panic!("{error}"));
    let module = format!(
        "module(name = \"candidate_consumer\")\n\nbazel_dep(name = \"rules_dx\", version = \"{}\", repo_name = \"my_dx\")\n\ndx_licenses = use_extension(\"@my_dx//core:extensions.bzl\", \"dx_licenses\")\ndx_licenses.accept(ids = [\"visual-studio-build-tools\"])\n{}{}{}{}{}{}{}{}",
        candidate.version(),
        rules_dx_from_source("my_dx"),
        rules_py_override(),
        rules_flutter_override(),
        rules_rust_override(),
        llvm_override(),
        windows_support_override(),
        rules_python,
        release_consumer::apple_overrides(&source, &root),
    );
    assert!(!module.contains("module_name = \"rules_dx\""), "{module}");
    write_rules_py_patches(&root, &source).unwrap_or_else(|error| panic!("{error}"));
    write_rules_rust_patches(&root, &source).unwrap_or_else(|error| panic!("{error}"));
    write_llvm_patches(&root, &source).unwrap_or_else(|error| panic!("{error}"));
    write_windows_support_patches(&root, &source).unwrap_or_else(|error| panic!("{error}"));
    write(&root.join("MODULE.bazel"), module.as_bytes());
    case.use_lock("release_candidate");
    write(&root.join("BUILD.bazel"), BUILD.as_bytes());
    write(&root.join("main.rs"), b"fn main() {}\n");
    write(&root.join("app_test.rs"), b"#[test]\nfn passes() {}\n");
    write(&root.join("gcc/BUILD.bazel"), GCC_BUILD.as_bytes());
    write(
        &root.join("gcc/main.cc"),
        b"#include <iostream>\n\nint main() {\n  std::cout << \"gcc consumer\\n\";\n}\n",
    );
    write(
        &root.join("gcc/main.c"),
        b"#include <stdio.h>\n\nint main(void) {\n  puts(\"gcc c consumer\");\n  return 0;\n}\n",
    );
    case
}

fn dx(case: &Case, command: &str, extra: &[&str]) -> Run {
    let rel = std::env::var("DX_BIN").unwrap_or_else(|_| panic!("DX_BIN must name dx"));
    let workspace = case.root().to_string_lossy().into_owned();
    let home_dir = dx_test_scratch::scratch("candidate-home").unwrap();
    let home = home_dir.path().to_string_lossy().into_owned();
    let applets = dx_testing::env_files("DX_COREUTILS");
    let path = applets[0]
        .parent()
        .expect("applet directory")
        .to_string_lossy()
        .into_owned();
    let mut argv: Vec<&str> = vec![command, "--workspace", workspace.as_str()];
    argv.extend_from_slice(extra);
    let mut env = vec![("HOME", home.as_str()), ("PATH", path.as_str())];
    let bazel_sh = release_consumer::nested_env()
        .into_iter()
        .find(|(name, _)| *name == "BAZEL_SH")
        .map(|(_, value)| value);
    if let Some(bazel_sh) = bazel_sh.as_deref() {
        env.push(("BAZEL_SH", bazel_sh));
    }
    case.run(&resolve_runfiles(&rel), &argv, &env)
}

fn stage(name: &str) {
    release_consumer::stage("candidate_consumer_test", name);
}

/// Consumes the archive through the registry and checks what Bazel fetched.
fn assert_registry_consumer(candidate: &Candidate, archive: &Path, built_integrity: &str) {
    stage("stage registry");
    let (_registry_guard, registry) = stage_registry(candidate, archive);
    stage("nested case");
    let case = consumer(candidate, archive, &registry);

    stage("bazel build");
    ok(&bazel(&case, &["build", "//..."]), "build");
    stage("bazel test");
    ok(&bazel(&case, &["test", "//..."]), "test");
    stage("bazel mod");

    let explain = bazel(&case, &["mod", "explain", "rules_dx"]);
    ok(&explain, "mod explain");
    assert!(
        explain.stdout.contains(&format!("rules_dx@{VERSION}")),
        "{}",
        explain.combined()
    );

    let repo = bazel(&case, &["mod", "show_repo", "@my_dx"]);
    ok(&repo, "mod show_repo");
    let shown = repo.stdout.clone();
    let registry_url = file_url(&registry);
    let mirror = format!("{registry_url}/mirror/github.com/");
    for want in [
        built_integrity.to_owned(),
        candidate.strip_prefix(),
        mirror,
        format!("{registry_url}/modules/rules_dx/{VERSION}/MODULE.bazel"),
    ] {
        assert!(shown.contains(&want), "show_repo lacks {want:?}: {shown}");
    }

    stage("bazel info");
    let base = bazel(&case, &["info", "output_base"]);
    ok(&base, "info output_base");
    let fetched = Path::new(base.stdout.trim()).join("external/rules_dx+/MODULE.bazel");
    let staged = registry.join(format!("modules/rules_dx/{VERSION}/MODULE.bazel"));
    assert_eq!(
        std::fs::read(&fetched).unwrap_or_else(|error| panic!("{fetched:?}: {error}")),
        std::fs::read(&staged).unwrap_or_else(|error| panic!("{staged:?}: {error}")),
        "the fetched MODULE.bazel is not the staged registry file"
    );

    stage("dx fetch");
    ok(&dx(&case, "fetch", &["//..."]), "dx fetch");
    stage("dx test --offline");
    // `--offline` alone only refuses downloads; blocking every URL as well proves the test
    // run needs nothing `dx fetch` did not already put in the repository cache.
    let blocked = case.root().join("block_all_downloads.cfg");
    write(&blocked, b"block *\n");
    let downloader = format!("--downloader_config={}", blocked.display());
    ok(
        &dx(
            &case,
            "test",
            &["--offline", "//...", "--", downloader.as_str()],
        ),
        "dx test --offline",
    );

    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    {
        assert_gcc_consumer(&case);
        assert_swift_consumer(&case);
    }
}

/// Builds and tests `swift/tests/consumer` on BCR rules_swift.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
fn assert_swift_consumer(case: &Case) {
    stage("swift consumer");
    for file in ["BUILD.bazel", "Greet.swift", "GreetTests.swift"] {
        let text = dx_testing::read_runfiles(&format!("swift/tests/consumer/{file}"))
            .replace("@rules_dx//", "@my_dx//");
        write(&case.root().join("swift").join(file), text.as_bytes());
    }
    let module = dx_testing::read_text(
        &rules_dx_source()
            .unwrap_or_else(|error| panic!("{error}"))
            .join("MODULE.bazel"),
    );
    let version = module
        .split("bazel_dep(name = \"rules_swift\", version = \"")
        .nth(1)
        .and_then(|rest| rest.split('"').next())
        .expect("rules_swift version in MODULE.bazel");

    let explain = case.bazel(&["mod", "explain", "rules_swift"]);
    ok(&explain, "mod explain rules_swift");
    assert!(
        explain.stdout.contains(&format!("rules_swift@{version}")),
        "{}",
        explain.combined()
    );
    let extension = case.bazel(&[
        "mod",
        "show_extension",
        "@my_dx//swift:extensions.bzl%swift",
    ]);
    ok(&extension, "mod show_extension swift");
    assert!(
        extension.stdout.contains("dx_swift_linux_x86_64"),
        "{}",
        extension.combined()
    );
    ok(
        &case.bazel(&["test", "//swift:greet_tests", "--test_output=errors"]),
        "swift test",
    );
}

/// Builds with the hermetic GCC toolchain while host compilers on PATH fail.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
#[expect(
    clippy::disallowed_methods,
    reason = "tests run local programs under the Bazel test timeout"
)]
fn assert_gcc_consumer(case: &Case) {
    use std::os::unix::fs::PermissionsExt;

    let gcc_dir = dx_test_scratch::scratch("candidate-gcc-bin").unwrap();
    let bin = gcc_dir.path();
    for name in ["gcc", "g++", "cc", "c++"] {
        let path = bin.join(name);
        write(&path, b"#!/bin/sh\nexit 97\n");
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755))
            .unwrap_or_else(|error| panic!("chmod {path:?}: {error}"));
    }
    let path = format!("PATH={}", bin.display());
    let repo_env = format!("--repo_env={path}");
    let action_env = format!("--action_env={path}");
    let flags = [
        "--@my_dx//cc:compiler=gcc",
        repo_env.as_str(),
        action_env.as_str(),
    ];
    let with = |head: &[&'static str], target: &'static str| -> Vec<&str> {
        head.iter().copied().chain(flags).chain([target]).collect()
    };
    let root = bazel(case, &["info", "execution_root"]);
    ok(&root, "info execution_root");

    for (target, expected) in [
        ("//gcc:app", "gcc consumer\n"),
        ("//gcc:c_app", "gcc c consumer\n"),
    ] {
        ok(&bazel(case, &with(&["build"], target)), "gcc build");
        let files = bazel(case, &with(&["cquery", "--output=files"], target));
        ok(&files, "gcc cquery");
        let binary = Path::new(root.stdout.trim()).join(files.stdout.trim());
        let bytes = std::fs::read(&binary).unwrap_or_else(|error| panic!("{binary:?}: {error}"));
        let has = |needle: &str| bytes.windows(needle.len()).any(|w| w == needle.as_bytes());
        assert!(has("GCC: ("), "{binary:?} has no GCC comment");
        assert!(has("16.2.0"), "{binary:?} is not GCC 16.2.0");
        assert!(!has("clang version"), "{binary:?} was built by clang");

        let output = std::process::Command::new(&binary)
            .env_clear()
            .env("PATH", bin)
            .output()
            .unwrap_or_else(|error| panic!("run {binary:?}: {error}"));
        assert!(
            output.status.success(),
            "{binary:?} exited {:?}",
            output.status
        );
        assert_eq!(
            String::from_utf8_lossy(&output.stdout),
            expected,
            "{binary:?}"
        );
    }
}

#[test]
fn a_candidate_archive_builds_and_tests_a_registry_consumer() {
    let root = rules_dx_source().unwrap_or_else(|error| panic!("{error}"));
    let scratch_dir = dx_test_scratch::scratch("candidate-snapshot").unwrap();
    let scratch = scratch_dir.path();
    stage("snapshot commit");
    let (git_dir, sha) = snapshot_commit(&root, scratch);

    let candidate = Candidate::new(VERSION, &sha).unwrap_or_else(|error| panic!("{error}"));
    let archive = scratch.join("rules_dx.tar.gz");
    stage("build source archive");
    let built = build_source_archive(&git_dir, &candidate, &archive, None)
        .unwrap_or_else(|error| panic!("{error}"));
    stage("check source archive");
    source_archive_error(&archive, &git_dir, &candidate, None)
        .unwrap_or_else(|error| panic!("{error}"));

    assert_registry_consumer(&candidate, &archive, &built.integrity);
}
