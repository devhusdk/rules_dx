use crate::npm::manifest_name;
use crate::npm::npm_pack_main;
use crate::npm::pack::{
    NpmPack, npm_check_staged, npm_create_pack, npm_find_pack_inputs, npm_package_paths,
    npm_tar_members, npm_verify_pack, parse_npm_feed,
};
use crate::npm::policy::npm_publish_args;
use crate::npm::publish::npm_npmrc_line;
use crate::stage::resolve_runfile;
use crate::test_support::{fake_env, raw_tar_gz, runfiles_env, scratch_dir};
#[cfg(unix)]
use alloc::collections::BTreeMap;
use core::slice;
use dx_testing::CommandExt as _;
use flate2::read::GzDecoder;
use std::env;
use std::ffi::OsString;
use std::fs;
use std::fs::File;
use std::io;
use std::io::Read as _;
use std::path::Path;
use std::path::PathBuf;
use std::process::Command;

#[test]
fn npm_pack_and_verify_round_trip() {
    let scratch = scratch_dir();
    let src = scratch.path().join(manifest_name());
    fs::write(&src, b"{\"name\": \"npm-demo\", \"version\": \"0.0.0\"}\n").expect("write src");
    let tgz = scratch.path().join("npm_demo.tgz");
    let feed = scratch.path().join("npm_demo.feed.json");
    let digest = npm_create_pack(&NpmPack {
        access: "public",
        feed_out: &feed,
        package: "npm-demo",
        provenance: "required",
        registry: "https://registry.npmjs.org",
        srcs: slice::from_ref(&src),
        tag: "latest",
        tgz_out: &tgz,
    })
    .expect("pack");
    assert_eq!(digest, dx_digest::sha256_file_hex(&tgz).expect("hex"));
    let (name, tag, registry, _, _) = npm_verify_pack(&tgz, &feed).expect("verify");
    assert_eq!(name, "npm-demo");
    assert_eq!(tag, "latest");
    assert_eq!(registry, "https://registry.npmjs.org");
    let members = npm_tar_members(&tgz).expect("members");
    assert_eq!(members, vec![format!("package/{}", manifest_name())]);
    assert_eq!(
        npm_npmrc_line("registry.npmjs.org", "tok"),
        "//registry.npmjs.org/:_authToken=tok\n"
    );
    let body = fs::read_to_string(&feed).expect("feed");
    assert!(body.ends_with('\n'));
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&body).expect("feed parses"),
        serde_json::json!({
            "access": "public",
            "files": [&format!("package/{}", manifest_name())],
            "name": "npm-demo",
            "provenance": "required",
            "registry": "https://registry.npmjs.org",
            "sha256": digest,
            "tag": "latest",
            "tarball": "npm_demo.tgz",
        })
    );
}

#[test]
fn npm_tar_members_refuses_a_dot_dot_member() {
    let scratch = scratch_dir();
    let tgz = scratch.path().join("escape.tgz");
    fs::write(&tgz, raw_tar_gz(&format!("../{}", manifest_name()), b"{}")).expect("write");
    let error = npm_tar_members(&tgz).expect_err("dot dot");
    assert!(error.to_string().contains("'..'"), "{error}");
}

#[test]
fn npm_tar_members_rejects_a_bad_header_checksum() {
    let scratch = scratch_dir();
    let src = scratch.path().join(manifest_name());
    fs::write(&src, b"{\"name\": \"npm-demo\", \"version\": \"0.0.0\"}\n").expect("write src");
    let good = scratch.path().join("good.tgz");
    drop(
        npm_create_pack(&NpmPack {
            access: "public",
            feed_out: &scratch.path().join("good.feed.json"),
            package: "npm-demo",
            provenance: "required",
            registry: "https://registry.npmjs.org",
            srcs: slice::from_ref(&src),
            tag: "latest",
            tgz_out: &good,
        })
        .expect("pack"),
    );
    assert_eq!(npm_tar_members(&good).expect("members").len(), 1);
    let mut tar = Vec::new();
    let _unused = GzDecoder::new(File::open(&good).expect("open tgz"))
        .read_to_end(&mut tar)
        .expect("decode");
    tar[100] ^= 1;
    let bad = scratch.path().join("bad.tgz");
    fs::write(&bad, dx_archive::gzip(&tar).expect("gz")).expect("write bad");
    let _unused2 = npm_tar_members(&bad).unwrap_err();
}

