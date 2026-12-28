use super::{MODULE, blocks, expand, hub_block, new_text, plan, planned};
use crate::lock_hubs::lookup::hub_of;
use crate::lock_hubs::tags::{string, tag};
use crate::lock_hubs::{LockHubs, MODULE_FILE, in_dir, plan_lock_hubs};
use crate::version::repo_text;
use dx_module_bazel::{Arg, ModuleFile, NewTag};
use dx_platforms::RUST_TRIPLES;
use dx_test_scratch::{tempdir, write};
use std::path::Path;

const PACKAGE: &str = "[package]\nname = \"app\"\n";
const WORKSPACE: &str = "[workspace]\nmembers = []\n";

fn from_cargo(name: &str, package: &str) -> NewTag {
    tag(
        "from_cargo",
        vec![
            ("name", string(name)),
            (
                "cargo_lock",
                string(&format!("{package}:{}", expand("<cargo:lock>"))),
            ),
            (
                "cargo_toml",
                string(&format!("{package}:{}", expand("<cargo:manifest>"))),
            ),
            ("incompatible_no_root_alias_targets", Arg::Bool(true)),
            ("incompatible_no_root_crate_data", Arg::Bool(true)),
            (
                "platform_triples",
                Arg::List(RUST_TRIPLES.map(str::to_owned).to_vec()),
            ),
        ],
    )
}

fn plan_in(root: &Path, module: &str, crates: &[(&str, &str)]) -> LockHubs {
    write(root, MODULE_FILE, module).unwrap();
    for &(folder, manifest) in crates {
        write(root, &in_dir(folder, expand("<cargo:lock>")), "").unwrap();
        write(root, &in_dir(folder, expand("<cargo:manifest>")), manifest).unwrap();
    }
    plan_lock_hubs(&crate::SourceTree::changing(root)).expect("plan")
}

#[test]
fn every_cargo_lock_gets_a_hub_of_its_own() {
    let dir = tempdir("lock_hubs_cargo_folders");
    let hubs = plan_in(
        dir.path(),
        MODULE,
        &[
            ("", "[workspace]\nexclude = [\"bindings\"]\n"),
            ("bindings/node", PACKAGE),
            ("bindings/python", PACKAGE),
            ("tools", WORKSPACE),
        ],
    );
    assert_eq!(hubs.notes, Vec::<String>::new());
    assert_eq!(
        planned(&hubs),
        [hub_block(
            "cargo",
            vec![
                from_cargo("crates", "//"),
                from_cargo("crates_bindings_node", "//bindings/node"),
                from_cargo("crates_bindings_python", "//bindings/python"),
                from_cargo("crates_tools", "//tools"),
            ],
            &[
                "crates",
                "crates_bindings_node",
                "crates_bindings_python",
                "crates_tools",
            ],
        )]
    );
    assert_eq!(
        plan_in(dir.path(), new_text(&hubs), &[]),
        LockHubs::default()
    );
}

#[test]
fn a_cargo_folder_hub_takes_a_free_name() {
    let dir = tempdir("lock_hubs_cargo_names");
    let cargo = hub_of("cargo").expect("hub");
    let module = format!(
        "{MODULE}bazel_dep(name = \"crates_web\", version = \"1.0.0\")\ncargo = use_extension(\"{}\", \"cargo\")\ncargo.from_cargo(name = \"crates_a_b\", cargo_lock = \"//old:{}\")\n",
        cargo.extension,
        expand("<cargo:lock>"),
    );
    let hubs = plan_in(
        dir.path(),
        &module,
        &[
            ("a/b", PACKAGE),
            ("a_b", PACKAGE),
            ("old", PACKAGE),
            ("web", PACKAGE),
        ],
    );
    assert_eq!(hubs.notes, Vec::<String>::new());
    let file = ModuleFile::parse(new_text(&hubs)).expect("module");
    let locks: Vec<(&str, Option<String>)> = file
        .cargo_hubs()
        .expect("hubs")
        .iter()
        .map(|hub| (hub.name, hub.cargo_lock.map(str::to_owned)))
        .collect();
    let label = |package: &str| Some(format!("//{package}:{}", expand("<cargo:lock>")));
    assert_eq!(
        locks,
        [
            ("crates_a_b", label("old")),
            ("crates_a_b_2", label("a/b")),
            ("crates_a_b_3", label("a_b")),
            ("crates_web_2", label("web")),
        ]
    );
}

#[test]
fn a_taken_root_hub_name_leaves_the_folder_hubs_wired() {
    let dir = tempdir("lock_hubs_cargo_taken_root");
    let module = format!("{MODULE}bazel_dep(name = \"crates\", version = \"1.0.0\")\n");
    let hubs = plan_in(
        dir.path(),
        &module,
        &[
            ("", "[workspace]\nexclude = [\"tools\"]\n"),
            ("tools", WORKSPACE),
        ],
    );
    assert_eq!(hubs.notes.len(), 1, "{:?}", hubs.notes);
    let file = ModuleFile::parse(new_text(&hubs)).expect("module");
    let names: Vec<&str> = file
        .cargo_hubs()
        .expect("hubs")
        .iter()
        .map(|hub| hub.name)
        .collect();
    assert_eq!(names, ["crates_tools"]);
}

#[test]
fn a_cargo_lock_that_cargo_does_not_read_gets_a_note() {
    let dir = tempdir("lock_hubs_cargo_member");
    let hubs = plan_in(
        dir.path(),
        MODULE,
        &[
            ("rs", "[workspace]\nmembers = [\"app\"]\n"),
            ("rs/app", PACKAGE),
        ],
    );
    assert_eq!(
        planned(&hubs),
        [hub_block(
            "cargo",
            vec![from_cargo("crates_rs", "//rs")],
            &["crates_rs"],
        )]
    );
    assert_eq!(hubs.notes.len(), 1, "{:?}", hubs.notes);
    assert!(
        hubs.notes[0].contains(expand("rs/app/<cargo:lock>"))
            && hubs.notes[0].contains(expand("rs/<cargo:manifest>")),
        "{:?}",
        hubs.notes
    );
}

#[test]
fn a_broken_cargo_folder_does_not_stop_the_others() {
    let dir = tempdir("lock_hubs_cargo_broken");
    let hubs = plan_in(
        dir.path(),
        MODULE,
        &[("broken", "[package\n"), ("tools", PACKAGE)],
    );
    assert_eq!(
        planned(&hubs),
        [hub_block(
            "cargo",
            vec![from_cargo("crates_tools", "//tools")],
            &["crates_tools"],
        )]
    );
    assert_eq!(hubs.notes.len(), 1, "{:?}", hubs.notes);
    assert!(
        hubs.notes[0].contains(expand("broken/<cargo:lock>")),
        "{:?}",
        hubs.notes
    );
}

#[test]
fn a_vendored_crate_gets_no_hub() {
    let dir = tempdir("lock_hubs_cargo_vendored");
    write(dir.path(), "vendor/itoa/.cargo-checksum.json", "{}").unwrap();
    assert_eq!(
        plan_in(dir.path(), MODULE, &[("vendor/itoa", PACKAGE)]),
        LockHubs::default()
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
    assert_eq!(
        blocks,
        [hub_block(
            "cargo",
            vec![from_cargo("crates", "//")],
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
