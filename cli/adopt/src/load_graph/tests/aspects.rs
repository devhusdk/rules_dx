use super::support::{aspect, extension, global, impact, packages, repo_effects, repo_global};
use crate::load_graph::bazelrc::bazelrc_flag_targets;
use crate::load_graph::impact::BzlImpact;
use crate::load_graph::implicit::{ImplicitDependencies, implicit_dependencies};
use alloc::collections::{BTreeMap, BTreeSet};
use dx_test_scratch::write;

#[test]
fn shared_aspect_core_widens_every_aspect_file_that_loads_it() {
    let scratch = dx_test_scratch::tempdir("dx-load-shared-aspect-core-");
    let root = scratch.path();
    write(root, "MODULE.bazel", "module(name = \"demo\")\n").unwrap();
    write(root, "core/quality/core.bzl", "CORE = 1\n").unwrap();
    write(
        root,
        "core/quality/a.bzl",
        "load(\":core.bzl\", \"CORE\")\nload(\":only_a.bzl\", \"A\")\n",
    )
    .unwrap();
    write(root, "core/quality/only_a.bzl", "A = 1\n").unwrap();
    write(
        root,
        "core/quality/b.bzl",
        "load(\":core.bzl\", \"CORE\")\n",
    )
    .unwrap();
    write(
        root,
        "core/quality/BUILD.bazel",
        "load(\":core.bzl\", \"CORE\")\n",
    )
    .unwrap();
    write(
        root,
        "fixtures/BUILD.bazel",
        "load(\"//core/quality:b.bzl\", \"CORE\")\n",
    )
    .unwrap();
    let aspects = [
        "//core/quality:a.bzl%format",
        "//core/quality:a.bzl%lint",
        "//core/quality:b.bzl%lint",
    ];
    assert_eq!(
        impact(root, &["core/quality/core.bzl"], &aspects),
        [(
            "core/quality/core.bzl".to_owned(),
            aspect(
                "aspect input core/quality/core.bzl",
                &aspects,
                &[],
                &["//core/quality:all", "//fixtures:all"]
            )
        )]
    );
    assert_eq!(
        impact(root, &["core/quality/only_a.bzl"], &aspects),
        [(
            "core/quality/only_a.bzl".to_owned(),
            aspect(
                "aspect input core/quality/only_a.bzl",
                &["//core/quality:a.bzl%format", "//core/quality:a.bzl%lint"],
                &[],
                &[]
            )
        )]
    );
}

#[test]
fn aspect_closure_labels_are_aspect_tools_but_provider_loads_add_none() {
    let scratch = dx_test_scratch::tempdir("dx-load-implicit-aspects-");
    let root = scratch.path();
    write(root, "MODULE.bazel", "module(name = \"demo\")\n").unwrap();
    write(
        root,
        "lint/aspect.bzl",
        "load(\"//lint:runner.bzl\", \"RUNNER\")\nload(\"//testing:providers.bzl\", \"SubjectInfo\")\n",
    )
    .unwrap();
    write(
        root,
        "lint/runner.bzl",
        "RUNNER = {\"_runner\": attr.label(default = \"//tools:runner\")}\n",
    )
    .unwrap();
    write(
        root,
        "testing/providers.bzl",
        "load(\"//core:canonical.bzl\", \"strip\")\nSubjectInfo = provider(fields = [\"fields\"])\n",
    )
    .unwrap();
    write(
        root,
        "testing/defs.bzl",
        "HARNESS = attr.label(default = \"//tools:harness\")\n",
    )
    .unwrap();
    write(
        root,
        "core/canonical.bzl",
        "def strip(text):\n    return text\n",
    )
    .unwrap();
    assert_eq!(
        implicit_dependencies(root, &["//lint:aspect.bzl%lint".to_owned()]).unwrap(),
        ImplicitDependencies {
            configured: BTreeMap::new(),
            global: BTreeSet::new(),
            aspect_tools: BTreeMap::from([(
                "//tools:runner".to_owned(),
                BTreeSet::from(["//lint:aspect.bzl%lint".to_owned()])
            )]),
            settings: BTreeMap::new(),
        }
    );
}