fn nested_npm_package(root: &Path) -> Vec<PathBuf> {
    vec![
        dx_testing::write_at(
            root,
            manifest_name(),
            "{\"name\": \"npm-nested\", \"version\": \"1.0.0\", \"main\": \"dist/index.js\", \"types\": \"dist/index.d.ts\", \"exports\": {\".\": \"./dist/index.js\", \"./util\": \"./dist/util/index.js\"}, \"bin\": {\"npm-nested\": \"bin/cli.js\"}}\n",
        ),
        dx_testing::write_at(
            root,
            "dist/index.js",
            "const util = require('./util');\nmodule.exports = { value: 41 + util.one };\n",
        ),
        dx_testing::write_at(root, "dist/index.d.ts", "export const value: number;\n"),
        dx_testing::write_at(root, "dist/util/index.js", "module.exports = { one: 1 };\n"),
        dx_testing::write_at(
            root,
            "bin/cli.js",
            "#!/usr/bin/env node\nconsole.log(require('../dist').value);\n",
        ),
    ]
}

fn pack_nested_npm(scratch: &Path) -> PathBuf {
    let srcs = nested_npm_package(&scratch.join("in/pkg"));
    let tgz = scratch.join("nested.tgz");
    drop(
        npm_create_pack(&NpmPack {
            access: "public",
            feed_out: &scratch.join("nested.feed.json"),
            package: "npm-nested",
            provenance: "required",
            registry: "https://registry.npmjs.org",
            srcs: &srcs,
            tag: "latest",
            tgz_out: &tgz,
        })
        .expect("pack"),
    );
    tgz
}

#[test]
fn npm_pack_preserves_package_paths() {
    let scratch = scratch_dir();
    let tgz = pack_nested_npm(scratch.path());
    assert_eq!(
        npm_tar_members(&tgz).expect("members"),
        vec![
            "package/bin/cli.js".to_owned(),
            "package/dist/index.d.ts".to_owned(),
            "package/dist/index.js".to_owned(),
            "package/dist/util/index.js".to_owned(),
            format!("package/{}", manifest_name()),
        ]
    );
}

#[cfg(unix)]
#[test]
fn npm_pack_keeps_executable_modes() {
    let scratch = scratch_dir();
    let srcs = nested_npm_package(&scratch.path().join("in/pkg"));
    let cli = &srcs[4];
    dx_os_sys_core::fs::set_executable(cli).expect("chmod");
    let tgz = scratch.path().join("modes.tgz");
    drop(
        npm_create_pack(&NpmPack {
            access: "public",
            feed_out: &scratch.path().join("modes.feed.json"),
            package: "npm-nested",
            provenance: "required",
            registry: "https://registry.npmjs.org",
            srcs: &srcs,
            tag: "latest",
            tgz_out: &tgz,
        })
        .expect("pack"),
    );
    let mut modes = BTreeMap::new();
    dx_archive::visit_entries(
        File::open(&tgz).expect("open"),
        dx_archive::Format::TarGz,
        dx_archive::Limits::default(),
        |entry, _| {
            let _unused = modes.insert(entry.name.to_owned(), entry.mode.expect("mode"));
            Ok(())
        },
    )
    .expect("entries");
    assert_eq!(modes["package/bin/cli.js"], 0o755);
    assert_eq!(modes["package/dist/index.js"], 0o644);
}

#[test]
fn npm_pack_allows_equal_basenames_in_different_directories() {
    let scratch = scratch_dir();
    let tgz = pack_nested_npm(scratch.path());
    let members = npm_tar_members(&tgz).expect("members");
    let indexes = members
        .iter()
        .filter(|member| member.ends_with("/index.js"))
        .count();
    assert_eq!(indexes, 2);
}

