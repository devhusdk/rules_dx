use super::support::{extension, global, impact, packages};
use crate::load_graph::bazelrc::bazelrc_flag_targets;
use crate::load_graph::build_files::build_file_labels;
use crate::load_graph::graph::{external_repos, roots_loading};
use crate::load_graph::impact::bzl_impact;
use crate::load_graph::toolchains::pattern_builds;
use alloc::collections::{BTreeMap, BTreeSet};
use dx_test_scratch::write;

#[test]
fn computed_toolchain_pattern_fails() {
    let scratch = dx_test_scratch::tempdir("dx-load-toolchain-computed-");
    let root = scratch.path();
    let changed = ["defs.bzl".to_owned()];
    for call in [
        "register_toolchains(*TCS)",
        "register_toolchains(NAME)",
        "register_execution_platforms(\"//p:all\", NAME)",
    ] {
        write(
            root,
            "MODULE.bazel",
            &format!("module(name = \"demo\")\n{call}\n"),
        )
        .unwrap();
        let error = bzl_impact(root, &changed, &[]).expect_err("computed pattern");
        let name = call.split('(').next().unwrap_or_default();
        assert!(
            error.message().starts_with(&format!(
                "MODULE.bazel: {name} at line 2 has no literal target pattern"
            )),
            "{error}"
        );
    }
}

#[test]
fn computed_module_calls_leave_the_name_only_graphs_alone() {
    let scratch = dx_test_scratch::tempdir("dx-load-names-only-");
    let root = scratch.path();
    write(
        root,
        "MODULE.bazel",
        "module(name = \"demo\", repo_name = \"alias\")\nregister_toolchains(*TCS)\next = use_extension(EXT, \"x\")\ninclude(\"//deps:gone.MODULE.bazel\")\n",
    )
    .unwrap();
    write(
        root,
        ".bazelrc",
        "build --@other//:flag=@alias//tools:value\n",
    )
    .unwrap();
    write(
        root,
        "app/BUILD.bazel",
        "load(\"@alias//lib:defs.bzl\", \"x\")\nload(\"@other//:defs.bzl\", \"y\")\n",
    )
    .unwrap();
    write(
        root,
        "lib/defs.bzl",
        "load(\"@demo//lib:inner.bzl\", \"z\")\n",
    )
    .unwrap();
    write(root, "lib/inner.bzl", "z = 1\n").unwrap();
    let roots = ["app/BUILD.bazel".to_owned()];
    assert_eq!(
        build_file_labels(root).unwrap(),
        BTreeSet::from(["@other//:defs.bzl".to_owned()])
    );
    assert_eq!(
        bazelrc_flag_targets(root).unwrap(),
        BTreeSet::from(["//tools:value".to_owned()])
    );
    assert_eq!(
        roots_loading(root, &roots, &["lib/inner.bzl".to_owned()]).unwrap(),
        BTreeSet::from(["app/BUILD.bazel".to_owned()])
    );
    assert_eq!(
        external_repos(root, &roots).unwrap(),
        BTreeMap::from([(
            "app/BUILD.bazel".to_owned(),
            BTreeSet::from(["other".to_owned()])
        )])
    );
}

#[test]
fn pattern_builds_reads_every_pattern_form() {
    let names = vec!["self".to_owned()];
    let builds: Vec<(String, String)> = ["", "a", "a/b", "c"]
        .iter()
        .map(|package| (format!("{package}/BUILD"), (*package).to_owned()))
        .collect();
    let found = |pattern| pattern_builds(pattern, "a", &names, &builds);
    let rel = |packages: &[&str]| -> Vec<String> {
        packages
            .iter()
            .map(|item| format!("{item}/BUILD"))
            .collect()
    };
    assert_eq!(found("//..."), rel(&["", "a", "a/b", "c"]));
    assert_eq!(found("//a/..."), rel(&["a", "a/b"]));
    assert_eq!(found("//a/...:all"), rel(&["a", "a/b"]));
    assert_eq!(found("//c:all"), rel(&["c"]));
    assert_eq!(found("//c"), rel(&["c"]));
    assert_eq!(found("@self//c:x"), rel(&["c"]));
    assert_eq!(found("@@self//c:x"), rel(&["c"]));
    assert_eq!(found(":x"), rel(&["a"]));
    assert_eq!(found("b:x"), rel(&["a/b"]));
    for none in ["@r//...", "@@r+//c:x", "-//c:x", "//c:", "//../c:x"] {
        assert_eq!(found(none), Vec::<String>::new(), "{none}");
    }
}

