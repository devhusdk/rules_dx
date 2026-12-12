use crate::test_support::Harness;
use std::fs;

pub(super) const HELLO_CARGO: &str = "rust/tests/fixtures/hello/Cargo.toml";

pub(super) const CONSUMER_MODULE: &str = "uv = use_extension(\"@rules_py//uv:extensions.bzl\", \"uv\")\nuv.project(hub_name = \"pypi\", pyproject = \"//apps/frontend:pyproject.toml\", lock = \"//apps/frontend:uv.lock\")\n";

pub(super) const GHA_SHA: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

fn cargo_module(dir: &str) -> String {
    format!(
        "bazel_dep(name = \"rules_rs\", version = \"0.2.6\")\n\ncrate = use_extension(\"@rules_rs//rs:extensions.bzl\", \"crate\")\ncrate.from_cargo(\n    name = \"dx_crates\",\n    cargo_lock = \"//{dir}:Cargo.lock\",\n    cargo_toml = \"//{dir}:Cargo.toml\",\n)\n"
    )
}

/// One manifest is the workspace root; several become members of a root virtual manifest.
pub(super) fn seed_cargo(harness: &Harness, manifests: &[(&str, &str)]) {
    if let [(path, _)] = *manifests {
        let dir = path.strip_suffix("/Cargo.toml").expect("member manifest");
        harness.write_source("MODULE.bazel", &cargo_module(dir));
    } else {
        let members = manifests
            .iter()
            .map(|entry| {
                format!(
                    "\"{}\"",
                    entry.0.strip_suffix("/Cargo.toml").expect("member")
                )
            })
            .collect::<Vec<_>>()
            .join(", ");
        harness.write_source("MODULE.bazel", &cargo_module(""));
        harness.write_source(
            "Cargo.toml",
            &format!("[workspace]\nmembers = [{members}]\n"),
        );
    }
    for entry in manifests {
        harness.write_source(entry.0, entry.1);
    }
}

pub(super) fn seed(harness: &Harness, path: &str, text: &str) {
    if path.ends_with("Cargo.toml") {
        seed_cargo(harness, &[(path, text)]);
    } else {
        harness.write_source(path, text);
    }
}

pub(super) fn assert_unchanged(harness: &Harness, files: &[(&str, &str)]) {
    for entry in files {
        assert_eq!(
            fs::read(harness.workspace.join(entry.0)).expect("unchanged"),
            entry.1.as_bytes(),
            "{}",
            entry.0
        );
    }
}

pub(super) fn read(harness: &Harness, path: &str) -> String {
    fs::read_to_string(harness.workspace.join(path)).expect("manifest")
}
