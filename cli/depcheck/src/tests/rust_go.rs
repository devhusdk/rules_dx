use crate::consistency::load_manifest;
use crate::{parse_go_lock, parse_rust_lock};
use dx_ecosystems::Language;

#[test]
fn go_lock_skips_degenerate_lines() {
    let dir = dx_test_scratch::tempdir("dx-depcheck-");
    let lock = dir.path().join("go.sum");
    dx_testing::write(
        &lock,
        "# header\nexample.com/a v1.0.0 h1:abc=\n\nsolo-token\nexample.com/b v2.0.0 h1:def=\n",
    );
    let pkgs = parse_go_lock(&lock).expect("parse");
    assert_eq!(pkgs.len(), 2);
    assert_eq!(pkgs["example.com/a"], "v1.0.0");
    assert_eq!(pkgs["example.com/b"], "v2.0.0");
}

#[test]
fn go_lock_strips_go_mod_suffix() {
    let dir = dx_test_scratch::tempdir("dx-depcheck-");
    let lock = dir.path().join("go.sum");
    dx_testing::write(
        &lock,
        "example.com/greet v1.0.0 h1:abc\nexample.com/greet v1.0.0/go.mod h1:def\n",
    );
    let pkgs = parse_go_lock(&lock).expect("parse");
    assert_eq!(pkgs["example.com/greet"], "v1.0.0");
    dx_testing::write(
        &lock,
        "example.com/greet v0.9.0/go.mod h1:a\nexample.com/greet v1.0.0 h1:abc\nexample.com/greet v1.0.0/go.mod h1:def\nexample.com/greet v1.10.0 h1:x\nexample.com/greet v1.9.0 h1:y\n",
    );
    let updated = parse_go_lock(&lock).expect("parse");
    assert_eq!(updated["example.com/greet"], "v1.10.0");
}

#[test]
fn go_manifest_comments_and_markers() {
    let dir = dx_test_scratch::tempdir("dx-depcheck-");
    let man = dir.path().join("go.mod");
    dx_testing::write(
        &man,
        "module example.com/x\n\n// plain comment\n\ngo 1.21\n\nrequire (\n\texample.com/plat v1.0.0 // platform\n\texample.com/tst v1.0.0 // test\n\texample.com/greet v1.0.0\n)\n",
    );
    let deps = load_manifest(Language::Go, &man).expect("parse");
    assert!(deps["example.com/plat"].platform);
    assert_eq!(deps["example.com/tst"].category, "dev");
    assert_eq!(deps["example.com/greet"].category, "prod");
}

#[test]
fn go_manifest_covers_markers() {
    let dir = dx_test_scratch::tempdir("dx-depcheck-");
    let man = dir.path().join("go.mod");
    dx_testing::write(
        &man,
        "module example.com/hello\n\ngo 1.21\n\nrequire (\n\texample.com/greet v1.0.0\n\texample.com/dev v0.1.0 // depcheck:test\n\texample.com/opt v0.2.0 // optional\n)\n",
    );
    let deps = load_manifest(Language::Go, &man).expect("parse");
    assert_eq!(deps["example.com/greet"].category, "prod");
    assert_eq!(deps["example.com/dev"].category, "dev");
    assert!(deps["example.com/opt"].optional);
}

#[test]
fn go_manifest_parse_failure_is_typed() {
    let dir = dx_test_scratch::tempdir("dx-depcheck-");
    let man = dir.path().join("go.mod");
    dx_testing::write(&man, "module example.com/x\n\nrequire (\n\tlone-entry\n)\n");
    let err = load_manifest(Language::Go, &man).expect_err("malformed require block");
    assert!(err.to_string().contains("invalid go.mod"), "{err}");
}

#[test]
fn rust_lock_keeps_every_version() {
    let dir = dx_test_scratch::tempdir("dx-depcheck-");
    let lock = dir.path().join("Cargo.lock");
    dx_testing::write(
        &lock,
        r#"
[[package]]
name = "syn"
version = "1.0.109"

[[package]]
name = "syn"
version = "2.0.48"

[[package]]
name = "syn"
version = "2.0.48"
source = "git+https://example.com/syn#abc"
"#,
    );
    let pkgs = parse_rust_lock(&lock).expect("parse");
    assert_eq!(pkgs["syn"], ["1.0.109", "2.0.48"]);
}

#[test]
fn rust_lock_parses_packages() {
    let dir = dx_test_scratch::tempdir("dx-depcheck-");
    let lock = dir.path().join("Cargo.lock");
    dx_testing::write(
        &lock,
        r#"
[[package]]
name = "anyhow"
version = "1.0.0"

[[package]]
name = "hello"
version = "0.0.0"
"#,
    );
    let pkgs = parse_rust_lock(&lock).expect("parse");
    assert_eq!(pkgs["anyhow"], ["1.0.0"]);
}

#[test]
fn rust_manifest_covers_all_categories() {
    let dir = dx_test_scratch::tempdir("dx-depcheck-");
    let man = dir.path().join("Cargo.toml");
    dx_testing::write(
        &man,
        r#"
[dependencies]
anyhow = "1"
opt-feat = { version = "1", optional = true }

[dev-dependencies]
helper = "2"

[build-dependencies]
codegen = "3"

[target.'cfg(target_os = "windows")'.dependencies]
win-only = "1"
"#,
    );
    let deps = load_manifest(Language::Rust, &man).expect("parse");
    assert_eq!(deps["anyhow"].category, "prod");
    assert!(deps["opt-feat"].optional);
    assert_eq!(deps["helper"].category, "dev");
    assert_eq!(deps["codegen"].category, "build");
    assert!(deps["win-only"].platform);
}

