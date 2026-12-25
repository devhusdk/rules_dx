use super::{blocks, expand, hub_block, plan, planned};
use crate::lock_hubs::tags::{string, tag};
use crate::lock_hubs::{MODULE_FILE, plan_lock_hubs};
use crate::version::repo_text;
use dx_module_bazel::{Arg, ModuleFile};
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
fn cargo_hub_extension_uses_the_rules_dx_repo_name() {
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
    let blocks = planned(&hubs);
    assert_eq!(blocks[0].extension, "@dx//rust:extensions.bzl");
}

#[test]
fn cargo_hub_matches_the_rust_readme_example() {
    let hubs = plan(&[
        (expand("<cargo:lock>"), ""),
        (expand("<cargo:manifest>"), "[package]\nname = \"app\"\n"),
    ]);
    let planned = planned(&hubs);
    let readme = repo_text("rust/README.md");
    let example = readme
        .split("```starlark\n")
        .filter_map(|fenced| fenced.split_once("```").map(|block| block.0))
        .find(|block| {
            ModuleFile::parse(block).is_ok_and(|file| {
                file.calls()
                    .iter()
                    .any(|call| call.name.ends_with(".from_cargo"))
            })
        })
        .expect("README hub example");
    assert_eq!(planned, blocks(example));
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
    let blocks = planned(&hubs);
    let from_cargo = tag(
        "from_cargo",
        vec![
            ("name", string("crates")),
            ("cargo_lock", string(expand("//:<cargo:lock>"))),
            ("cargo_toml", string(expand("//:<cargo:manifest>"))),
            ("incompatible_no_root_alias_targets", Arg::Bool(true)),
            ("incompatible_no_root_crate_data", Arg::Bool(true)),
            (
                "platform_triples",
                Arg::List(RUST_TRIPLES.map(str::to_owned).to_vec()),
            ),
        ],
    );
    assert_eq!(blocks, [hub_block("cargo", vec![from_cargo], &["crates"])]);
    assert!(hubs.notes.is_empty(), "{:?}", hubs.notes);
}

#[test]
fn rules_dx_crate_hub_resolves_every_rust_triple() {
    let module = ModuleFile::parse(&repo_text("MODULE.bazel")).expect("MODULE.bazel parses");
    let hub = module
        .calls()
        .iter()
        .find(|call| call.name.ends_with(".from_cargo") && call.str("name") == Some("dx_crates"))
        .expect("dx_crates hub");
    assert_eq!(hub.str_list("platform_triples"), RUST_TRIPLES);
}
