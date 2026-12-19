use super::{MODULE, expand, pnpm_settings};
use crate::lock_hubs::{LockHubs, plan_pnpm_tool};
use dx_test_scratch::{tempdir, write};

#[test]
fn a_wired_pnpm_lock_without_allow_builds_gets_pnpm_settings() {
    assert_eq!(
        pnpm_settings(&[
            (expand("<npm:lock>"), ""),
            (expand("apps/web/<npm:lock>"), "")
        ]),
        ["pnpm-workspace.yaml", "apps/web/pnpm-workspace.yaml"]
    );
    assert_eq!(pnpm_settings(&[]), Vec::<String>::new());
    assert_eq!(
        pnpm_settings(&[
            (expand("<npm:lock>"), ""),
            ("pnpm-workspace.yaml", "packages: []\n"),
            (expand("apps/web/<npm:lock>"), ""),
        ]),
        ["apps/web/pnpm-workspace.yaml"]
    );
    for pnpm in ["allowBuilds\": {}", "onlyBuiltDependencies\": []"] {
        let manifest = format!("{{\"pnpm\": {{\"{pnpm}}}}}");
        assert!(
            pnpm_settings(&[
                (expand("<npm:lock>"), ""),
                (expand("<npm:manifest>"), &manifest)
            ])
            .is_empty(),
            "{manifest}"
        );
    }
}

#[test]
fn the_pnpm_tool_gets_an_extension_once() {
    let dir = tempdir("pnpm_tool");
    write(dir.path(), "MODULE.bazel", MODULE).unwrap();
    let plan = plan_pnpm_tool(&crate::SourceTree::changing(dir.path())).expect("plan");
    let edit = plan.edit.expect("edit");
    assert!(
        !edit.new.contains("bazel_dep(name = \"aspect_rules_js\""),
        "{}",
        edit.new
    );
    assert!(
        edit.new.contains("pnpm = use_extension(\"@rules_dx//javascript:extensions.bzl\", \"pnpm\")\nuse_repo(pnpm, \"pnpm\")\n"),
        "{}",
        edit.new
    );
    write(dir.path(), "MODULE.bazel", &edit.new).unwrap();
    assert_eq!(
        plan_pnpm_tool(&crate::SourceTree::changing(dir.path())).expect("again"),
        LockHubs::default()
    );
}