#[test]
fn bazelrc_aspect_closure_labels_are_global() {
    let scratch = dx_test_scratch::tempdir("dx-load-implicit-rc-aspects-");
    let root = scratch.path();
    write(root, "MODULE.bazel", "module(name = \"demo\")\n").unwrap();
    write(
        root,
        ".bazelrc",
        "build --aspects=//rc:aspect.bzl%rc_aspect\n",
    )
    .unwrap();
    write(
        root,
        "rc/aspect.bzl",
        "load(\"//lint:runner.bzl\", \"RUNNER\")\nRC = attr.label(default = \"//tools:rc\")\n",
    )
    .unwrap();
    write(
        root,
        "lint/aspect.bzl",
        "load(\"//lint:runner.bzl\", \"RUNNER\")\nLINT = attr.label(default = \"//tools:lint\")\n",
    )
    .unwrap();
    write(
        root,
        "lint/runner.bzl",
        "RUNNER = attr.label(default = \"//tools:runner\")\n",
    )
    .unwrap();
    assert_eq!(
        implicit_dependencies(root, &["//lint:aspect.bzl%lint".to_owned()]).unwrap(),
        ImplicitDependencies {
            configured: BTreeMap::new(),
            global: BTreeSet::from([
                "//rc:aspect.bzl%rc_aspect".to_owned(),
                "//tools:rc".to_owned(),
                "//tools:runner".to_owned(),
            ]),
            aspect_tools: BTreeMap::from([(
                "//tools:lint".to_owned(),
                BTreeSet::from(["//lint:aspect.bzl%lint".to_owned()])
            )]),
            settings: BTreeMap::new(),
        }
    );
}

#[test]
fn bazelrc_aspects_widen_and_caller_aspects_widen_only_aspects() {
    let scratch = dx_test_scratch::tempdir("dx-load-aspects-");
    let root = scratch.path();
    write(root, "MODULE.bazel", "module(name = \"demo\")\n").unwrap();
    write(
        root,
        ".bazelrc",
        "import %workspace%/tools/preset.bazelrc\ntry-import %workspace%/missing.bazelrc\n",
    )
    .unwrap();
    write(
        root,
        "tools/preset.bazelrc",
        "build --aspects=//rc:aspect.bzl%rc_aspect,@rules_x//:x.bzl%x # lint\n",
    )
    .unwrap();
    write(root, "rc/aspect.bzl", "load(\":rc_helper.bzl\", \"h\")\n").unwrap();
    write(root, "rc/rc_helper.bzl", "H = 1\n").unwrap();
    write(root, "core/quality/aspects.bzl", "A = 1\n").unwrap();
    write(root, "py/aspects.bzl", "B = 1\n").unwrap();
    write(
        root,
        "app/BUILD.bazel",
        "load(\"//core/quality:aspects.bzl\", \"a\")\n",
    )
    .unwrap();
    write(root, "plain.bzl", "P = 1\n").unwrap();
    assert_eq!(
        impact(
            root,
            &["plain.bzl", "core/quality/aspects.bzl", "rc/rc_helper.bzl"],
            &[
                "@demo//core/quality:aspects.bzl%lint_aspect",
                "@demo//py:aspects.bzl%py_lint"
            ]
        ),
        [
            (
                "core/quality/aspects.bzl".to_owned(),
                aspect(
                    "aspect input core/quality/aspects.bzl",
                    &["@demo//core/quality:aspects.bzl%lint_aspect"],
                    &[],
                    &["//app:all"]
                )
            ),
            packages("plain.bzl", &[]),
            global("rc/rc_helper.bzl", "bazelrc aspect input"),
        ]
    );
}

