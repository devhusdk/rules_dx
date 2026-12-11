use super::support::{aspect, global, impact, packages, repo_effects, repo_global};
use crate::load_graph::impact::BzlImpact;
use alloc::collections::BTreeSet;
use dx_test_scratch::write;

#[test]
fn repo_impact_selects_direct_and_transitive_loaders() {
    let scratch = dx_test_scratch::scratch("dx-repo-loaders-").unwrap();
    let root = scratch.path();
    write(root, "MODULE.bazel", "module(name = \"demo\")\n").unwrap();
    write(root, "a/BUILD.bazel", "load(\"@leaf//:defs.bzl\", \"x\")\n").unwrap();
    write(root, "b/BUILD.bazel", "load(\"//lib:wrap.bzl\", \"w\")\n").unwrap();
    write(
        root,
        "lib/wrap.bzl",
        "load(\"@@leaf+//:defs.bzl\", \"x\")\n",
    )
    .unwrap();
    write(
        root,
        "c/BUILD.bazel",
        "load(\"@leaf_extra//:defs.bzl\", \"x\")\n",
    )
    .unwrap();
    write(
        root,
        "d/BUILD.bazel",
        "load(\"@@leaf+_x+y//:defs.bzl\", \"x\")\n",
    )
    .unwrap();
    assert_eq!(
        repo_effects(root, &["leaf", "leaf+", "unused"], &[]),
        [
            packages("leaf", &["//a:all"]),
            packages("leaf+", &["//b:all", "//d:all"]),
            packages("unused", &[]),
        ]
    );
}

#[test]
fn repo_impact_widens_for_extension_toolchain_and_bazelrc_and_aspects_for_aspects() {
    let scratch = dx_test_scratch::scratch("dx-repo-global-").unwrap();
    let root = scratch.path();
    write(
        root,
        "MODULE.bazel",
        "module(name = \"demo\")\nx = use_extension(\"//tools:ext.bzl\", \"x\")\nregister_toolchains(\"//tc:all\")\n",
    ).unwrap();
    write(root, "tools/ext.bzl", "load(\"@ext//:defs.bzl\", \"e\")\n").unwrap();
    write(root, "tc/BUILD.bazel", "load(\"@tc//:defs.bzl\", \"t\")\n").unwrap();
    write(root, "asp/aspect.bzl", "load(\"@asp//:defs.bzl\", \"a\")\n").unwrap();
    write(
        root,
        "rc/aspect.bzl",
        "load(\"@rc_tool//:defs.bzl\", \"r\")\n",
    )
    .unwrap();
    write(
        root,
        ".bazelrc",
        "build --platforms=@plat//:p\nbuild:ci --@flag//:f=1\nbuild --aspects=//rc:aspect.bzl%r\n",
    )
    .unwrap();
    assert_eq!(
        repo_effects(
            root,
            &["asp", "ext", "flag", "own", "plat", "rc_tool", "tc"],
            &["//asp:aspect.bzl%a", "@own//:a.bzl%a"]
        ),
        [
            (
                "asp".to_owned(),
                aspect("aspect loads @asp", &["//asp:aspect.bzl%a"], &[], &[])
            ),
            (
                "ext".to_owned(),
                BzlImpact::Extensions {
                    names: BTreeSet::from(["x".to_owned()]),
                    packages: BTreeSet::new(),
                }
            ),
            repo_global("flag", "bazelrc names"),
            (
                "own".to_owned(),
                aspect("aspect loads @own", &["@own//:a.bzl%a"], &[], &[])
            ),
            repo_global("plat", "bazelrc names"),
            repo_global("rc_tool", "bazelrc aspect loads"),
            repo_global("tc", "toolchain input loads"),
        ]
    );
}

#[test]
fn repos_passed_to_other_calls_reach_everything() {
    let scratch = dx_test_scratch::scratch("dx-ext-passed-repo-").unwrap();
    let root = scratch.path();
    let module = "module(name = \"demo\")\n\
http_file = use_repo_rule(\"@bazel_tools//tools/build_defs/repo:http.bzl\", \"http_file\")\n\
http_file(name = \"protoc_bin\", urls = [\"a\"])\n\
http_file(name = \"injected\", urls = [\"b\"])\n\
http_file(name = \"plain_repo\", urls = [\"c\"])\n\
crate = use_extension(\"//e:crate.bzl\", \"crate\")\n\
crate.annotation(build_script_data = [\"@protoc_bin//file\"])\n\
VIA_VAR = '@via_var//file'\n\
crate.annotation(build_script_data = [VIA_VAR])\n\
other = use_extension(\"//e:other.bzl\", \"other\")\n\
inject_repo(other, \"injected\")\n\
override_repo(other, tool = \"overridden\")\n";
    write(root, "MODULE.bazel", module).unwrap();
    write(root, "e/crate.bzl", "TOOL = \"@bzl_named//:tool\"\n").unwrap();
    write(root, "e/other.bzl", "X = 1\n").unwrap();
    assert_eq!(
        repo_effects(
            root,
            &[
                "bzl_named",
                "injected",
                "overridden",
                "plain_repo",
                "protoc_bin",
                "via_var"
            ],
            &[]
        ),
        [
            repo_global("bzl_named", "module extension or toolchain input names"),
            repo_global("injected", "MODULE.bazel call names"),
            repo_global("overridden", "MODULE.bazel call names"),
            (
                "plain_repo".to_owned(),
                BzlImpact::Packages(BTreeSet::new())
            ),
            repo_global("protoc_bin", "MODULE.bazel call names"),
            repo_global("via_var", "MODULE.bazel call names"),
        ]
    );
    write(
        root,
        "MODULE.bazel",
        &module.replace(
            "inject_repo(other, \"injected\")",
            "inject_repo(other, *names)",
        ),
    )
    .unwrap();
    assert_eq!(
        repo_effects(root, &["plain_repo"], &[]),
        [repo_global("plain_repo", "MODULE.bazel call names")]
    );
    assert_eq!(
        impact(root, &["e/crate.bzl"], &[]),
        [global("e/crate.bzl", "module extension input")]
    );
}
