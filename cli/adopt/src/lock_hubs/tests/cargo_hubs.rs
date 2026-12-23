use super::{Block, arg, blocks, expand, hub_block, plan, planned};
use crate::lock_hubs::tags::{build_script_cc_env_annotation, string, tag};
use crate::lock_hubs::{MODULE_FILE, plan_lock_hubs};
use crate::version::repo_text;
use dx_module_bazel::{Arg, ModuleFile, NewTag};
use dx_platforms::RUST_TRIPLES;
use dx_test_scratch::{tempdir, write};

fn annotation(blocks: &[Block]) -> (Vec<String>, &NewTag) {
    let [ref cargo] = *blocks else {
        panic!("one cargo block: {blocks:?}");
    };
    let [ref from_cargo, ref annotation] = *cargo.tags.as_slice() else {
        panic!("from_cargo and an annotation: {cargo:?}");
    };
    assert_eq!(from_cargo.name, "from_cargo", "{cargo:?}");
    assert_eq!(annotation.name, "annotation", "{cargo:?}");
    let toolchains = annotation
        .args
        .iter()
        .find_map(|entry| match entry {
            (key, Arg::List(labels)) if key == "build_script_toolchains" => Some(labels.clone()),
            _ => None,
        })
        .expect("build_script_toolchains");
    (toolchains, annotation)
}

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
    let blocks = planned(&hubs);
    assert_eq!(blocks[0].extension, "@dx//rust:extensions.bzl");
    assert_eq!(annotation(&blocks).0, ["@dx//rust:build_script_cc_env"]);
}

#[test]
fn cargo_hub_matches_the_rust_readme_example() {
    let hubs = plan(&[
        (expand("<cargo:lock>"), ""),
        (expand("<cargo:manifest>"), "[package]\nname = \"app\"\n"),
    ]);
    let mut planned = planned(&hubs);
    let _annotation = planned[0].tags.pop();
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
    let (toolchains, annotation) = annotation(&blocks);
    assert_eq!(toolchains, ["@rules_dx//rust:build_script_cc_env"]);
    let Some(&(_, Arg::Dict(ref env))) = annotation
        .args
        .iter()
        .find(|entry| entry.0 == "build_script_env")
    else {
        panic!("build_script_env: {annotation:?}");
    };
    assert_ne!(env.as_slice(), []);
    for (var, value) in env {
        let tool = if var.starts_with("AR_") {
            "MSVC_LIB"
        } else {
            var
        };
        assert_eq!(*value, format!("$(DX_BS_{tool})"));
    }
    assert!(annotation.args.contains(&("crate".to_owned(), string("*"))));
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
    assert_eq!(
        blocks,
        [hub_block(
            "cargo",
            vec![from_cargo, annotation.clone()],
            &["crates"]
        )]
    );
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

#[test]
fn rules_dx_build_scripts_get_the_planned_cc_env() {
    let module = ModuleFile::parse(&repo_text("MODULE.bazel")).expect("MODULE.bazel parses");
    let every_crate = module
        .calls()
        .iter()
        .find(|call| call.name.ends_with(".annotation") && call.str("crate") == Some("*"))
        .expect("the annotation of every crate");
    let planned = build_script_cc_env_annotation("rules_dx");
    let env = planned
        .args
        .iter()
        .find_map(|entry| (entry.0 == "build_script_env").then_some(&entry.1))
        .expect("planned build_script_env");
    assert_eq!(
        &arg(every_crate
            .arg("build_script_env")
            .expect("build_script_env")),
        env
    );
}
