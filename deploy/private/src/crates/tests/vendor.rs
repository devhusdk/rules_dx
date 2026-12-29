use super::nested_crate;
use crate::archive::basename;
use crate::crates::manifest_name;
use crate::crates::vendor::{crates_build_vendor, crates_package_paths};
use crate::stage::{resolve_runfile, stage_mapped};
use crate::test_support::{package_files, runfiles_env, scratch_dir};
use alloc::collections::BTreeMap;
use core::error::Error as _;
use dx_testing::CommandExt as _;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

#[test]
fn crates_vendor_builds_checksums() {
    let scratch = scratch_dir();
    let manifest = scratch.path().join(manifest_name());
    fs::write(
        &manifest,
        b"[package]\nname = \"crates_demo\"\nversion = \"0.0.0\"\n",
    )
    .expect("write manifest");
    let source = scratch.path().join("lib.rs");
    fs::write(&source, b"pub fn hello() -> &str { \"hello\" }\n").expect("write src");
    let outdir = scratch.path().join("out");
    fs::create_dir_all(&outdir).expect("outdir");
    let files = package_files(&[manifest, source]);
    let house = crates_build_vendor(&files, &outdir, "crates_demo", "0.0.0").expect("vendor");
    let checksum = fs::read_to_string(
        house
            .join("vendor")
            .join("crates_demo")
            .join(".cargo-checksum.json"),
    )
    .expect("checksum");
    let pairs = files
        .iter()
        .map(|src| {
            (
                basename(&src.file).expect("base"),
                dx_digest::sha256_file_hex(&src.file).expect("hex"),
            )
        })
        .collect::<BTreeMap<_, _>>();
    assert!(checksum.ends_with('\n'));
    let parsed: serde_json::Value = serde_json::from_str(&checksum).expect("checksum parses");
    let want_files = serde_json::json!({
        manifest_name(): pairs[manifest_name()],
        "lib.rs": pairs["lib.rs"],
    });
    assert_eq!(parsed["files"], want_files);
    let package = parsed["package"].as_str().expect("package");
    assert_eq!(package.len(), 64);
    assert!(package.bytes().all(|byte| byte.is_ascii_hexdigit()));
    let index = fs::read_to_string(
        house
            .join("registry")
            .join("crates_demo")
            .join("0.0.0")
            .join("index.json"),
    )
    .expect("index");
    assert!(index.ends_with('\n'));
    let index_checked: serde_json::Value = serde_json::from_str(&index).expect("index parses");
    assert_eq!(index_checked["name"], "crates_demo");
    assert_eq!(index_checked["version"], "0.0.0");
    assert_eq!(index_checked["files"][0]["name"], manifest_name());
    assert_eq!(
        index_checked["files"][0]["sha256"],
        pairs[manifest_name()].as_str()
    );
    let _failure =
        crates_build_vendor(&[], &outdir, "crates_demo", "0.0.0").expect_err("expected an error");
}

#[test]
fn stage_mapped_copies_and_verifies_each_file() {
    let scratch = scratch_dir();
    let files = nested_crate(&scratch.path().join("in/pkg"));
    let mapped = crates_package_paths(&files).expect("paths");
    let staging = scratch.path().join("staging");
    stage_mapped(&mapped, &staging).expect("stage");
    for src_row in &mapped {
        let (ref src, ref rel) = *src_row;
        assert_eq!(
            fs::read(staging.join(rel)).expect("staged"),
            fs::read(src).expect("source"),
        );
    }
    let source = scratch.path().join("missing.rs");
    let missing = vec![(source.clone(), "missing.rs".to_owned())];
    let error = stage_mapped(&missing, &staging).expect_err("missing source");
    assert_eq!(error.path, source);
    let cause = error.source().expect("source").to_string();
    assert_eq!(
        error.to_string(),
        format!("cannot stage {}: {cause}", source.display())
    );
}

#[test]
fn crates_vendor_preserves_package_paths() {
    let scratch = scratch_dir();
    let files = nested_crate(&scratch.path().join("in/pkg"));
    let outdir = scratch.path().join("out");
    let house = crates_build_vendor(&files, &outdir, "crates_demo", "0.0.0").expect("vendor");
    for base in [
        house.join("vendor/crates_demo"),
        house.join("registry/crates_demo/0.0.0"),
    ] {
        for rel in [
            manifest_name(),
            "src/lib.rs",
            "src/parser/mod.rs",
            "src/lexer/mod.rs",
        ] {
            assert!(base.join(rel).is_file(), "{}", base.join(rel).display());
        }
    }
    let checksum = fs::read_to_string(house.join("vendor/crates_demo/.cargo-checksum.json"))
        .expect("checksum");
    assert!(checksum.contains("\"src/parser/mod.rs\""), "{checksum}");
    assert!(checksum.contains("\"src/lexer/mod.rs\""), "{checksum}");
}

#[test]
fn crates_vendor_keeps_explicit_manifest_paths() {
    let scratch = scratch_dir();
    let root = scratch.path().join("in");
    let files = package_files(&[
        dx_testing::write_at(
            &root,
            manifest_name(),
            "[package]\nname = \"crates_demo\"\nversion = \"0.0.0\"\n[lib]\npath = \"custom/entry.rs\"\n",
        ),
        dx_testing::write_at(&root, "custom/entry.rs", "pub fn hello() {}\n"),
    ]);
    let house = crates_build_vendor(&files, &scratch.path().join("out"), "crates_demo", "0.0.0")
        .expect("vendor");
    assert!(house.join("vendor/crates_demo/custom/entry.rs").is_file());
}

