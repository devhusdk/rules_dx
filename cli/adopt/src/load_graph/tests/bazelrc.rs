use crate::load_graph::bazelrc::{bazelrc_flag_names, bazelrc_flag_targets};
use alloc::collections::BTreeSet;
use dx_test_scratch::write;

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
        "build --@rules_dx//:policy=//tools:policy\nbuild --@rules_rust//rust/settings:clippy.toml=@demo//tools/workspace:clippy.toml\nbuild --@rules_rust//rust/settings:clippy_flag=-Dclippy::panic\n",
    )
    .unwrap();
    assert_eq!(
        bazelrc_flag_targets(root).unwrap(),
        BTreeSet::from([
            "//tools:policy".to_owned(),
            "//tools/workspace:clippy.toml".to_owned(),
        ])
    );
}

#[test]
fn bazelrc_flag_targets_read_every_flag_form_and_module_name() {
    let scratch = dx_test_scratch::tempdir("dx-load-flag-forms-");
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
        "build --@other//:flag=@alias//tools:value\nbuild --platforms //p:spaced # //p:comment\nbuild --aspects=\"//a:one\",@demo//a:two\nbuild --keep_going\n",
    )
    .unwrap();
    assert_eq!(
        bazelrc_flag_targets(root).unwrap(),
        BTreeSet::from([
            "//a:one".to_owned(),
            "//a:two".to_owned(),
            "//p:spaced".to_owned(),
            "//tools:value".to_owned(),
        ])
    );
}

#[test]
fn bazelrc_flag_names_read_every_flag_form_and_fail_on_a_file_they_cannot_read() {
    let scratch = dx_test_scratch::tempdir("dx-load-flag-names-");
    let root = scratch.path();
    assert_eq!(bazelrc_flag_names(root).unwrap(), BTreeSet::new());
    write(
        root,
        ".bazelrc",
        "build --@a//:one=//x --@a//:two //y # --@a//:comment\n# build --@a//:off=//x\nbuild --@a//:last\n",
    )
    .unwrap();
    assert_eq!(
        bazelrc_flag_names(root).unwrap(),
        BTreeSet::from(["@a//:last", "@a//:one", "@a//:two"].map(str::to_owned))
    );
    std::fs::write(root.join(".bazelrc"), b"build --@a//:one=\xff\n").unwrap();
    let error = bazelrc_flag_names(root).unwrap_err();
    assert!(error.to_string().contains(".bazelrc"), "{error}");
}
