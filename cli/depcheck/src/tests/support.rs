use crate::{cmd_consistency, cmd_usage, find_missing, find_unused};
use core::fmt::Write as _;
use dx_ecosystems::Language;
use dx_error::DxError;
use std::path::{Path, PathBuf};

pub(super) fn assert_unused_and_missing(
    eco: Language,
    unused: &[&str],
    missing: &[(&str, &str, usize)],
) {
    let base = testdata_root().join(eco_dir(eco)).join("mixed");
    let manifest = base.join(manifest_name(eco));
    let lock = base.join(lock_name(eco));
    assert_eq!(consistency(eco, "mixed"), 0);
    let unused_found = find_unused(eco, &manifest, &base, &[]).expect("unused");
    let names: Vec<&str> = unused_found.iter().map(|dep| dep.name.as_str()).collect();
    assert_eq!(names, unused);
    let missing_found = find_missing(eco, &manifest, &lock, &base, &[]).expect("missing");
    let got: Vec<(&str, &str, usize)> = missing_found
        .iter()
        .map(|dep| (dep.name.as_str(), dep.file.as_str(), dep.line))
        .collect();
    assert_eq!(got, missing);
}

fn lock_root(root: &Path, eco: Language) -> PathBuf {
    match eco {
        Language::Java | Language::Kotlin | Language::Scala => root.join("maven"),
        _ => root.join(eco_dir(eco)),
    }
}

pub(super) fn consistency(eco: Language, case: &str) -> i32 {
    let root = testdata_root();
    let man = root.join(eco_dir(eco)).join(case).join(manifest_name(eco));
    let lock = lock_root(&root, eco).join(case).join(lock_name(eco));
    let mut out = String::new();
    let mut err = String::new();
    exit_code(cmd_consistency(eco, &man, &lock, &mut out, &mut err))
}

pub(super) fn consistency_code(manifest: &Path, lock: &Path) -> i32 {
    let mut out = String::new();
    let mut err = String::new();
    exit_code(cmd_consistency(
        Language::Dart,
        manifest,
        lock,
        &mut out,
        &mut err,
    ))
}

fn eco_dir(eco: Language) -> &'static str {
    match eco {
        Language::Rust => "rust",
        Language::Python => "python",
        Language::Js => "js",
        Language::Ts => "ts",
        Language::Go => "go",
        Language::Java => "java",
        Language::Kotlin => "kotlin",
        Language::Scala => "scala",
        Language::Csharp => "csharp",
        Language::Fsharp => "fsharp",
        Language::Cc => "cc",
        Language::Ruby => "ruby",
        Language::Perl => "perl",
        Language::Zig => "zig",
        Language::Julia => "julia",
        Language::Dart => "dart",
        Language::Php => "php",
        Language::Elixir => "elixir",
        Language::Erlang => "erlang",
        Language::Fortran => "fortran",
        Language::Dlang => "d",
        Language::Haskell => "haskell",
        Language::Swift => "swift",
        Language::Powershell => "powershell",
        Language::Lua => "lua",
        Language::Ocaml => "ocaml",
        Language::Ansible => "ansible",
    }
}

pub(super) fn exit_code(result: Result<(), DxError>) -> i32 {
    result.err().map_or(0, |error| error.exit_code())
}

pub(super) fn js_consistency(dir: &Path) -> (i32, String, String) {
    let mut out = String::new();
    let mut err = String::new();
    let code = exit_code(cmd_consistency(
        Language::Js,
        &dir.join("package.json"),
        &dir.join("pnpm-lock.yaml"),
        &mut out,
        &mut err,
    ));
    (code, out, err)
}

pub(super) fn js_fixture(
    manifest: &str,
    lock_pkgs: &[(&str, &str)],
    source: &str,
) -> dx_test_scratch::TempDir {
    let dir = dx_test_scratch::tempdir("dx-depcheck-");
    dx_testing::write(&dir.path().join("package.json"), manifest);
    let data: serde_json::Value = serde_json::from_str(manifest).unwrap_or_default();
    let mut lock = String::from("lockfileVersion: '9.0'\n\nimporters:\n  .:\n    dependencies:\n");
    for field in ["dependencies", "devDependencies", "optionalDependencies"] {
        let Some(map) = data.get(field).and_then(serde_json::Value::as_object) else {
            continue;
        };
        for (name, value) in map {
            let Some(spec) = value.as_str() else { continue };
            if let Some(&(_, ver)) = lock_pkgs.iter().find(|&&(n, _)| n == name) {
                write!(
                    lock,
                    "      '{name}':\n        specifier: '{spec}'\n        version: {ver}\n"
                )
                .expect("format");
            }
        }
    }
    lock.push_str("\npackages:\n");
    for &(name, ver) in lock_pkgs {
        write!(
            lock,
            "  '{name}@{ver}':\n    resolution: {{integrity: sha512-x}}\n"
        )
        .expect("format");
    }
    dx_testing::write(&dir.path().join("pnpm-lock.yaml"), &lock);
    dx_testing::write(&dir.path().join("src/index.js"), source);
    dir
}