#[test]
fn crates_package_paths_reject_collisions_and_escapes() {
    let scratch = scratch_dir();
    let root = scratch.path().join("in");
    let manifest = dx_testing::write_at(&root, manifest_name(), "[package]\n");
    let outside = dx_testing::write_at(scratch.path(), "other/lib.rs", "");
    let error =
        crates_package_paths(&package_files(&[manifest.clone(), outside])).expect_err("outside");
    assert!(
        error.to_string().contains("outside the package root"),
        "{error}"
    );
    let dotdot = root.join("src/../lib.rs");
    let _unused10 = dx_testing::write_at(&root, "lib.rs", "");
    let error_3 =
        crates_package_paths(&package_files(&[manifest.clone(), dotdot])).expect_err("dotdot");
    assert!(
        error_3.to_string().contains("unsafe package path"),
        "{error_3}"
    );
    let error_2 = crates_package_paths(&package_files(&[
        manifest.clone(),
        root.join("lib.rs"),
        root.join("lib.rs"),
    ]))
    .expect_err("dup");
    assert!(error_2.to_string().contains("path collision"), "{error_2}");
    let file = dx_testing::write_at(&root, "src", "");
    let nested = dx_testing::write_at(&root, "src_dir/x.rs", "");
    let _success = crates_package_paths(&package_files(&[manifest.clone(), file, nested]))
        .expect("expected success");
    let file_path = root.join("src");
    let child = root.join("src/lib.rs");
    let error_owned =
        crates_package_paths(&package_files(&[manifest, file_path, child])).expect_err("file+dir");
    assert!(
        error_owned
            .to_string()
            .contains("both a file and a directory"),
        "{error_owned}"
    );
    let error_inner =
        crates_package_paths(&package_files(&[dx_testing::write_at(&root, "lib.rs", "")]))
            .expect_err("no manifest");
    assert!(
        error_inner
            .to_string()
            .contains(&format!("no {}", manifest_name())),
        "{error_inner}"
    );
    let error_next = crates_package_paths(&package_files(&[
        dx_testing::write_at(&root, &format!("a/{}", manifest_name()), ""),
        dx_testing::write_at(&root, &format!("b/{}", manifest_name()), ""),
    ]))
    .expect_err("ambiguous");
    assert!(
        error_next.to_string().contains("ambiguous package root"),
        "{error_next}"
    );
}

#[test]
fn crates_vendor_builds_with_cargo_consumer() {
    let tool = |var: &str| {
        resolve_runfile(&runfiles_env(&[]), &env::var(var).unwrap_or_default())
            .unwrap_or_else(|error| panic!("{var}: {error}"))
    };
    let cargo = tool("DX_TEST_CARGO");
    let rustc = tool("DX_TEST_RUSTC");
    let rustdoc = tool("DX_TEST_RUSTDOC");
    let mut dirs: Vec<PathBuf> = Vec::new();
    for bin in [&cargo, &rustc, &rustdoc] {
        let dir = bin.parent().expect("tool dir").to_path_buf();
        if !dirs.contains(&dir) {
            dirs.push(dir);
        }
    }
    let path = dx_testing::path_prepended(dirs);
    let std_dir = env::var("DX_TEST_RUST_STDLIB")
        .unwrap_or_default()
        .split(' ')
        .filter_map(|rloc| resolve_runfile(&runfiles_env(&[]), rloc).ok())
        .find(|file| {
            file.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.starts_with("libstd-"))
                && file.extension().is_some_and(|ext| ext == "rlib")
        })
        .and_then(|file| file.parent().map(Path::to_path_buf))
        .expect("the hermetic standard library");
    let scratch = scratch_dir();
    let files = nested_crate(&scratch.path().join("in/pkg"));
    let house = crates_build_vendor(&files, &scratch.path().join("out"), "crates_demo", "0.0.0")
        .expect("vendor");
    let consumer = scratch.path().join("consumer");
    let _unused9 = dx_testing::write_at(
        &consumer,
        manifest_name(),
        "[package]\nname = \"consumer\"\nversion = \"0.0.0\"\nedition = \"2021\"\n[workspace]\n[dependencies]\ncrates_demo = \"0.0.0\"\n",
    );
    let _unused8 = dx_testing::write_at(
        &consumer,
        "src/main.rs",
        "fn main() { println!(\"{}\", crates_demo::parser::parse() + crates_demo::lexer::lex()); }\n",
    );
    let _unused7 = dx_testing::write_at(
        &consumer,
        ".cargo/config.toml",
        format!(
            "[source.crates-io]\nreplace-with = \"vendored\"\n[source.vendored]\ndirectory = \"{}\"\n",
            house
                .join("vendor")
                .display()
                .to_string()
                .replace('\\', "/")
        ),
    );
    let linker = if cfg!(windows) {
        " -Clinker=rust-lld -Clinker-flavor=lld-link"
    } else {
        ""
    };
    let rustflags = format!("-L {}{linker}", std_dir.display());
    let output = Command::new(&cargo)
        .args(["run", "--offline", "--quiet"])
        .current_dir(&consumer)
        .env("PATH", &path)
        .env("RUSTC", &rustc)
        .env("RUSTDOC", &rustdoc)
        .env("RUSTFLAGS", rustflags)
        .env("CARGO_TARGET_DIR", scratch.path().join("target"))
        .env("CARGO_HOME", scratch.path().join("cargo_home"))
        .run_output()
        .expect("cargo run");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), "3");
}
