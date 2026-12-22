extern crate alloc;

use alloc::collections::BTreeMap;
use core::str;
use dx_plan::args::parse_with;
use dx_test_scratch::{TempDir, tempdir};
use dx_testing::CommandExt as _;
use dx_testing::{dx_binary, env_file, resolve_runfiles};
use dx_testing::{read, write};
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

struct Out {
    code: i32,
    stderr: String,
}

fn dx(root: &Path, home: &Path, args: &[&str]) -> Out {
    dx_with_env(root, home, args, &[])
}

fn dx_with_env(root: &Path, home: &Path, args: &[&str], env: &[(&str, &str)]) -> Out {
    let bin = dx_binary();
    let path = dx_testing::fake_generate_bazel_path(
        &home.parent().expect("base").join("fake-bin"),
        &env_file("DX_FAKE_GENERATE"),
    );
    let mut command = Command::new(bin);
    let output = dx_testing::hermetic_env(&mut command, home)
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
        .args(args)
        .arg("--workspace")
        .arg(root)
        .current_dir(root)
        .env("GIT_CEILING_DIRECTORIES", home.parent().expect("base"))
        .envs(env.iter().copied())
        .run_output()
        .unwrap_or_else(|error| panic!("spawn dx: {error}"));
    Out {
        code: output.status.code().unwrap_or(-1),
        stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
    }
}

fn tree(dir: &Path, root: &Path, out: &mut BTreeMap<PathBuf, Vec<u8>>) {
    for entry in fs::read_dir(dir).expect("read_dir") {
        let path = entry.expect("entry").path();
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
        "dx.toml",
        "security.toml",
        "license.toml",
        "ruff.toml",
        "biome.json",
        "rustfmt.toml",
        "eslint.config.js",
    ] {
        assert!(!root.join(file).exists(), "init wrote {file}");
    }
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
fn init_apply_works_with_the_agent_json_default() {
    let agent = |name: &str| (name == "CLAUDECODE").then(|| "1".to_owned());
    let words = ["init", "--apply"];
    let invocation = parse_with(&words, &agent).expect("init --apply parses under an agent");
    assert_eq!(invocation.output.name(), "text", "dx {words:?}");
    let (_guard, root, home) = setup("adopt-agent");
    let json = dx_with_env(
        &root,
        &home,
        &["init", "--apply", "--output=json"],
        &[("CLAUDECODE", "1")],
    );
    assert_eq!(json.code, 2i32, "{}", json.stderr);
}

#[test]
fn init_in_an_existing_module() {
    let (_guard, root, home) = setup("adopt-existing");
    let module = "module(name = \"app\")\n";
    write(&root.join("MODULE.bazel"), module);
    write(&root.join("BUILD.bazel"), "");
    init(&root, &home);
    assert_eq!(read(&root.join("MODULE.bazel")), module);
    assert!(!root.join("dx.toml").exists(), "init wrote dx.toml");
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
    let built = module
        .split("bazel_dep(name = \"rules_dx\", version = \"")
        .nth(1)
        .and_then(|rest| rest.split('"').next())
        .expect("MODULE.bazel pins rules_dx")
        .to_owned();
    let older = "0.0.0-older";
    write(&module_file, module.replace(&built, older));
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
    let out = dx(&root, &home, &["config"]);
    assert_eq!(out.code, 0i32, "{}", out.stderr);
    let after = generated();
    assert_eq!(before, after);
    for (path, bytes) in &after {
        let text = str::from_utf8(bytes).expect("utf-8");
        assert!(!text.trim().is_empty(), "{} is empty", path.display());
    }
    let paths: Vec<String> = after.keys().map(|path| dx_path::posix(path)).collect();
    assert_eq!(paths, [".dx/bazelrc"]);
}

#[test]
fn init_leaves_polyglot_locks_untouched_and_is_idempotent() {
    let (_guard, root, home) = setup("adopt-polyglot");
    let names = [
        "Cargo.toml",
        "Cargo.lock",
        "package.json",
        "pnpm-lock.yaml",
        "pyproject.toml",
        "uv.lock",
    ];
    let mut originals = BTreeMap::new();
    for name in names {
        let rel = env::var(format!(
            "DX_POLYGLOT_{}",
            name.replace(['.', '-'], "_").to_uppercase()
        ))
        .unwrap_or_else(|_| panic!("missing path for {name}"));
        let text = fs::read(resolve_runfiles(&rel)).expect("read fixture");
        fs::write(root.join(name), &text).expect("stage fixture");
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
    assert_eq!(before, snapshot(&root));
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
    let after = snapshot(&root);
    let changed: Vec<_> = after
        .iter()
        .filter(|&(path, bytes)| !path.starts_with(".cache/dx") && before.get(path) != Some(bytes))
        .map(|(path, _)| path)
        .collect();
    assert!(
        before.keys().eq(after.keys()) && changed.is_empty(),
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

#[test]
fn a_home_registry_never_reaches_the_lock_and_a_workspace_registry_stays() {
    let mirror = "common --registry=file:///mirror\n";
    let private = "common --registry=file:///private\n";
    for (name, workspace_rc, words, written) in [
        ("mirror", "", &["lock"][..], false),
        ("mirror-generate", "", &["generate", "--apply"][..], false),
        ("private", private, &["lock"][..], true),
        (
            "private-generate",
            private,
            &["generate", "--apply"][..],
            true,
        ),
    ] {
        let (_guard, root, home) = setup(&format!("adopt-registry-{name}"));
        write(&root.join("MODULE.bazel"), "module(name = \"app\")\n");
        write(&root.join("BUILD.bazel"), "");
        write(&root.join("MODULE.bazel.lock"), "{}\n");
        write(&root.join(".bazelrc"), workspace_rc);
        write(&home.join(".bazelrc"), mirror);
        let log = home.join("bazel.log");
        write(&log, "");
        let log_path = log.display().to_string();
        let out = dx_with_env(
            &root,
            &home,
            words,
            &[("BAZEL_TEST", ""), ("DX_FAKE_BAZEL_LOG", &log_path)],
        );
        let updates = read(&log).contains("--lockfile_mode=update");
        assert_eq!(updates, written, "{name}: {}", out.stderr);
        let line = format!("{}:1", home.join(".bazelrc").display());
        assert_eq!(
            out.stderr.contains(&line),
            !written,
            "{name}: {}",
            out.stderr
        );
        if !written {
            assert_eq!(out.code, 1i32, "{name}: {}", out.stderr);
        }
        assert_eq!(read(&root.join("MODULE.bazel.lock")), "{}\n", "{name}");
        assert_eq!(read(&root.join(".bazelrc")), workspace_rc, "{name}");
    }
}