#[test]
fn npm_package_paths_mix_source_and_generated_files() {
    let source = PathBuf::from("web/package.json");
    let generated = PathBuf::from("bazel-out/k8-fastbuild/bin/web/dist/index.js");
    assert_eq!(
        npm_package_paths(&[source.clone(), generated.clone()]).expect("one package root"),
        [
            (generated, "dist/index.js".to_owned()),
            (source, "package.json".to_owned()),
        ]
    );
}

#[test]
fn npm_package_paths_reject_collisions_and_escapes() {
    let scratch = scratch_dir();
    let root = scratch.path().join("in");
    let manifest = dx_testing::write_at(&root, manifest_name(), "{}");
    let outside = dx_testing::write_at(scratch.path(), "other/index.js", "");
    let error = npm_package_paths(&[manifest.clone(), outside]).expect_err("outside");
    assert!(
        error.to_string().contains("outside the package root"),
        "{error}"
    );
    drop(dx_testing::write_at(&root, "index.js", ""));
    let error_2 =
        npm_package_paths(&[manifest.clone(), root.join("src/../index.js")]).expect_err("dotdot");
    assert!(
        error_2.to_string().contains("unsafe package path"),
        "{error_2}"
    );
    let error_inner = npm_package_paths(&[
        manifest.clone(),
        root.join("index.js"),
        root.join("index.js"),
    ])
    .expect_err("dup");
    assert!(
        error_inner.to_string().contains("path collision"),
        "{error_inner}"
    );
    let error_owned = npm_package_paths(&[manifest, root.join("src"), root.join("src/a.js")])
        .expect_err("file+dir");
    assert!(
        error_owned
            .to_string()
            .contains("both a file and a directory"),
        "{error_owned}"
    );
    let error_path = npm_package_paths(&[root.join("index.js")]).expect_err("no manifest");
    assert!(
        error_path
            .to_string()
            .contains(&format!("no {}", manifest_name())),
        "{error_path}"
    );
    let error_next = npm_package_paths(&[
        dx_testing::write_at(&root, &format!("a/{}", manifest_name()), "{}"),
        dx_testing::write_at(&root, &format!("b/{}", manifest_name()), "{}"),
    ])
    .expect_err("ambiguous");
    assert!(
        error_next.to_string().contains("ambiguous package root"),
        "{error_next}"
    );
    let _unused = npm_package_paths(&[]).unwrap_err();
}

fn hermetic_node_npm() -> (PathBuf, PathBuf) {
    let config = resolve_runfile(
        &runfiles_env(&[]),
        &env::var("DX_NPM_CONFIG").unwrap_or_default(),
    )
    .expect("DX_NPM_CONFIG");
    let parsed: serde_json::Value =
        serde_json::from_slice(&fs::read(config).expect("read config")).expect("config json");
    let tool = |key: &str| {
        resolve_runfile(
            &runfiles_env(&[]),
            parsed["config"][key].as_str().expect(key),
        )
        .expect(key)
    };
    (tool("node_rloc"), tool("npm_cli_rloc"))
}

#[test]
fn npm_pack_installs_into_a_local_consumer() {
    let (node, npm_cli) = hermetic_node_npm();
    let scratch = scratch_dir();
    let tgz = pack_nested_npm(scratch.path());
    let consumer = scratch.path().join("consumer");
    drop(dx_testing::write_at(
        &consumer,
        manifest_name(),
        "{\"name\": \"consumer\", \"version\": \"0.0.0\", \"private\": true}\n",
    ));
    let install = Command::new(&node)
        .arg(&npm_cli)
        .args(["install", "--offline", "--no-audit", "--no-fund"])
        .arg(&tgz)
        .env("npm_config_cache", scratch.path().join("npm-cache"))
        .current_dir(&consumer)
        .run_output()
        .expect("npm install");
    assert!(
        install.status.success(),
        "{}",
        String::from_utf8_lossy(&install.stderr)
    );
    let run = Command::new(&node)
        .args([
            "-e",
            "console.log(require('npm-nested').value + require('npm-nested/util').one)",
        ])
        .current_dir(&consumer)
        .run_output()
        .expect("node");
    assert!(
        run.status.success(),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&run.stdout).trim(), "43");
    assert!(
        consumer
            .join("node_modules/npm-nested/dist/index.d.ts")
            .is_file()
    );
    assert!(consumer.join("node_modules/.bin/npm-nested").exists());
}

