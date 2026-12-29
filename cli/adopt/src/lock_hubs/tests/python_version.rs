use super::MODULE;
use crate::AdoptError;
use crate::lock_hubs::{LockHubs, plan_lock_hubs_for_init};
use crate::source_tree::SourceTree;
use crate::status::toolchain_versions;
use dx_module_bazel::ModuleFile;
use dx_test_scratch::{tempdir, write};

fn init(module: &str, ranges: &[&str]) -> Result<LockHubs, AdoptError> {
    let dir = tempdir("lock_hubs_python_version");
    for (index, range) in ranges.iter().enumerate() {
        write(
            dir.path(),
            &format!("p{index}/pyproject.toml"),
            &format!("[project]\nname = \"p{index}\"\nrequires-python = \"{range}\"\n"),
        )
        .unwrap();
    }
    plan_lock_hubs_for_init(&SourceTree::changing(dir.path()), module.to_owned())
}

fn selected(module: &str, ranges: &[&str]) -> Vec<String> {
    let hubs = init(module, ranges).expect("plan");
    let text = hubs.edit.map_or_else(|| module.to_owned(), |edit| edit.new);
    let parsed = ModuleFile::parse(&text).expect("MODULE.bazel parses");
    toolchain_versions([&parsed], "python").versions
}

#[test]
fn init_selects_the_lowest_python_that_every_project_allows() {
    let cases: [(&[&str], &[&str]); 4] = [
        (&[], &[]),
        (&[">=3.9", "<3.13"], &[]),
        (&[">=3.13"], &["3.13"]),
        (&[">=3.10", "==3.13.*"], &["3.13"]),
    ];
    for (ranges, versions) in cases {
        assert_eq!(selected(MODULE, ranges), versions, "{ranges:?}");
    }
}

#[test]
fn init_keeps_the_python_the_root_module_selects() {
    let module = format!(
        "{MODULE}py = use_extension(\"@rules_dx//python:extensions.bzl\", \"python\")\npy.toolchain(python_version = \"3.12\")\n"
    );
    assert_eq!(selected(&module, &[">=3.13"]), ["3.12"]);
}

#[test]
fn init_names_the_projects_no_single_python_fits() {
    let error = init(MODULE, &["<3.13", ">=3.9", ">=3.13"]).expect_err("no Python fits");
    let message = format!("{error}");
    for (manifest, named) in [
        ("p0/pyproject.toml", true),
        ("p1/pyproject.toml", false),
        ("p2/pyproject.toml", true),
    ] {
        assert_eq!(message.contains(manifest), named, "{message}");
    }
}
