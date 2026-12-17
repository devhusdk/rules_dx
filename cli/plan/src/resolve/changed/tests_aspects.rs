use super::baseline::Comparison;
use super::tests_bzl::{bzl_resolve, bzl_workspace, widened};
use super::tests_support::{change, graph, graph_with_kinds};
use super::tests_toolchains::toolchain;
use super::types::{AspectWidening, WidenedScope};
use super::workspace_inputs::ModuleInputCache;
use crate::resolve::{FakeQuery, QueryResult};
use alloc::collections::BTreeSet;
use dx_test_scratch::write;
use dx_testing::cli::strings;
use std::fs;
use std::path::Path;

pub(super) fn aspect_widened(reason: &str, aspect: &str) -> Vec<AspectWidening> {
    vec![AspectWidening {
        reason: reason.to_owned(),
        aspects: BTreeSet::from([aspect.to_owned()]),
    }]
}

pub(super) fn implicit_workspace(prefix: &str) -> dx_test_scratch::TempDir {
    let scratch = bzl_workspace(prefix);
    let workspace = scratch.path();
    write(
        workspace,
        "core/quality/aspects.bzl",
        "lint_aspect = aspect(attrs = {\"_runner\": attr.label(default = \"@demo//runner\")})\n",
    )
    .unwrap();
    write(workspace, "runner/BUILD.bazel", "").unwrap();
    write(workspace, "runner/main.rs", "fn main() {}\n").unwrap();
    write(workspace, "cfg/BUILD.bazel", "").unwrap();
    write(workspace, "cfg/typos.toml", "\n").unwrap();
    write(
        workspace,
        ".bazelrc",
        "common --//cfg:workspace=//cfg:policy\n",
    )
    .unwrap();
    scratch
}

pub(super) fn implicit_graph() -> QueryResult {
    graph(&[
        ("//runner:runner", &["//runner:main.rs"]),
        ("//cfg:typos", &["//cfg:typos.toml"]),
        ("//cfg:policy", &["//cfg:typos"]),
        ("//app:lib", &["//app:main.py"]),
    ])
}

#[test]
fn changes_that_reach_an_aspect_tool_widen_lint_but_keep_their_owners() {
    let scratch = implicit_workspace("dx-changed-implicit-aspect-");
    let workspace = scratch.path();
    let query = FakeQuery::new(vec![implicit_graph()]);
    let selection = bzl_resolve(
        workspace,
        &[change("runner/main.rs", dx_adopt::ChangeKind::Modified)],
        &query,
        &["@demo//core/quality:aspects.bzl%lint_aspect"],
    );
    assert_eq!(selection.targets, strings(&["//runner:runner"]));
    assert!(selection.widened.is_empty(), "{:?}", selection.widened);
    assert_eq!(
        selection.aspect_widened,
        aspect_widened(
            "changed files reach //runner:runner, which aspects use",
            "@demo//core/quality:aspects.bzl%lint_aspect"
        )
    );
}

#[test]
fn changes_that_reach_a_bazelrc_aspect_tool_widen_everything() {
    let scratch = implicit_workspace("dx-changed-implicit-rc-aspect-");
    let workspace = scratch.path();
    write(
        workspace,
        ".bazelrc",
        "build --aspects=//core/quality:aspects.bzl%lint_aspect\n",
    )
    .unwrap();
    let query = FakeQuery::new(vec![implicit_graph()]);
    let selection = bzl_resolve(
        workspace,
        &[change("runner/main.rs", dx_adopt::ChangeKind::Modified)],
        &query,
        &["@demo//core/quality:aspects.bzl%lint_aspect"],
    );
    assert!(selection.targets.contains(&"//...".to_owned()));
    assert_eq!(
        selection.widened,
        widened(&[(
            "//...",
            "changed files reach //runner:runner, which bazelrc flags use"
        )])
    );
    assert!(
        selection.aspect_widened.is_empty(),
        "{:?}",
        selection.aspect_widened
    );
}