#[test]
fn npm_cli_pack_and_publish_dry_run_accept_the_staged_package() {
    let (node, npm_cli) = hermetic_node_npm();
    let scratch = scratch_dir();
    let pkg = scratch.path().join("pkg");
    fs::create_dir_all(&pkg).expect("pkg");
    fs::write(
        pkg.join(manifest_name()),
        b"{\"name\": \"@s/npm-demo\", \"version\": \"0.0.0\"}\n",
    )
    .expect("write");
    let tgz = scratch.path().join("out.tgz");
    let feed = scratch.path().join("out.feed.json");
    drop(
        npm_create_pack(&NpmPack {
            access: "restricted",
            feed_out: &feed,
            package: "@s/npm-demo",
            provenance: "none",
            registry: "https://registry.npmjs.org",
            srcs: &[pkg.join(manifest_name())],
            tag: "latest",
            tgz_out: &tgz,
        })
        .expect("pack"),
    );
    let run = |args: Vec<OsString>| {
        Command::new(&node)
            .arg(&npm_cli)
            .args(args)
            .env("npm_config_cache", scratch.path().join("npm-cache"))
            .env("npm_config_userconfig", scratch.path().join("npmrc"))
            .env("npm_config_update_notifier", "false")
            .current_dir(scratch.path())
            .run_output()
            .expect("npm")
    };
    let packed = run(vec![
        "pack".into(),
        "--dry-run".into(),
        "--json".into(),
        pkg.into(),
    ]);
    assert!(packed.status.success(), "{packed:?}");
    let mut args = npm_publish_args(
        &tgz,
        "latest",
        "restricted",
        "https://registry.npmjs.org",
        "none",
    );
    args.push("--dry-run".into());
    let published = run(args);
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&published.stderr),
        String::from_utf8_lossy(&published.stdout)
    );
    assert!(published.status.success(), "{text}");
    assert!(text.contains("@s/npm-demo"), "{text}");
}

#[test]
fn npm_feed_parser_reads_escapes_brackets_and_unicode() {
    let body = r#"{ "tarball":"a.tgz", "tag":"t", "sha256":"d", "registry":"r", "access":"public", "provenance":"none",
        "name": "a\"b\\c\nd", "extra": [1, {"x": "]"}],
        "files": ["package/[id].js", "package/]x[.js", "y\\z", "w\"q", "\u00e6\u0041", "æ"] }"#;
    let feed = parse_npm_feed(body).expect("feed");
    assert_eq!(feed.name, "a\"b\\c\nd");
    assert_eq!(
        feed.files,
        [
            "package/[id].js",
            "package/]x[.js",
            "y\\z",
            "w\"q",
            "\u{e6}A",
            "\u{e6}"
        ]
    );
}

#[test]
fn npm_feed_parser_rejects_bad_documents() {
    let good = r#"{"access": "public", "files": [], "name": "n", "provenance": "none", "registry": "r", "sha256": "d", "tag": "t", "tarball": "a.tgz"}"#;
    drop(parse_npm_feed(good).expect("good"));
    let bad = [
        "",
        "[]",
        r#"{"name": "#,
        r#"{"files": ["a"#,
        r#"{"files": [], "name": "n", "registry": "r", "sha256": "d", "tag": "t"}"#,
        r#"{"files": [], "name": "n", "registry": "r", "sha256": "d", "tag": "t", "tarball": "a"}"#,
        r#"{"files": 7, "name": "n", "registry": "r", "sha256": "d", "tag": "t", "tarball": "a"}"#,
        r#"{"files": [1], "name": "n", "registry": "r", "sha256": "d", "tag": "t", "tarball": "a"}"#,
        r#"{"files": [], "name": 7, "registry": "r", "sha256": "d", "tag": "t", "tarball": "a"}"#,
        r#"{"files": [], "name": "n", "name": "m", "registry": "r", "sha256": "d", "tag": "t", "tarball": "a"}"#,
        r#"{"files": [], "files": ["x"], "name": "n", "registry": "r", "sha256": "d", "tag": "t", "tarball": "a"}"#,
    ];
    for body in bad {
        let error = parse_npm_feed(body).expect_err(body);
        assert_eq!(error.kind(), io::ErrorKind::InvalidData, "{body}");
    }
}

