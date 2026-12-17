use super::support::{extension, global, impact, packages};
use crate::load_graph::impact::bzl_impact;
use dx_test_scratch::write;

#[test]
fn extension_files_fail_on_parse_errors() {
    let scratch = dx_test_scratch::tempdir("dx-ext-error-");
    let root = scratch.path();
    write(
        root,
        "MODULE.bazel",
        "module(name = \"demo\")\nx = use_extension(\"//tools:ext.bzl\", \"x\")\n",
    )
    .unwrap();
    write(root, "tools/ext.bzl", "load(\":a.bzl\"\n").unwrap();
    let changed = ["tools/a.bzl".to_owned()];
    let error = bzl_impact(root, &changed, &[]).expect_err("parse error");
    assert!(error.message().starts_with("tools/ext.bzl: "), "{error}");
    write(root, "MODULE.bazel", "module(name = \n").unwrap();
    let module_error = bzl_impact(root, &changed, &[]).expect_err("module parse error");
    assert!(
        module_error.message().starts_with("MODULE.bazel: "),
        "{module_error}"
    );
}

#[test]
fn extension_files_follow_the_loads_their_symbol_reads() {
    let scratch = dx_test_scratch::tempdir("dx-ext-helper-");
    let root = scratch.path();
    write(
        root,
        "MODULE.bazel",
        "module(name = \"demo\", repo_name = \"own\")\nx = use_extension(\"//tools:ext.bzl\", \"x\")\ny = use_extension(\"//tools:ext.bzl\", \"y\")\n",
    ).unwrap();
    write(
        root,
        "tools/ext.bzl",
        "load(\":helper.bzl\", \"h\")\nload(\"@demo//lib:shared.bzl\", \"s\")\nload(\"@own//lib:own.bzl\", \"o\")\nload(\"@bazel_tools//tools/build_defs/repo:http.bzl\", \"http_archive\")\nload(\"//lib:only_y.bzl\", \"Y\")\n\ndef _x_impl(ctx):\n    http_archive(name = h + s)\n\nx = module_extension(implementation = _x_impl, doc = o)\n\ny = module_extension(implementation = lambda ctx: Y)\n",
    ).unwrap();
    write(
        root,
        "tools/helper.bzl",
        "load(\"//lib:deep.bzl\", \"d\")\nload(\"//lib:unused.bzl\", \"u\")\n\nh = d\n",
    )
    .unwrap();
    write(root, "lib/shared.bzl", "S = 1\n").unwrap();
    write(root, "lib/own.bzl", "O = 1\n").unwrap();
    write(root, "lib/deep.bzl", "D = 1\n").unwrap();
    write(root, "lib/unused.bzl", "U = 1\n").unwrap();
    write(root, "lib/only_y.bzl", "Y = 1\n").unwrap();
    write(
        root,
        "app/BUILD.bazel",
        "load(\"//lib:shared.bzl\", \"s\")\n",
    )
    .unwrap();
    assert_eq!(
        impact(
            root,
            &[
                "lib/deep.bzl",
                "lib/only_y.bzl",
                "lib/own.bzl",
                "lib/shared.bzl",
                "lib/unused.bzl",
                "tools/ext.bzl",
                "tools/helper.bzl"
            ],
            &[]
        ),
        [
            extension("lib/deep.bzl", &["x"], &[]),
            extension("lib/only_y.bzl", &["y"], &[]),
            extension("lib/own.bzl", &["x"], &[]),
            extension("lib/shared.bzl", &["x"], &["//app:all"]),
            packages("lib/unused.bzl", &[]),
            extension("tools/ext.bzl", &["x", "y"], &[]),
            extension("tools/helper.bzl", &["x"], &[]),
        ]
    );
}

#[test]
fn extension_files_name_direct_extensions_and_repo_rules() {
    let scratch = dx_test_scratch::tempdir("dx-ext-direct-");
    let root = scratch.path();
    write(
        root,
        "MODULE.bazel",
        "module(name = \"demo\")\nx = use_extension(\"//tools/ext:x.bzl\", \"x\")\nr = use_repo_rule(repo_rule_bzl_file = \"@@//tools:repo.bzl\", repo_rule_name = \"r\")\ny = use_extension(\":root.bzl\", \"y\")\n",
    ).unwrap();
    write(root, "tools/ext/x.bzl", "X = 1\n").unwrap();
    write(root, "tools/repo.bzl", "R = 1\n").unwrap();
    write(root, "root.bzl", "Y = 1\n").unwrap();
    write(root, "other.bzl", "O = 1\n").unwrap();
    assert_eq!(
        impact(
            root,
            &["other.bzl", "root.bzl", "tools/ext/x.bzl", "tools/repo.bzl"],
            &[]
        ),
        [
            packages("other.bzl", &[]),
            extension("root.bzl", &["y"], &[]),
            extension("tools/ext/x.bzl", &["x"], &[]),
            extension("tools/repo.bzl", &["r"], &[]),
        ]
    );
}