#[test]
fn changes_that_reach_a_native_flag_value_widen() {
    let scratch = implicit_workspace("dx-changed-implicit-flag-");
    let workspace = scratch.path();
    write(
        workspace,
        ".bazelrc",
        "build --extra_toolchains=//cfg:policy\n",
    )
    .unwrap();
    let query = FakeQuery::new(vec![implicit_graph()]);
    let selection = bzl_resolve(
        workspace,
        &[change("cfg/typos.toml", dx_adopt::ChangeKind::Modified)],
        &query,
        &["@demo//core/quality:aspects.bzl%lint_aspect"],
    );
    assert!(selection.targets.contains(&"//...".to_owned()));
    assert_eq!(
        selection.widened,
        widened(&[(
            "//...",
            "changed files reach //cfg:policy, which bazelrc flags use"
        )])
    );
    assert!(
        selection.aspect_widened.is_empty(),
        "{:?}",
        selection.aspect_widened
    );
}

#[test]
fn a_label_a_config_section_names_widens_only_runs_whose_configs_read_that_section() {
    let windows = "common:windows --host_platform=//cfg:policy\n";
    let through_ci = format!("{windows}build:ci --config=windows\n");
    let through_macos = format!("{windows}build:macos --config=windows\n");
    let ci = strings(&["--config=ci"]);
    for (name, rc, options, host, widens) in [
        (
            "a Windows-only label on Linux",
            windows,
            &[][..],
            "linux",
            false,
        ),
        (
            "a Windows-only label on macOS",
            windows,
            &[],
            "macos",
            false,
        ),
        (
            "a Windows-only label another OS's config names, on Linux",
            through_macos.as_str(),
            &[],
            "linux",
            false,
        ),
        (
            "a Windows-only label on Windows",
            windows,
            &[],
            "windows",
            true,
        ),
        (
            "a Windows-only label reached through build:ci on Windows",
            through_ci.as_str(),
            &ci,
            "windows",
            true,
        ),
        (
            "a Windows-only label reached through build:ci on Linux",
            through_ci.as_str(),
            &ci,
            "linux",
            true,
        ),
        (
            "a Windows-only label reached through this OS's config",
            &format!("{windows}build:linux --config=windows\n"),
            &[],
            "linux",
            true,
        ),
        (
            "a label under common",
            "common --host_platform=//cfg:policy\n",
            &[],
            "linux",
            true,
        ),
        (
            "a label under a config that is not an OS",
            "common:remote_windows --host_platform=//cfg:policy\n",
            &[],
            "linux",
            true,
        ),
        (
            "a label under a Windows config an unresolvable import may name",
            &format!("{windows}try-import /elsewhere/ci.bazelrc\n"),
            &[],
            "linux",
            true,
        ),
    ] {
        let scratch = implicit_workspace("dx-changed-implicit-config-");
        let workspace = scratch.path();
        write(workspace, ".bazelrc", rc).unwrap();
        let read_bytes = |path: &Path| fs::read(path);
        let read_file = |path: &Path| {
            path.starts_with(workspace)
                .then(|| fs::read_to_string(path).ok())
                .flatten()
        };
        let comparison = Comparison {
            active_configs: dx_process::rc::model::active_configs(
                &|_| None,
                workspace,
                &read_bytes,
                &read_file,
                &[],
                options,
                host,
            ),
            changes: vec![change("cfg/typos.toml", dx_adopt::ChangeKind::Modified)],
            ..Comparison::default()
        };
        let query = FakeQuery::new(vec![implicit_graph()]);
        let selection = super::affected::resolve_affected(
            &comparison,
            &query,
            &[],
            &[],
            None,
            &ModuleInputCache::new(workspace),
        )
        .expect("resolves");
        if widens {
            assert_eq!(
                selection.targets,
                strings(&["//...", "//cfg:typos"]),
                "{name}"
            );
            assert_eq!(
                selection.widened,
                widened(&[(
                    "//...",
                    "changed files reach //cfg:policy, which bazelrc flags use"
                )]),
                "{name}"
            );
        } else {
            assert_eq!(selection.targets, strings(&["//cfg:typos"]), "{name}");
            assert!(
                selection.widened.is_empty(),
                "{name}: {:?}",
                selection.widened
            );
        }
    }
}