#[test]
fn bazelrc_flag_targets_keep_main_repo_labels() {
    let scratch = dx_test_scratch::tempdir("dx-load-flag-targets-");
    let root = scratch.path();
    write(root, "MODULE.bazel", "module(name = \"demo\")\n").unwrap();
    write(
        root,
        ".bazelrc",
        "try-import %workspace%/tools/preset.bazelrc\nbuild --@other//:p=@other//:v\n",
    )
    .unwrap();
    write(
        root,
        "tools/preset.bazelrc",
        "build --@rules_dx//:policy=//.dx:policy\nbuild --@rules_rust//rust/settings:clippy.toml=@demo//tools/workspace:clippy.toml\nbuild --@rules_rust//rust/settings:clippy_flag=-Dclippy::panic\n",
    )
    .unwrap();
    assert_eq!(
        bazelrc_flag_targets(root).unwrap(),
        BTreeSet::from([
            "//.dx:policy".to_owned(),
            "//tools/workspace:clippy.toml".to_owned(),
        ])
    );
}

#[test]
fn build_setting_values_stay_apart_from_global_flag_values() {
    let scratch = dx_test_scratch::tempdir("dx-load-implicit-settings-");
    let root = scratch.path();
    write(root, "MODULE.bazel", "module(name = \"demo\")\n").unwrap();
    write(
        root,
        ".bazelrc",
        "common --@rules_dx//config:workspace=//.dx:policy\nbuild --@demo//cfg:mode //cfg:fast\nbuild --//cfg:shared=//tc:shared\nbuild --extra_toolchains=//tc:all,//tc:shared\nbuild --platforms=@other//:p\n",
    )
    .unwrap();
    assert_eq!(
        implicit_dependencies(root, &[]).unwrap(),
        ImplicitDependencies {
            configured: BTreeMap::new(),
            global: BTreeSet::from(["//tc:all".to_owned(), "//tc:shared".to_owned()]),
            aspect_tools: BTreeMap::new(),
            settings: BTreeMap::from([
                (
                    "//.dx:policy".to_owned(),
                    BTreeSet::from(["@rules_dx//config:workspace".to_owned()]),
                ),
                (
                    "//cfg:fast".to_owned(),
                    BTreeSet::from(["//cfg:mode".to_owned()]),
                ),
            ]),
        }
    );
}

#[test]
fn propagated_and_aliased_flags_name_build_settings() {
    let scratch = dx_test_scratch::tempdir("dx-load-implicit-propagated-");
    let root = scratch.path();
    write(root, "MODULE.bazel", "module(name = \"demo\")\n").unwrap();
    write(
        root,
        ".bazelrc",
        "common --experimental_propagate_custom_flag=@demo//cfg:toolchains\nbuild --mode=//cfg:fast\nbuild --flag_alias=mode=//cfg:mode\nbuild --host_platform=//cfg:host\n",
    )
    .unwrap();
    assert_eq!(
        implicit_dependencies(root, &[]).unwrap(),
        ImplicitDependencies {
            configured: BTreeMap::new(),
            global: BTreeSet::from(["//cfg:host".to_owned()]),
            aspect_tools: BTreeMap::new(),
            settings: BTreeMap::from([
                (
                    "//cfg:fast".to_owned(),
                    BTreeSet::from(["//cfg:mode".to_owned()]),
                ),
                (
                    "//cfg:toolchains".to_owned(),
                    BTreeSet::from(["//cfg:toolchains".to_owned()]),
                ),
            ]),
        }
    );
}

#[test]
fn aspect_input_match_keeps_the_extension_repo_fallback() {
    let scratch = dx_test_scratch::tempdir("dx-ext-aspect-both-");
    let root = scratch.path();
    write(
        root,
        "MODULE.bazel",
        "module(name = \"demo\")\ntrim = use_extension(\"//e:trim.bzl\", \"trim\")\nuse_repo(trim, \"trim.tool\")\n",
    )
    .unwrap();
    write(
        root,
        "e/trim.bzl",
        "load(\"//e:shared.bzl\", \"S\")\ntrim = module_extension(implementation = S)\n",
    )
    .unwrap();
    write(root, "e/shared.bzl", "S = 1\n").unwrap();
    write(
        root,
        "q/lint.bzl",
        "lint = aspect(attrs = {\"_tool\": attr.label(default = \"@trim.tool//tool:files\")})\n",
    )
    .unwrap();
    write(
        root,
        "q/docs.bzl",
        "load(\"//e:shared.bzl\", \"S\")\ndocs = aspect(attrs = {})\n",
    )
    .unwrap();
    write(root, "q/other.bzl", "other = aspect(attrs = {})\n").unwrap();
    let aspects = ["//q:docs.bzl%docs", "//q:lint.bzl%lint"];
    let every = [
        "//q:docs.bzl%docs",
        "//q:lint.bzl%lint",
        "//q:other.bzl%other",
    ];
    assert_eq!(
        impact(root, &["e/shared.bzl"], &every),
        [(
            "e/shared.bzl".to_owned(),
            aspect(
                "aspect input e/shared.bzl; aspects use repos of module extension trim",
                &aspects,
                &["trim"],
                &[]
            )
        )],
        "the lint aspect must stay widened when a docs-only match also exists"
    );
}