#[test]
fn toolchain_extension_files_count_for_the_repos_they_feed() {
    let scratch = dx_test_scratch::tempdir("dx-ext-repos-");
    let root = scratch.path();
    write(
        root,
        "MODULE.bazel",
        "module(name = \"demo\")\ntc = use_extension(\"//tools:api.bzl\", \"tc\")\ntc.lock(name = \"gems\", lock = \"//:gems.json\")\nuse_repo(tc, \"tc_toolchains\", \"gems\", \"launcher\", \"other\")\nregister_toolchains(\"@tc_toolchains//:all\")\n",
    )
    .unwrap();
    write(
        root,
        "tools/tc.bzl",
        "load(\"//lib:warn.bzl\", \"warn\")\nload(\"//lib:rules.bzl\", \"gem_repo\", \"hub\", \"plain\")\nload(\"//lib:names.bzl\", \"HUB\")\nload(\"//lib:tools.bzl\", \"TOOLS\")\nload(\"//lib:other.bzl\", \"OTHER\")\n\ndef _gems(mctx, tag):\n    gem_repo(name = tag.name, text = mctx.read(tag.lock))\n\ndef _impl(mctx):\n    warn(mctx.modules)\n    for mod in mctx.modules:\n        for tag in mod.tags.lock:\n            _gems(mctx, tag)\n    hub(name = HUB, build = \"alias(name = \\\"x\\\", actual = \\\"@other//:x\\\")\")\n    plain(name = \"launcher\", tools = TOOLS)\n    plain(name = \"other\", tools = OTHER)\n    return mctx.extension_metadata(reproducible = True)\n\ntc = module_extension(implementation = _impl, tag_classes = {\"lock\": tag_class(attrs = {})})\n",
    )
    .unwrap();
    write(
        root,
        "tools/api.bzl",
        "load(\":tc.bzl\", _tc = \"tc\")\n\ntc = _tc\n",
    )
    .unwrap();
    write(
        root,
        "lib/warn.bzl",
        "load(\"//lib:texts.bzl\", \"TEXT\")\n\ndef warn(modules):\n    for mod in modules:\n        print(TEXT.format(mod.name))\n",
    )
    .unwrap();
    write(root, "lib/texts.bzl", "TEXT = \"{}\"\n").unwrap();
    write(
        root,
        "lib/rules.bzl",
        "load(\"//lib:gemfile.bzl\", \"GEMFILE\")\n\ndef _gem_impl(rctx):\n    rctx.file(GEMFILE, rctx.attr.text)\n\ndef _impl(rctx):\n    rctx.file(\"BUILD.bazel\", \"\")\n\ngem_repo = repository_rule(implementation = _gem_impl)\nhub = repository_rule(implementation = _impl)\nplain = repository_rule(implementation = _impl)\n",
    )
    .unwrap();
    write(root, "lib/gemfile.bzl", "GEMFILE = \"Gemfile\"\n").unwrap();
    write(root, "lib/names.bzl", "HUB = \"tc_toolchains\"\n").unwrap();
    write(root, "lib/tools.bzl", "TOOLS = {}\n").unwrap();
    write(root, "lib/other.bzl", "OTHER = {}\n").unwrap();
    let input = "module extension input";
    assert_eq!(
        impact(
            root,
            &[
                "lib/gemfile.bzl",
                "lib/names.bzl",
                "lib/other.bzl",
                "lib/rules.bzl",
                "lib/texts.bzl",
                "lib/tools.bzl",
                "lib/warn.bzl",
                "tools/api.bzl",
                "tools/tc.bzl",
            ],
            &[]
        ),
        [
            extension("lib/gemfile.bzl", &["tc"], &[]),
            global("lib/names.bzl", input),
            global("lib/other.bzl", input),
            global("lib/rules.bzl", input),
            packages("lib/texts.bzl", &[]),
            extension("lib/tools.bzl", &["tc"], &[]),
            packages("lib/warn.bzl", &[]),
            global("tools/api.bzl", input),
            global("tools/tc.bzl", input),
        ]
    );
}

