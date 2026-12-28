use super::{MODULE, expand, hub_block, planned, pnpm_settings};
use crate::lock_hubs::{LockHubs, plan_pnpm_tool};
use dx_test_scratch::{tempdir, write};

fn paths(files: &[(&str, &str)]) -> Vec<String> {
    pnpm_settings(files)
        .into_iter()
        .map(|settings| settings.path)
        .collect()
}

#[test]
fn a_wired_pnpm_lock_without_allow_builds_gets_pnpm_settings() {
    assert_eq!(
        paths(&[
            (expand("<npm:lock>"), ""),
            (expand("apps/web/<npm:lock>"), "")
        ]),
        ["pnpm-workspace.yaml", "apps/web/pnpm-workspace.yaml"]
    );
    assert_eq!(paths(&[]), Vec::<String>::new());
    assert_eq!(
        paths(&[
            (expand("<npm:lock>"), ""),
            ("pnpm-workspace.yaml", "allowBuilds: {}\n"),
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
fn an_existing_pnpm_workspace_keeps_its_text_and_gains_allow_builds() {
    for existing in ["packages:\n  - apps/*\n", "packages: []"] {
        let settings = pnpm_settings(&[
            (expand("<npm:lock>"), ""),
            ("pnpm-workspace.yaml", existing),
        ]);
        let [only] = settings.as_slice() else {
            panic!("{settings:?}")
        };
        assert_eq!(
            only.text,
            format!("{}\nallowBuilds: {{}}\n", existing.trim_end_matches('\n'))
        );
    }
}

#[test]
fn the_pnpm_tool_gets_an_extension_once() {
    let dir = tempdir("pnpm_tool");
    write(dir.path(), "MODULE.bazel", MODULE).unwrap();
    let plan = plan_pnpm_tool(&crate::SourceTree::changing(dir.path())).expect("plan");
    assert_eq!(planned(&plan), [hub_block("pnpm", vec![], &["pnpm"])]);
    let edit = plan.edit.expect("edit");
    write(dir.path(), "MODULE.bazel", &edit.new).unwrap();
    assert_eq!(
        plan_pnpm_tool(&crate::SourceTree::changing(dir.path())).expect("again"),
        LockHubs::default()
    );
}