#[test]
fn a_changed_rule_named_all_reaches_its_users_not_its_package() {
    let scratch = implicit_workspace("dx-changed-implicit-named-all-");
    let workspace = scratch.path();
    write(
        workspace,
        ".bazelrc",
        "build --extra_execution_platforms=//cfg:policy\n",
    )
    .unwrap();
    write(workspace, "cfg/suite.txt", "\n").unwrap();
    let query = FakeQuery::new(vec![graph(&[
        ("//cfg:typos", &["//cfg:typos.toml"]),
        ("//cfg:policy", &["//cfg:typos"]),
        ("//cfg:all", &["//cfg:suite.txt"]),
        ("//app:lib", &["//cfg:all"]),
    ])]);
    let selection = bzl_resolve(
        workspace,
        &[change("cfg/suite.txt", dx_adopt::ChangeKind::Modified)],
        &query,
        &["@demo//core/quality:aspects.bzl%lint_aspect"],
    );
    assert_eq!(selection.targets, strings(&["//cfg:all"]));
    assert!(selection.widened.is_empty(), "{:?}", selection.widened);
    assert_eq!(selection.exact, BTreeSet::from(["//cfg:all".to_owned()]));
    let graph = selection.graph.as_ref().expect("graph");
    assert_eq!(
        graph.affected(selection.scopes()),
        strings(&["//app:lib", "//cfg:all"])
    );
}

#[test]
fn changes_that_reach_a_propagated_setting_select_its_readers() {
    let scratch = implicit_workspace("dx-changed-implicit-propagated-");
    let workspace = scratch.path();
    write(
        workspace,
        ".bazelrc",
        "common --experimental_propagate_custom_flag=//cfg:policy\n",
    )
    .unwrap();
    let query = FakeQuery::new(vec![graph(&[
        ("//cfg:typos", &["//cfg:typos.toml"]),
        ("//cfg:policy", &["//cfg:typos"]),
        ("//cfg:reader", &["//cfg:policy"]),
        ("//app:lib", &["//app:main.py"]),
    ])]);
    let selection = bzl_resolve(
        workspace,
        &[change("cfg/typos.toml", dx_adopt::ChangeKind::Modified)],
        &query,
        &["@demo//core/quality:aspects.bzl%lint_aspect"],
    );
    assert_eq!(
        selection.targets,
        strings(&["//cfg:policy", "//cfg:reader", "//cfg:typos"])
    );
    assert_eq!(
        selection.widened,
        vec![WidenedScope {
            scope: "rdeps(//..., //cfg:policy)".to_owned(),
            reason: "changed files reach //cfg:policy, the value of //cfg:policy".to_owned(),
            repos: strings(&["//cfg:policy"]),
        }]
    );
}

#[test]
fn changes_that_reach_an_extra_toolchain_select_the_users_of_its_type() {
    let scratch = implicit_workspace("dx-changed-implicit-extra-toolchain-");
    let workspace = scratch.path();
    write(
        workspace,
        ".bazelrc",
        "build --extra_toolchains=//cfg:policy\n",
    )
    .unwrap();
    let query = FakeQuery::new(vec![
        graph_with_kinds(&[
            ("//cfg:typos", "filegroup", &["//cfg:typos.toml"]),
            ("//cfg:policy", "toolchain", &["//cfg:typos"]),
            ("//app:lint_test", "sh_test", &[]),
        ]),
        FakeQuery::ok(&toolchain("//cfg:policy", "//cfg:lint_type", "//cfg:typos")),
        FakeQuery::ok("//app:lint_test\n"),
    ]);
    let selection = bzl_resolve(
        workspace,
        &[change("cfg/typos.toml", dx_adopt::ChangeKind::Modified)],
        &query,
        &["@demo//core/quality:aspects.bzl%lint_aspect"],
    );
    assert_eq!(
        selection.targets,
        strings(&["//app:lint_test", "//cfg:typos"])
    );
    assert_eq!(
        selection.widened,
        vec![WidenedScope {
            scope: "rdeps(//..., //cfg:lint_type)".to_owned(),
            reason: "changed files reach toolchain //cfg:policy".to_owned(),
            repos: strings(&["//cfg:lint_type"]),
        }]
    );
}

pub(super) fn policy_workspace(prefix: &str, module: &str) -> dx_test_scratch::TempDir {
    let scratch = dx_test_scratch::tempdir(prefix);
    let workspace = scratch.path();
    write(
        workspace,
        "MODULE.bazel",
        &format!("module(name = \"{module}\")\n"),
    )
    .unwrap();
    write(
        workspace,
        "core/quality/aspects.bzl",
        "lint_aspect = aspect(attrs = {\"_policy\": attr.label(default = \"//config:workspace\")})\n",
    )
    .unwrap();
    write(
        workspace,
        ".bazelrc",
        "common --@rules_dx//config:workspace=//.dx:policy\n",
    )
    .unwrap();
    write(workspace, ".dx/BUILD.bazel", "").unwrap();
    write(workspace, ".dx/config/typos/base.toml", "\n").unwrap();
    write(workspace, "app/BUILD.bazel", "").unwrap();
    write(workspace, "app/main.py", "x = 1\n").unwrap();
    scratch
}