#[test]
fn toolchain_implementation_bzl_widens() {
    let scratch = dx_test_scratch::tempdir("dx-load-toolchain-impl-");
    let root = scratch.path();
    write(
        root,
        "MODULE.bazel",
        "module(name = \"demo\")\nregister_toolchains(\"//tc:all\")\n",
    )
    .unwrap();
    write(
        root,
        "tc/BUILD.bazel",
        "toolchain(\n    name = \"a\",\n    toolchain = \"@hub//:a\",\n    toolchain_type = \"//m:type\",\n)\ntoolchain(\n    name = \"b\",\n    toolchain = \"//impl:b\",\n)\n",
    ).unwrap();
    write(root, "impl/BUILD.bazel", "load(\"//impl:b.bzl\", \"b\")\n").unwrap();
    write(root, "impl/b.bzl", "B = 1\n").unwrap();
    write(
        root,
        "m/repos.bzl",
        "HUB = \"hub\"\nTEXT = str(Label(\":tool.bzl\"))\n",
    )
    .unwrap();
    write(root, "m/tool.bzl", "T = 1\n").unwrap();
    write(
        root,
        "m/BUILD.bazel",
        "load(\":repos.bzl\", \"HUB\")\nload(\":tool.bzl\", \"T\")\n",
    )
    .unwrap();
    write(root, "m/other.bzl", "O = 1\n").unwrap();
    write(
        root,
        "m/user/BUILD.bazel",
        "load(\"//m:other.bzl\", \"O\")\n",
    )
    .unwrap();
    assert_eq!(
        impact(root, &["impl/b.bzl", "m/tool.bzl", "m/other.bzl"], &[]),
        [
            global("impl/b.bzl", "toolchain input"),
            packages("m/other.bzl", &["//m/user:all"]),
            global("m/tool.bzl", "toolchain input"),
        ]
    );
}