#[test]
fn rust_manifest_keeps_alias_for_renamed_crate() {
    let dir = dx_test_scratch::tempdir("dx-depcheck-");
    let man = dir.path().join("Cargo.toml");
    dx_testing::write(
        &man,
        "[dependencies]\njson = { package = \"serde_json\", version = \"1\" }\n\n[target.'cfg(unix)'.dependencies]\npm2 = { package = \"Proc-Macro2\", version = \"1\" }\n",
    );
    let deps = load_manifest(Language::Rust, &man).expect("parse");
    assert_eq!(deps["json"].raw, "json");
    assert_eq!(deps["json"].package, "serde_json");
    assert_eq!(deps["pm2"].raw, "pm2");
    assert_eq!(deps["pm2"].package, "proc-macro2");
}

#[test]
fn rust_manifest_odd_values_and_target_sections() {
    let dir = dx_test_scratch::tempdir("dx-depcheck-");
    let man = dir.path().join("Cargo.toml");
    dx_testing::write(
        &man,
        r#"
[dependencies]
int-ver = { version = 1 }
float-ver = { version = 1.5 }
bool-ver = { version = true }
arr-ver = { version = ["1"] }
odd = ["1"]

[target]
plain = "x"

[target.'cfg(unix)'.dev-dependencies]
dev-plat = "1"

[target.'cfg(unix)'.build-dependencies]
build-tab = { version = "2" }
weird = ["3"]
"#,
    );
    let deps = load_manifest(Language::Rust, &man).expect("parse");
    assert_eq!(deps["int-ver"].spec, "1");
    assert_eq!(deps["float-ver"].spec, "1.5");
    assert_eq!(deps["bool-ver"].spec, "true");
    assert_eq!(deps["arr-ver"].spec, "*");
    assert_eq!(deps["odd"].spec, "*");
    assert_eq!(deps["dev-plat"].category, "dev");
    assert!(deps["dev-plat"].platform);
    assert_eq!(deps["build-tab"].category, "build");
    assert_eq!(deps["build-tab"].spec, "2");
    assert_eq!(deps["weird"].category, "build");
    assert_eq!(deps["weird"].spec, "*");
}

#[test]
fn rust_manifest_same_crate_in_two_tables() {
    let dir = dx_test_scratch::tempdir("dx-depcheck-");
    let cases = [
        (
            "[dev-dependencies]\nfoo = \"2\"\n\n[dependencies]\nfoo = { version = \"1\", optional = true }\n",
            "prod",
            "1",
            false,
        ),
        (
            "[dependencies]\nfoo = { version = \"1\", optional = true }\n\n[dev-dependencies]\nfoo = \"2\"\n",
            "prod",
            "1",
            false,
        ),
        (
            "[build-dependencies]\nfoo = \"3\"\n\n[dependencies]\nfoo = \"1\"\n",
            "prod",
            "1",
            false,
        ),
        (
            "[dependencies]\nfoo = \"1\"\n\n[build-dependencies]\nfoo = \"3\"\n",
            "prod",
            "1",
            false,
        ),
        (
            "[build-dependencies]\nfoo = \"3\"\n\n[dev-dependencies]\nfoo = \"2\"\n",
            "build",
            "3",
            false,
        ),
        (
            "[dev-dependencies]\nfoo = \"2\"\n\n[build-dependencies]\nfoo = \"3\"\n",
            "build",
            "3",
            false,
        ),
        (
            "[target.'cfg(unix)'.dev-dependencies]\nfoo = \"2\"\n\n[dependencies]\nfoo = \"1\"\n",
            "prod",
            "1",
            false,
        ),
        (
            "[dependencies]\nfoo = \"1\"\n\n[target.'cfg(unix)'.dev-dependencies]\nfoo = \"2\"\n",
            "prod",
            "1",
            false,
        ),
        (
            "[target.'cfg(unix)'.dependencies]\nfoo = \"4\"\n\n[dependencies]\nfoo = \"1\"\n",
            "prod",
            "1",
            false,
        ),
        (
            "[dependencies]\nfoo = \"1\"\n\n[target.'cfg(unix)'.dependencies]\nfoo = \"4\"\n",
            "prod",
            "1",
            false,
        ),
        (
            "[target.'cfg(unix)'.dependencies]\nfoo = \"4\"\n\n[dev-dependencies]\nfoo = \"2\"\n",
            "prod",
            "4",
            true,
        ),
        (
            "[dev-dependencies]\nfoo = \"2\"\n\n[target.'cfg(unix)'.dependencies]\nfoo = \"4\"\n",
            "prod",
            "4",
            true,
        ),
        (
            "[target.'cfg(unix)'.dependencies]\nfoo = { version = \"4\", optional = true }\n",
            "prod",
            "4",
            true,
        ),
    ];
    for (i, &(toml, cat, spec, platform)) in cases.iter().enumerate() {
        let man = dir.path().join(format!("Cargo{i}.toml"));
        dx_testing::write(&man, toml);
        let deps = load_manifest(Language::Rust, &man).expect("parse");
        assert_eq!(deps.len(), 1, "{toml}");
        let foo = &deps["foo"];
        assert_eq!(foo.category, cat, "{toml}");
        assert_eq!(foo.spec, spec, "{toml}");
        assert_eq!(foo.platform, platform, "{toml}");
        assert_eq!(foo.optional, toml.contains("optional"), "{toml}");
    }
}