#[test]
fn tool_config_reaching_the_policy_setting_selects_its_readers() {
    let scratch = policy_workspace("dx-changed-policy-root-", "rules_dx");
    let workspace = scratch.path();
    let query = FakeQuery::new(vec![graph(&[
        ("//.dx:typos", &["//.dx:config/typos/base.toml"]),
        ("//.dx:policy", &["//.dx:typos"]),
        ("//.dx:typos_base_test", &["//.dx:config/typos/base.toml"]),
        ("//config:workspace", &["//config:default_workspace_policy"]),
        ("//config:policy_subject", &["//config:workspace"]),
        ("//app:lib", &["//app:main.py"]),
        ("//app:lib_test", &["//app:lib"]),
    ])]);
    let selection = bzl_resolve(
        workspace,
        &[change(
            ".dx/config/typos/base.toml",
            dx_adopt::ChangeKind::Modified,
        )],
        &query,
        &["@rules_dx//core/quality:aspects.bzl%lint_aspect"],
    );
    assert_eq!(
        selection.targets,
        strings(&[
            "//.dx:typos",
            "//.dx:typos_base_test",
            "//config:policy_subject",
            "//config:workspace",
        ])
    );
    assert_eq!(
        selection.widened,
        vec![WidenedScope {
            scope: "rdeps(//..., //config:workspace)".to_owned(),
            reason: "changed files reach //.dx:policy, the value of //config:workspace".to_owned(),
            repos: strings(&["//config:workspace"]),
        }]
    );
    let affected = selection.graph.expect("graph").affected(&selection.targets);
    assert!(
        affected.contains(&"//.dx:policy".to_owned()),
        "{affected:?}"
    );
    assert!(
        !affected.iter().any(|label| label.starts_with("//app:")),
        "{affected:?}"
    );
}

#[test]
fn shipped_tool_config_still_selects_the_setting_readers_and_widens_the_aspect() {
    let scratch = policy_workspace("dx-changed-policy-shipped-", "rules_dx");
    let workspace = scratch.path();
    write(workspace, "core/quality/configs/typos/BUILD.bazel", "").unwrap();
    write(workspace, "core/quality/configs/typos/config.toml", "\n").unwrap();
    let query = FakeQuery::new(vec![graph(&[
        (
            "//core/quality/configs/typos:typos",
            &["//core/quality/configs/typos:config.toml"],
        ),
        (
            "//config:default_workspace_policy",
            &["//core/quality/configs/typos:typos"],
        ),
        ("//.dx:policy", &["//config:default_workspace_policy"]),
        ("//config:workspace", &["//config:default_workspace_policy"]),
        ("//config:policy_subject", &["//config:workspace"]),
        ("//app:lib", &["//app:main.py"]),
    ])]);
    let selection = bzl_resolve(
        workspace,
        &[change(
            "core/quality/configs/typos/config.toml",
            dx_adopt::ChangeKind::Modified,
        )],
        &query,
        &["@rules_dx//core/quality:aspects.bzl%lint_aspect"],
    );
    assert!(
        selection
            .targets
            .contains(&"//config:policy_subject".to_owned()),
        "{:?}",
        selection.targets
    );
    assert!(
        !selection
            .targets
            .iter()
            .any(|label| label.starts_with("//app:")),
        "{:?}",
        selection.targets
    );
    assert_eq!(
        selection.widened,
        vec![WidenedScope {
            scope: "rdeps(//..., //config:workspace)".to_owned(),
            reason: "changed files reach //.dx:policy, the value of //config:workspace".to_owned(),
            repos: strings(&["//config:workspace"]),
        }]
    );
    assert!(
        selection.aspect_widened.iter().any(|widening| widening
            .aspects
            .contains("@rules_dx//core/quality:aspects.bzl%lint_aspect")),
        "{:?}",
        selection.aspect_widened
    );
}