#[test]
fn npm_find_pack_inputs_reads_manifest_entries() {
    let scratch = scratch_dir();
    let tgz = scratch.path().join("npm_demo.tgz");
    fs::write(&tgz, b"tarball-bytes").expect("write tgz");
    let feed = scratch.path().join("npm_demo.feed.json");
    fs::write(
        &feed,
        b"{\"name\": \"npm-demo\", \"tarball\": \"npm_demo.tgz\"}\n",
    )
    .expect("write feed");
    let manifest = scratch.path().join("manifest.txt");
    fs::write(
        &manifest,
        format!(
            "_main/npm/nested/npm_demo.feed.json {}\n_main/npm/nested/npm_demo.tgz {}\n",
            feed.display(),
            tgz.display()
        ),
    )
    .expect("write manifest");
    let env = fake_env(&[(
        "RUNFILES_MANIFEST_FILE",
        Some(manifest.to_string_lossy().as_ref()),
    )]);
    let (found_feed, found_tgz) = npm_find_pack_inputs(
        &env,
        "_main/npm/nested/npm_demo.feed.json",
        "_main/npm/nested/npm_demo.tgz",
    )
    .expect("pack pair");
    assert_eq!(found_feed, feed);
    assert_eq!(found_tgz, tgz);
    let error = npm_find_pack_inputs(&env, "npm_demo.feed.json", "npm_demo.tgz")
        .expect_err("basename is not a key");
    assert_eq!(error.kind(), io::ErrorKind::NotFound);
    assert!(error.to_string().contains("npm_demo.feed.json"));
    let empty_dir = scratch.path().join("empty-runfiles");
    fs::create_dir_all(&empty_dir).expect("empty runfiles");
    let empty_env = fake_env(&[("RUNFILES_DIR", Some(empty_dir.to_string_lossy().as_ref()))]);
    let missing = npm_find_pack_inputs(&empty_env, "_main/a.feed.json", "_main/a.tgz")
        .expect_err("no feed under runfiles");
    assert_eq!(missing.kind(), io::ErrorKind::NotFound);
}

#[test]
fn npm_pack_rejects_restricted_unscoped_before_writing() {
    let scratch = scratch_dir();
    let src = scratch.path().join(manifest_name());
    fs::write(&src, b"{\"name\": \"npm-demo\", \"version\": \"0.0.0\"}\n").expect("write");
    let tgz = scratch.path().join("out.tgz");
    let feed = scratch.path().join("out.feed.json");
    let error = npm_create_pack(&NpmPack {
        access: "restricted",
        feed_out: &feed,
        package: "npm-demo",
        provenance: "none",
        registry: "https://registry.npmjs.org",
        srcs: &[src],
        tag: "latest",
        tgz_out: &tgz,
    })
    .expect_err("mismatch");
    assert!(
        error.to_string().contains("needs a scoped package"),
        "{error}"
    );
    assert!(!tgz.exists() && !feed.exists());
}

#[test]
fn npm_verify_pack_reports_restricted_access() {
    let scratch = scratch_dir();
    let src = scratch.path().join(manifest_name());
    fs::write(
        &src,
        b"{\"name\": \"@s/npm-demo\", \"version\": \"0.0.0\"}\n",
    )
    .expect("write");
    let tgz = scratch.path().join("out.tgz");
    let feed = scratch.path().join("out.feed.json");
    drop(
        npm_create_pack(&NpmPack {
            access: "restricted",
            feed_out: &feed,
            package: "@s/npm-demo",
            provenance: "none",
            registry: "https://registry.npmjs.org",
            srcs: &[src],
            tag: "latest",
            tgz_out: &tgz,
        })
        .expect("pack"),
    );
    let (name, _, registry, access, _) = npm_verify_pack(&tgz, &feed).expect("verify");
    assert_eq!(name, "@s/npm-demo");
    assert_eq!(registry, "https://registry.npmjs.org");
    assert_eq!(access, "restricted");
    let body = fs::read_to_string(&feed).expect("feed");
    fs::write(&feed, body.replace("\"@s/npm-demo\"", "\"npm-demo\"")).expect("tamper");
    let error = npm_verify_pack(&tgz, &feed).expect_err("tampered");
    assert!(
        error.to_string().contains("needs a scoped package"),
        "{error}"
    );
}