#[test]
fn bazel_dep_toolchain_repo_named_by_data_is_not_a_toolchain_input() {
    let scratch = dx_test_scratch::tempdir("dx-load-toolchain-dep-");
    let root = scratch.path();
    write(
        root,
        "MODULE.bazel",
        "module(name = \"demo\")\nbazel_dep(name = \"protobuf\", version = \"1\")\nbazel_dep(name = \"other_dep\", version = \"1\", repo_name = \"renamed\")\nbazel_dep(name = \"none_dep\", version = \"1\", repo_name = None)\nbazel_dep(name = \"computed_dep\", version = \"1\", repo_name = COMPUTED)\nregister_toolchains(\"//tc:all\")\n",
    )
    .unwrap();
    write(
        root,
        "tc/BUILD.bazel",
        "toolchain(\n    name = \"p\",\n    toolchain = \"@protobuf//:p\",\n)\ntoolchain(\n    name = \"r\",\n    toolchain = \"@renamed//:r\",\n)\ntoolchain(\n    name = \"h\",\n    toolchain = \"@hub//:h\",\n)\ntoolchain(\n    name = \"n\",\n    toolchain = \"@none_dep//:n\",\n)\ntoolchain(\n    name = \"c\",\n    toolchain = \"@computed_dep//:c\",\n)\ntoolchain(\n    name = \"m\",\n    toolchain = \"@other_dep//:m\",\n)\n",
    )
    .unwrap();
    write(
        root,
        "data/members.bzl",
        "MEMBERS = {\n    \"protobuf\": {\"bzl\": \"@demo//q:aspect.bzl\"},\n    \"renamed\": {\"bzl\": \"//q:other.bzl\"},\n}\n",
    )
    .unwrap();
    write(
        root,
        "data/BUILD.bazel",
        "load(\":members.bzl\", \"MEMBERS\")\n",
    )
    .unwrap();
    write(root, "q/aspect.bzl", "A = 1\n").unwrap();
    write(root, "q/other.bzl", "O = 1\n").unwrap();
    for (dir, repo) in [("n", "none_dep"), ("c", "computed_dep"), ("o", "other_dep")] {
        write(
            root,
            &format!("{dir}/repos.bzl"),
            &format!("HUB = \"{repo}\"\nTEXT = str(Label(\":tool.bzl\"))\n"),
        )
        .unwrap();
        write(root, &format!("{dir}/tool.bzl"), "T = 1\n").unwrap();
        write(
            root,
            &format!("{dir}/BUILD.bazel"),
            "load(\":repos.bzl\", \"HUB\")\n",
        )
        .unwrap();
    }
    write(
        root,
        "q/user/BUILD.bazel",
        "load(\"//q:aspect.bzl\", \"A\")\nload(\"//q:other.bzl\", \"O\")\n",
    )
    .unwrap();
    write(
        root,
        "m/repos.bzl",
        "HUB = \"hub\"\nTEXT = str(Label(\":tool.bzl\"))\n",
    )
    .unwrap();
    write(root, "m/tool.bzl", "T = 1\n").unwrap();
    write(root, "m/BUILD.bazel", "load(\":repos.bzl\", \"HUB\")\n").unwrap();
    assert_eq!(
        impact(
            root,
            &[
                "c/tool.bzl",
                "m/tool.bzl",
                "n/tool.bzl",
                "o/tool.bzl",
                "q/aspect.bzl",
                "q/other.bzl",
            ],
            &[]
        ),
        [
            global("c/tool.bzl", "toolchain input"),
            global("m/tool.bzl", "toolchain input"),
            global("n/tool.bzl", "toolchain input"),
            global("o/tool.bzl", "toolchain input"),
            packages("q/aspect.bzl", &["//q/user:all"]),
            packages("q/other.bzl", &["//q/user:all"]),
        ]
    );
}

#[test]
fn toolchain_packages_from_module_widen() {
    let scratch = dx_test_scratch::tempdir("dx-load-toolchains-");
    let root = scratch.path();
    write(
        root,
        "MODULE.bazel",
        "module(name = \"demo\")\nregister_toolchains(\n    \"//tc:all\",\n    dev_dependency = True,\n)\nregister_execution_platforms(\":plat\")\n",
    ).unwrap();
    write(root, "tc/BUILD.bazel", "load(\"//rules:tc.bzl\", \"t\")\n").unwrap();
    write(root, "rules/tc.bzl", "load(\":helper.bzl\", \"h\")\n").unwrap();
    write(root, "rules/helper.bzl", "H = 1\n").unwrap();
    write(root, "BUILD.bazel", "load(\"//rules:plat.bzl\", \"p\")\n").unwrap();
    write(root, "rules/plat.bzl", "P = 1\n").unwrap();
    write(
        root,
        "app/BUILD.bazel",
        "load(\"//rules:app.bzl\", \"a\")\n",
    )
    .unwrap();
    write(root, "rules/app.bzl", "A = 1\n").unwrap();
    assert_eq!(
        impact(
            root,
            &[
                "rules/app.bzl",
                "rules/helper.bzl",
                "rules/plat.bzl",
                "rules/tc.bzl"
            ],
            &[]
        ),
        [
            packages("rules/app.bzl", &["//app:all"]),
            global("rules/helper.bzl", "toolchain input"),
            global("rules/plat.bzl", "toolchain input"),
            global("rules/tc.bzl", "toolchain input"),
        ]
    );
}