#[test]
fn aspects_without_a_local_closure_follow_every_extension_widening() {
    let scratch = dx_test_scratch::tempdir("dx-ext-aspect-open-");
    let root = scratch.path();
    write(
        root,
        "MODULE.bazel",
        "module(name = \"demo\")\n\
trim = use_extension(\"//e:trim.bzl\", \"trim\")\nuse_repo(trim, \"trim.tool\")\n",
    )
    .unwrap();
    write(root, "e/trim.bzl", "X = 1\n").unwrap();
    write(
        root,
        "q/aspect.bzl",
        "lint = aspect(attrs = {\"_tool\": attr.label(default = \"@trim.tool//tool:files\")})\n",
    )
    .unwrap();
    let aspects = ["@vendor//q:remote.bzl%remote", "//q:aspect.bzl%lint"];
    assert_eq!(
        impact(root, &["e/trim.bzl"], &aspects),
        [(
            "e/trim.bzl".to_owned(),
            aspect(
                "aspects use repos of module extension trim",
                &["//q:aspect.bzl%lint", "@vendor//q:remote.bzl%remote"],
                &["trim"],
                &[]
            )
        )]
    );
}

#[test]
fn repos_named_by_aspect_attributes_widen_only_aspects() {
    let scratch = dx_test_scratch::tempdir("dx-ext-aspect-attr-");
    let root = scratch.path();
    write(
        root,
        "MODULE.bazel",
        "module(name = \"demo\")\n\
trim = use_extension(\"//e:trim.bzl\", \"trim\")\nuse_repo(trim, \"trim.tool\")\n\
plain = use_extension(\"//e:plain.bzl\", \"plain\")\nuse_repo(plain, \"plain_repo\")\n",
    )
    .unwrap();
    write(root, "e/trim.bzl", "X = 1\n").unwrap();
    write(root, "e/plain.bzl", "X = 1\n").unwrap();
    write(
        root,
        "q/aspect.bzl",
        "lint = aspect(attrs = {\"_tool\": attr.label(default = \"@trim.tool//tool:files\"), \"_own\": attr.label(default = \"//q:own\")})\n",
    )
    .unwrap();
    let aspects = ["//q:aspect.bzl%lint"];
    assert_eq!(
        impact(root, &["e/trim.bzl", "e/plain.bzl"], &aspects),
        [
            extension("e/plain.bzl", &["plain"], &[]),
            (
                "e/trim.bzl".to_owned(),
                aspect(
                    "aspects use repos of module extension trim",
                    &["//q:aspect.bzl%lint"],
                    &["trim"],
                    &[]
                )
            ),
        ]
    );
    assert_eq!(
        repo_effects(root, &["trim.tool", "plain_repo"], &aspects),
        [
            (
                "plain_repo".to_owned(),
                BzlImpact::Packages(BTreeSet::new())
            ),
            (
                "trim.tool".to_owned(),
                aspect(
                    "aspect attribute names @trim.tool",
                    &["//q:aspect.bzl%lint"],
                    &[],
                    &[]
                )
            ),
        ]
    );
    write(root, ".bazelrc", "build --aspects=//q:aspect.bzl%lint\n").unwrap();
    assert_eq!(
        impact(root, &["e/trim.bzl"], &[]),
        [global("e/trim.bzl", "module extension input")]
    );
    assert_eq!(
        repo_effects(root, &["trim.tool"], &[]),
        [repo_global("trim.tool", "bazelrc aspect attribute names")]
    );
}