pub(super) fn js_usage(dir: &Path) -> (i32, String) {
    let mut out = String::new();
    let mut err = String::new();
    let code = exit_code(cmd_usage(
        Language::Js,
        &dir.join("package.json"),
        dir,
        &mut out,
        &mut err,
    ));
    (code, err)
}

fn lock_name(eco: Language) -> &'static str {
    match eco {
        Language::Rust => "Cargo.lock",
        Language::Python => "uv.lock",
        Language::Js | Language::Ts => "pnpm-lock.yaml",
        Language::Go => "go.sum",
        Language::Java | Language::Kotlin | Language::Scala => "maven_install.json",
        Language::Csharp | Language::Fsharp => "paket.lock",
        Language::Cc => "cc_lock.json",
        Language::Ruby => "Gemfile.lock",
        Language::Perl => "cpanfile.snapshot",
        Language::Zig => "zig.lock.json",
        Language::Julia => "Manifest.toml",
        Language::Dart => "pubspec.lock",
        Language::Php => "composer.lock",
        Language::Elixir | Language::Erlang => "hex.lock.json",
        Language::Fortran => "fpm.lock.json",
        Language::Lua => "luarocks.lock.json",
        Language::Dlang => "dub.selections.json",
        Language::Haskell => "cabal.project.freeze",
        Language::Swift => "Package.resolved",
        Language::Powershell => "powershell.lock.json",
        Language::Ocaml => "opam.locked",
        Language::Ansible => "ansible.lock.json",
    }
}

fn manifest_name(eco: Language) -> &'static str {
    match eco {
        Language::Rust => "Cargo.toml",
        Language::Python => "pyproject.toml",
        Language::Js | Language::Ts => "package.json",
        Language::Go => "go.mod",
        Language::Java | Language::Kotlin | Language::Scala => "jvm_deps.toml",
        Language::Csharp | Language::Fsharp => "paket.dependencies",
        Language::Cc => "cc_deps.toml",
        Language::Lua => "mixed-1.0-1.rockspec",
        Language::Ruby => "Gemfile",
        Language::Perl => "cpanfile",
        Language::Zig => "build.zig.zon",
        Language::Julia => "Project.toml",
        Language::Dart => "pubspec.yaml",
        Language::Php => "composer.json",
        Language::Elixir => "mix.exs",
        Language::Erlang => "rebar.config",
        Language::Fortran => "fpm.toml",
        Language::Dlang => "dub.json",
        Language::Haskell => "hello.cabal",
        Language::Swift => "Package.swift",
        Language::Powershell => "Hello.psd1",
        Language::Ocaml => "project.opam",
        Language::Ansible => "requirements.yml",
    }
}

pub(super) fn testdata_root() -> PathBuf {
    dx_testing::resolve_runfiles("cli/depcheck/testdata")
}

pub(super) fn unused_and_missing(eco: Language) -> (Vec<String>, Vec<String>) {
    let base = testdata_root().join(eco_dir(eco)).join("mixed");
    let manifest = base.join(manifest_name(eco));
    let unused = find_unused(eco, &manifest, &base, &[]).expect("unused");
    let missing =
        find_missing(eco, &manifest, &base.join(lock_name(eco)), &base, &[]).expect("missing");
    (
        unused.into_iter().map(|dep| dep.name).collect(),
        missing.into_iter().map(|dep| dep.name).collect(),
    )
}

pub(super) fn usage(eco: Language, case: &str) -> (i32, String) {
    let root = testdata_root();
    let base = root.join(eco_dir(eco)).join(case);
    let man = base.join(manifest_name(eco));
    let mut out = String::new();
    let mut err = String::new();
    let code = exit_code(cmd_usage(eco, &man, &base, &mut out, &mut err));
    (code, err)
}
