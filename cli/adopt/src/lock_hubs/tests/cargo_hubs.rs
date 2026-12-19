use super::{MODULE, expand, new_text, plan};
use crate::lock_hubs::{MODULE_FILE, plan_lock_hubs};
use crate::version::repo_text;
use dx_platforms::RUST_TRIPLES;
use dx_test_scratch::{tempdir, write};

#[test]
fn an_extra_cargo_lock_is_reported_not_wired() {
    let hubs = plan(&[
        (expand("tools/<cargo:lock>"), ""),
        (expand("tools/<cargo:manifest>"), ""),
    ]);
    assert_eq!(hubs.edit, None);
    assert_eq!(hubs.notes.len(), 1, "{:?}", hubs.notes);
    assert!(
        hubs.notes[0].contains(expand("tools/<cargo:lock>")),
        "{:?}",
        hubs.notes
    );
}

#[test]
fn cargo_build_script_toolchain_uses_the_rules_dx_repo_name() {
    let dir = tempdir("lock_hubs_repo_name");
    write(
        dir.path(),
        MODULE_FILE,
        "module(name = \"app\")\n\nbazel_dep(name = \"rules_dx\", version = \"1.0.0\", repo_name = \"dx\")\n",
    )
    .unwrap();
    write(dir.path(), expand("<cargo:lock>"), "").unwrap();
    write(dir.path(), expand("<cargo:manifest>"), "").unwrap();
    let hubs = plan_lock_hubs(&crate::SourceTree::changing(dir.path())).expect("plan");
    let text = new_text(&hubs);
    assert!(
        text.contains("build_script_toolchains = [\"@dx//rust:build_script_cc_env\"],"),
        "{text}"
    );
    assert!(!text.contains("@rules_dx//"), "{text}");
}

#[test]
fn cargo_hub_matches_the_rust_readme_example() {
    let hubs = plan(&[
        (expand("<cargo:lock>"), ""),
        (expand("<cargo:manifest>"), "[package]\nname = \"app\"\n"),
    ]);
    let text = new_text(&hubs);
    let readme = repo_text("rust/README.md");
    let example = readme
        .split_once("cargo.from_cargo(\n")
        .and_then(|(_, rest)| rest.split_once("\n)\n"))
        .expect("README hub example")
        .0;
    assert!(text.contains(example), "{text}\n---\n{example}");
}

#[test]
fn cargo_lock_gets_a_crates_hub_on_the_workspace_manifest() {
    let hubs = plan(&[
        (expand("<cargo:lock>"), ""),
        (
            expand("<cargo:manifest>"),
            "[workspace]\nmembers = [\"app\"]\n",
        ),
        (expand("app/<cargo:manifest>"), ""),
    ]);
    let text = new_text(&hubs);
    assert!(text.starts_with(MODULE), "{text}");
    assert!(!text.contains("bazel_dep(name = \"rules_rust\""), "{text}");
    assert!(
        text.contains(
            expand("cargo.from_cargo(\n    name = \"crates\",\n    cargo_lock = \"//:<cargo:lock>\",\n    cargo_toml = \"//:<cargo:manifest>\",\n    incompatible_no_root_alias_targets = True,\n    incompatible_no_root_crate_data = True,\n    platform_triples = [\n        \"aarch64-apple-darwin\",\n")
        ),
        "{text}"
    );
    assert!(
        text.contains("cargo.annotation(\n    build_script_env = {\n        \"CC_PREFER_CLANG_CL_OVER_MSVC\": \"$(DX_BS_CC_PREFER_CLANG_CL_OVER_MSVC)\",\n        \"CFLAGS\": \"$(DX_BS_CFLAGS)\",\n        \"CXXFLAGS\": \"$(DX_BS_CXXFLAGS)\",\n        \"HOST_AR\""),
        "{text}"
    );
    assert!(
        text.contains("        \"TARGET_CXX\": \"$(DX_BS_TARGET_CXX)\",\n    },\n    build_script_toolchains = [\"@rules_dx//rust:build_script_cc_env\"],\n    crate = \"*\",\n)\nuse_repo(cargo, \"crates\")\n"),
        "{text}"
    );
    assert!(!text.contains("//app:"), "{text}");
    assert!(hubs.notes.is_empty(), "{:?}", hubs.notes);
}

#[test]
fn rules_dx_crate_hub_resolves_every_rust_triple() {
    let module = repo_text("MODULE.bazel");
    let triples = module
        .split_once("    name = \"dx_crates\",\n")
        .and_then(|(_, rest)| rest.split_once("platform_triples = [\n"))
        .and_then(|(_, rest)| rest.split_once("    ],\n"))
        .expect("dx_crates platform_triples")
        .0
        .lines()
        .map(|line| line.trim().trim_end_matches(',').trim_matches('"'))
        .collect::<Vec<_>>();
    assert_eq!(triples, RUST_TRIPLES);
}
