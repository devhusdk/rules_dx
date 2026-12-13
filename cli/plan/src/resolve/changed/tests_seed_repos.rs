use super::seed_repos::{Modules, content_changed, module_overrides, owner};
use alloc::collections::{BTreeMap, BTreeSet};
use dx_test_scratch::write;

const REPOS: [&str; 8] = [
    "rules_js+",
    "rules_js++npm+pkg",
    "user+1.0",
    "user+1.0+ext+r",
    "other+",
    "other++ext+q",
    "other++ext+late",
    "+pins+x",
];

fn origins() -> BTreeMap<String, String> {
    [
        ("rules_js++npm+pkg", "rules_js+"),
        ("user+1.0+ext+r", "bazel_tools"),
        ("other++ext+q", "other+"),
        ("other++ext+late", "bazel_tools"),
        ("+pins+x", "user+1.0"),
    ]
    .into_iter()
    .map(|(repo, origin)| (repo.to_owned(), origin.to_owned()))
    .collect()
}

fn modules() -> Modules {
    let deps = |names: &[&str]| names.iter().map(|name| (*name).to_owned()).collect();
    Modules {
        deps: [
            ("w".to_owned(), deps(&["user", "other"])),
            ("user".to_owned(), deps(&["rules_js"])),
        ]
        .into(),
        root: "w".to_owned(),
    }
}

fn changed(repos: &[&str], injected: &BTreeSet<(String, String)>) -> Vec<String> {
    let repos: BTreeSet<String> = repos.iter().map(|repo| (*repo).to_owned()).collect();
    content_changed(&repos, &origins(), &REPOS, &modules(), injected)
        .into_iter()
        .collect()
}

#[test]
fn canonical_names_split_into_their_module_and_extension() {
    assert_eq!(owner("rules_js+"), ("rules_js+".to_owned(), None));
    assert_eq!(
        owner("user+1.0+ext+r"),
        ("user+1.0".to_owned(), Some("ext"))
    );
    assert_eq!(
        owner("rules_js++npm+pkg"),
        ("rules_js+".to_owned(), Some("npm"))
    );
    assert_eq!(owner("+pins+x"), (String::new(), Some("pins")));
}

#[test]
fn a_changed_repo_reaches_the_repos_made_by_rules_of_its_module_and_its_users() {
    assert_eq!(
        changed(&["rules_js+"], &BTreeSet::new()),
        ["+pins+x", "rules_js+", "rules_js++npm+pkg"]
    );
    assert_eq!(
        changed(&["other+"], &BTreeSet::new()),
        ["other+", "other++ext+q"]
    );
}

#[test]
fn a_changed_extension_repo_reaches_its_module_and_injected_extensions() {
    let injected: BTreeSet<(String, String)> = [("other+".to_owned(), "ext".to_owned())].into();
    assert_eq!(
        changed(&["other++ext+late"], &BTreeSet::new()),
        ["other++ext+late", "other++ext+q"],
        "the module that loads from its extension repos"
    );
    assert_eq!(changed(&["+pins+x"], &BTreeSet::new()), ["+pins+x"]);
    assert_eq!(
        changed(&["+pins+x"], &injected),
        ["+pins+x", "other++ext+q"],
        "a root extension change reaches the extensions the root overrides"
    );
}

#[test]
fn module_overrides_record_each_override_with_its_extension() {
    let scratch = dx_test_scratch::tempdir("dx-seed-repos-");
    let root = scratch.path();
    write(
        root,
        "MODULE.bazel",
        "module(name = \"w\")\ne = use_extension(\"@other//:ext.bzl\", \"ext\")\noverride_repo(e, q = \"mine\")\ninclude(\"//:more.MODULE.bazel\")\n",
    )
    .unwrap();
    write(
        root,
        "more.MODULE.bazel",
        "f = use_extension(\"//:pins.bzl\", \"pins\")\ninject_repo(f, \"mine\")\n",
    )
    .unwrap();
    let overrides = module_overrides(root).expect("overrides");
    assert_eq!(
        overrides.text,
        "@other//:ext.bzl ext override_repo(e, q = \"mine\")\n//:pins.bzl pins inject_repo(f, \"mine\")\n"
    );
    assert_eq!(
        overrides.extensions,
        [
            ("//:pins.bzl".to_owned(), "pins".to_owned()),
            ("@other//:ext.bzl".to_owned(), "ext".to_owned()),
        ]
        .into()
    );
    write(
        root,
        "MODULE.bazel",
        "override_repo(unknown, q = \"mine\")\n",
    )
    .unwrap();
    assert!(module_overrides(root).is_none(), "an unknown extension");
}