#[test]
fn extension_files_read_included_module_files() {
    let scratch = dx_test_scratch::tempdir("dx-ext-include-");
    let root = scratch.path();
    write(
        root,
        "MODULE.bazel",
        "module(name = \"demo\")\ninclude(\"//deps:go.MODULE.bazel\")\n",
    )
    .unwrap();
    write(
        root,
        "deps/go.MODULE.bazel",
        "go = use_extension(\"//deps:go.bzl\", \"go\")\n",
    )
    .unwrap();
    write(root, "deps/go.bzl", "G = 1\n").unwrap();
    assert_eq!(
        impact(root, &["deps/go.bzl"], &[]),
        [extension("deps/go.bzl", &["go"], &[])]
    );
}

#[test]
fn extension_files_skip_external_extensions_and_missing_module() {
    let scratch = dx_test_scratch::tempdir("dx-ext-external-");
    let root = scratch.path();
    write(root, "rust/extensions.bzl", "R = 1\n").unwrap();
    assert_eq!(
        impact(root, &["rust/extensions.bzl"], &[]),
        [packages("rust/extensions.bzl", &[])]
    );
    write(
        root,
        "MODULE.bazel",
        "module(name = \"demo\")\nrust = use_extension(\"@rules_rust//rust:extensions.bzl\", \"rust\")\n",
    ).unwrap();
    assert_eq!(
        impact(root, &["rust/extensions.bzl"], &[]),
        [packages("rust/extensions.bzl", &[])]
    );
}

#[test]
fn extension_files_widen_when_their_repos_reach_everything() {
    let scratch = dx_test_scratch::tempdir("dx-ext-global-");
    let root = scratch.path();
    write(
        root,
        "MODULE.bazel",
        "module(name = \"demo\")\n\
tc = use_extension(\"//e:tc.bzl\", \"tc\")\nuse_repo(tc, \"tc_repo\")\nregister_toolchains(\"@tc_repo//:all\")\n\
src = use_extension(\"//e:src.bzl\", \"src\")\nuse_repo(src, src_repo = \"real\")\n\
sink = use_extension(\"//e:sink.bzl\", \"sink\")\nsink.pin(lock = \"@src_repo//:lock\")\n\
iso = use_extension(\"//e:iso.bzl\", \"iso\", isolate = True)\n\
dyn = use_extension(\"//e:dyn.bzl\", \"dyn\")\nuse_repo(dyn, NAMES)\n\
rc = use_extension(\"//e:rc.bzl\", \"rc\")\nuse_repo(rc, \"rc_repo\")\n\
plain = use_extension(\"//e:plain.bzl\", \"plain\")\nuse_repo(plain, \"plain_repo\")\n\
dep = use_extension(\"//e:dep.bzl\", \"dep\")\nuse_repo(dep, \"dep_repo\")\n",
    )
    .unwrap();
    for name in ["tc", "src", "iso", "dyn", "rc", "plain", "dep"] {
        write(root, &format!("e/{name}.bzl"), "X = 1\n").unwrap();
    }
    write(root, "e/sink.bzl", "load(\"@dep_repo//:x.bzl\", \"x\")\n").unwrap();
    write(
        root,
        "app/BUILD.bazel",
        "load(\"@plain_repo//:defs.bzl\", \"p\")\n",
    )
    .unwrap();
    write(root, ".bazelrc", "build --@rc_repo//:flag=1\n").unwrap();
    let changed = ["dep", "dyn", "iso", "plain", "rc", "sink", "src", "tc"]
        .map(|name| format!("e/{name}.bzl"));
    let changed: Vec<&str> = changed.iter().map(String::as_str).collect();
    assert_eq!(
        impact(root, &changed, &[]),
        [
            global("e/dep.bzl", "module extension input"),
            global("e/dyn.bzl", "module extension input"),
            global("e/iso.bzl", "module extension input"),
            extension("e/plain.bzl", &["plain"], &["//app:all"]),
            global("e/rc.bzl", "module extension input"),
            extension("e/sink.bzl", &["sink"], &[]),
            global("e/src.bzl", "module extension input"),
            global("e/tc.bzl", "module extension input"),
        ]
    );
    write(root, ".bazelrc", "build --@@+plain+plain_repo//:flag=1\n").unwrap();
    assert_eq!(
        impact(root, &["e/plain.bzl"], &[]),
        [global("e/plain.bzl", "module extension input")]
    );
}