#[test]
fn tool_config_in_a_consumer_selects_the_readers_of_the_external_setting() {
    let scratch = policy_workspace("dx-changed-policy-consumer-", "demo");
    let workspace = scratch.path();
    let query = FakeQuery::new(vec![graph(&[
        ("//.dx:typos", &["//.dx:config/typos/base.toml"]),
        ("//.dx:policy", &["//.dx:typos"]),
        ("//.dx:typos_base_test", &["//.dx:config/typos/base.toml"]),
        ("//lint:policy_subject", &["@@rules_dx+//config:workspace"]),
        ("//lint:policy_test", &["//lint:policy_subject"]),
        ("//app:lib", &["//app:main.py"]),
        ("//app:lib_test", &["//app:lib"]),
    ])]);
    let selection = bzl_resolve(
        workspace,
        &[change(
            ".dx/config/typos/base.toml",
            dx_adopt::ChangeKind::Modified,
        )],
        &query,
        &["@rules_dx//core/quality:aspects.bzl%lint_aspect"],
    );
    assert_eq!(
        selection.targets,
        strings(&[
            "//.dx:typos",
            "//.dx:typos_base_test",
            "//lint:policy_subject",
            "//lint:policy_test",
        ])
    );
    assert_eq!(
        selection.widened,
        vec![WidenedScope {
            scope: "rdeps(//..., @rules_dx//config:workspace)".to_owned(),
            reason: "changed files reach //.dx:policy, the value of @rules_dx//config:workspace"
                .to_owned(),
            repos: strings(&["@rules_dx//config:workspace"]),
        }]
    );
}

#[test]
fn a_toolchain_reading_the_setting_selects_the_users_of_its_type() {
    let scratch = policy_workspace("dx-changed-policy-toolchain-", "demo");
    let workspace = scratch.path();
    let query = FakeQuery::new(vec![
        graph_with_kinds(&[
            (
                "//.dx:typos",
                "typos_config",
                &["//.dx:config/typos/base.toml"],
            ),
            ("//.dx:policy", "dx_generated_policy", &["//.dx:typos"]),
            (
                "//tc:linter",
                "toolchain",
                &["@@rules_dx+//config:workspace"],
            ),
            ("//tc:wrapper", "lint_wrapper", &[]),
            ("//tc:outer", "toolchain", &["//tc:wrapper"]),
            ("//app:lint_test", "sh_test", &[]),
            ("//app:outer_test", "sh_test", &[]),
        ]),
        FakeQuery::ok(&toolchain("//tc:linter", "//tc:linter_type", "//tc:impl")),
        FakeQuery::ok("//app:lint_test\n//tc:wrapper\n"),
        FakeQuery::ok(&toolchain("//tc:outer", "//tc:outer_type", "//tc:wrapper")),
        FakeQuery::ok("//app:outer_test\n"),
    ]);
    let selection = bzl_resolve(
        workspace,
        &[change(
            ".dx/config/typos/base.toml",
            dx_adopt::ChangeKind::Modified,
        )],
        &query,
        &["@rules_dx//core/quality:aspects.bzl%lint_aspect"],
    );
    assert!(!selection.targets.contains(&"//...".to_owned()));
    for user in ["//app:lint_test", "//tc:wrapper", "//app:outer_test"] {
        assert!(selection.targets.contains(&user.to_owned()), "{user}");
    }
    let toolchain_scopes: Vec<&WidenedScope> = selection
        .widened
        .iter()
        .filter(|entry| entry.reason.contains("reach toolchain"))
        .collect();
    assert_eq!(
        toolchain_scopes,
        [
            &WidenedScope {
                scope: "rdeps(//..., //tc:linter_type)".to_owned(),
                reason: "readers of //.dx:policy reach toolchain //tc:linter".to_owned(),
                repos: strings(&["//tc:linter_type"]),
            },
            &WidenedScope {
                scope: "rdeps(//..., //tc:outer_type)".to_owned(),
                reason: "users of //tc:linter_type reach toolchain //tc:outer".to_owned(),
                repos: strings(&["//tc:outer_type"]),
            },
        ]
    );
}

#[test]
fn changes_no_aspect_or_flag_uses_keep_their_owners() {
    let scratch = implicit_workspace("dx-changed-implicit-none-");
    let workspace = scratch.path();
    let query = FakeQuery::new(vec![implicit_graph()]);
    let selection = bzl_resolve(
        workspace,
        &[change("app/main.py", dx_adopt::ChangeKind::Modified)],
        &query,
        &["@demo//core/quality:aspects.bzl%lint_aspect"],
    );
    assert_eq!(selection.targets, strings(&["//app:lib"]));
    assert!(selection.widened.is_empty(), "{:?}", selection.widened);
}