#[test]
fn npm_pack_main_requires_full_argv() {
    let short: Vec<String> = ["npm_pack", "a", "b", "c", "d", "e"]
        .iter()
        .map(|text| (*text).to_owned())
        .collect();
    assert_eq!(npm_pack_main(&short), 1i32);
}

#[test]
fn npm_bracketed_filename_round_trips_through_verify() {
    let scratch = scratch_dir();
    let src = scratch.path().join("[id].js");
    fs::write(&src, b"module.exports = 1;\n").expect("write src");
    let manifest = scratch.path().join(manifest_name());
    fs::write(
        &manifest,
        b"{\"name\": \"npm-demo\", \"version\": \"1.0.0\"}\n",
    )
    .expect("write manifest");
    let tgz = scratch.path().join("npm_demo.tgz");
    let feed = scratch.path().join("npm_demo.feed.json");
    drop(
        npm_create_pack(&NpmPack {
            access: "public",
            feed_out: &feed,
            package: "npm-demo",
            provenance: "required",
            registry: "https://registry.npmjs.org",
            srcs: &[manifest, src],
            tag: "latest",
            tgz_out: &tgz,
        })
        .expect("pack"),
    );
    let (name, _, _, _, _) = npm_verify_pack(&tgz, &feed).expect("verify");
    assert_eq!(name, "npm-demo");
    let members = npm_tar_members(&tgz).expect("members");
    assert_eq!(
        members,
        [
            "package/[id].js",
            format!("package/{}", manifest_name()).as_str()
        ]
    );

    let body = fs::read_to_string(&feed).expect("read feed");
    let reordered = scratch.path().join("reordered.feed.json");
    let parsed: serde_json::Value = serde_json::from_str(&body).expect("json");
    fs::write(&reordered, serde_json::to_string(&parsed).expect("compact")).expect("write");
    drop(npm_verify_pack(&tgz, &reordered).expect("whitespace does not matter"));

    let tampered = scratch.path().join("tampered.feed.json");
    fs::write(&tampered, body.replace("package/[id].js", "package/[x].js")).expect("write");
    let error = npm_verify_pack(&tgz, &tampered).expect_err("member mismatch");
    assert_eq!(error.kind(), io::ErrorKind::InvalidData);
}

#[test]
fn npm_verify_and_pack_report_feed_problems() {
    let scratch = scratch_dir();
    let src = scratch.path().join(manifest_name());
    fs::write(&src, b"{\"name\": \"npm-demo\", \"version\": \"1.0.0\"}\n").expect("write src");
    let tgz = scratch.path().join("npm_demo.tgz");
    let feed = scratch.path().join("npm_demo.feed.json");
    drop(
        npm_create_pack(&NpmPack {
            access: "public",
            feed_out: &feed,
            package: "npm-demo",
            provenance: "required",
            registry: "https://registry.npmjs.org",
            srcs: slice::from_ref(&src),
            tag: "latest",
            tgz_out: &tgz,
        })
        .expect("pack"),
    );
    let (name, tag, registry, _, _) = npm_verify_pack(&tgz, &feed).expect("verify");
    assert_eq!(name, "npm-demo");
    assert_eq!(tag, "latest");
    assert_eq!(registry, "https://registry.npmjs.org");

    let body = fs::read_to_string(&feed).expect("read feed");
    for field in ["name", "tag", "registry", "sha256", "files"] {
        let stripped = body
            .lines()
            .filter(|line| !line.contains(&format!("\"{field}\"")))
            .collect::<Vec<_>>()
            .join("\n");
        let path = scratch.path().join(format!("missing_{field}.feed.json"));
        fs::write(&path, stripped).expect("write feed");
        let error = npm_verify_pack(&tgz, &path).expect_err(field);
        assert_eq!(error.kind(), io::ErrorKind::InvalidData, "{field}");
    }

    let sha = dx_digest::sha256_file_hex(&tgz).expect("sha");
    let other_bytes = scratch.path().join("other_bytes.feed.json");
    fs::write(&other_bytes, body.replace(&sha, &"0".repeat(64))).expect("write feed");
    let changed = npm_verify_pack(&tgz, &other_bytes).expect_err("checksum mismatch");
    assert!(
        changed.to_string().contains("checksum mismatch"),
        "{changed}"
    );

    let wrong_members = scratch.path().join("wrong_members.feed.json");
    fs::write(
        &wrong_members,
        body.replace(
            &format!("package/{}", manifest_name()),
            "package/absent.json",
        ),
    )
    .expect("write feed");
    let error = npm_verify_pack(&tgz, &wrong_members).expect_err("member mismatch");
    assert_eq!(error.kind(), io::ErrorKind::InvalidData);
}