#[test]
fn toolchain_patterns_from_includes_and_recursive_patterns() {
    let scratch = dx_test_scratch::tempdir("dx-load-toolchain-include-");
    let root = scratch.path();
    write(
        root,
        "MODULE.bazel",
        "module(name = \"demo\")\ninclude(\"//deps:tc.MODULE.bazel\")\n",
    )
    .unwrap();
    write(
        root,
        "deps/tc.MODULE.bazel",
        "register_toolchains(\"//tcs/...\", \"@other//:all\", \"-//tcs/skip:all\")\n",
    )
    .unwrap();
    write(root, ".bazelignore", "tcs/ignored\n").unwrap();
    write(root, "tcs/a/BUILD.bazel", "load(\"//lib:a.bzl\", \"a\")\n").unwrap();
    write(root, "tcs/a/b/BUILD", "load(\"//lib:b.bzl\", \"b\")\n").unwrap();
    write(
        root,
        "tcs/ignored/BUILD.bazel",
        "load(\"//lib:ignored.bzl\", \"i\")\n",
    )
    .unwrap();
    write(root, "tcsx/BUILD.bazel", "load(\"//lib:x.bzl\", \"x\")\n").unwrap();
    write(root, "lib/a.bzl", "A = 1\n").unwrap();
    write(root, "lib/b.bzl", "B = 1\n").unwrap();
    write(root, "lib/ignored.bzl", "I = 1\n").unwrap();
    write(root, "lib/x.bzl", "X = 1\n").unwrap();
    assert_eq!(
        impact(
            root,
            &["lib/a.bzl", "lib/b.bzl", "lib/ignored.bzl", "lib/x.bzl"],
            &[]
        ),
        [
            global("lib/a.bzl", "toolchain input"),
            global("lib/b.bzl", "toolchain input"),
            packages("lib/ignored.bzl", &[]),
            packages("lib/x.bzl", &["//tcsx:all"]),
        ]
    );
}

#[test]
fn toolchains_from_bazelrc_widen() {
    let scratch = dx_test_scratch::tempdir("dx-load-toolchain-rc-");
    let root = scratch.path();
    write(root, "MODULE.bazel", "module(name = \"demo\")\n").unwrap();
    write(
        root,
        ".bazelrc",
        "import %workspace%/tools/preset.bazelrc\n",
    )
    .unwrap();
    write(
        root,
        "tools/preset.bazelrc",
        "common:windows --extra_execution_platforms=//plat:win,@platforms//host\nbuild --extra_toolchains //tc:x\nbuild --host_platform=//host # host\n",
    ).unwrap();
    write(
        root,
        "plat/BUILD.bazel",
        "load(\"//lib:plat.bzl\", \"p\")\n",
    )
    .unwrap();
    write(root, "tc/BUILD.bazel", "load(\"//lib:tc.bzl\", \"t\")\n").unwrap();
    write(
        root,
        "host/BUILD.bazel",
        "load(\"//lib:host.bzl\", \"h\")\n",
    )
    .unwrap();
    write(root, "app/BUILD.bazel", "load(\"//lib:app.bzl\", \"a\")\n").unwrap();
    write(root, "lib/plat.bzl", "P = 1\n").unwrap();
    write(root, "lib/tc.bzl", "T = 1\n").unwrap();
    write(root, "lib/host.bzl", "H = 1\n").unwrap();
    write(root, "lib/app.bzl", "A = 1\n").unwrap();
    assert_eq!(
        impact(
            root,
            &["lib/app.bzl", "lib/host.bzl", "lib/plat.bzl", "lib/tc.bzl"],
            &[]
        ),
        [
            packages("lib/app.bzl", &["//app:all"]),
            global("lib/host.bzl", "toolchain input"),
            global("lib/plat.bzl", "toolchain input"),
            global("lib/tc.bzl", "toolchain input"),
        ]
    );
}