#[test]
fn npm_pack_main_packs_and_reports_failures() {
    let scratch = scratch_dir();
    let src = scratch.path().join(manifest_name());
    fs::write(&src, b"{\"name\": \"npm-demo\", \"version\": \"1.0.0\"}\n").expect("write src");
    let tgz = scratch.path().join("npm_demo.tgz");
    let feed = scratch.path().join("npm_demo.feed.json");
    let argv = vec![
        "npm_pack".to_owned(),
        "npm-demo".to_owned(),
        "latest".to_owned(),
        "https://registry.npmjs.org".to_owned(),
        "public".to_owned(),
        "required".to_owned(),
        tgz.to_string_lossy().into_owned(),
        feed.to_string_lossy().into_owned(),
        src.to_string_lossy().into_owned(),
    ];
    assert_eq!(npm_pack_main(&argv), 0i32);
    assert!(tgz.is_file());
    assert!(feed.is_file());
    let mut missing_src = argv;
    drop(missing_src.pop());
    missing_src.push(
        scratch
            .path()
            .join("absent.json")
            .to_string_lossy()
            .into_owned(),
    );
    assert_eq!(npm_pack_main(&missing_src), 1i32);
}

#[test]
fn npm_create_pack_refuses_unsupported_provenance_before_writing() {
    let scratch = scratch_dir();
    let src = scratch.path().join(manifest_name());
    fs::write(&src, b"{\"name\": \"x\", \"version\": \"1.0.0\"}\n").expect("write");
    let tgz = scratch.path().join("x.tgz");
    let feed = scratch.path().join("x.feed.json");
    let error = npm_create_pack(&NpmPack {
        access: "restricted",
        feed_out: &feed,
        package: "@s/x",
        provenance: "required",
        registry: "https://registry.npmjs.org",
        srcs: &[src],
        tag: "latest",
        tgz_out: &tgz,
    })
    .expect_err("restricted provenance");
    assert_eq!(error.kind(), io::ErrorKind::InvalidInput);
    assert!(!tgz.exists() && !feed.exists());
}

#[test]
fn npm_check_staged_refuses_a_changed_tarball() {
    let scratch = scratch_dir();
    let tgz = scratch.path().join("a.tgz");
    fs::write(&tgz, b"good").expect("write");
    let sha = dx_digest::sha256_file_hex(&tgz).expect("sha");
    let feed = scratch.path().join("feed.json");
    fs::write(&feed, format!(
            r#"{{"access": "public", "files": [], "name": "n", "provenance": "none", "registry": "r", "sha256": "{sha}", "tag": "t", "tarball": "a.tgz"}}"#
        )).expect("feed");
    npm_check_staged(&tgz, &feed).unwrap();
    fs::write(&tgz, b"bad").expect("write");
    let error = npm_check_staged(&tgz, &feed).expect_err("mismatch");
    assert!(error.to_string().contains("checksum mismatch"), "{error}");
}
