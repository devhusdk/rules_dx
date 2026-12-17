use super::baseline::Baseline;
use super::tests_support::{change, graph, resolve_affected};
use super::types::WidenedScope;
use crate::resolve::ResolveError;
use crate::resolve::WatchTable;
use crate::resolve::{FakeQuery, NeverQuery, QueryResult, QueryRunner, resolve};
use alloc::collections::BTreeSet;
use dx_test_scratch::write;
use dx_testing::cli::strings;
use std::path::Path;
use std::{fs, io};

struct Fetching<'fake> {
    fake: &'fake FakeQuery,
    fetch: &'fake dyn Fn(),
}

impl QueryRunner for Fetching<'_> {
    fn run_info(&self, argv: &[String], cwd: &Path) -> io::Result<QueryResult> {
        self.fake.run_info(argv, cwd)
    }

    fn run_query(&self, argv: &[String], cwd: &Path) -> io::Result<QueryResult> {
        (self.fetch)();
        self.fake.run_query(argv, cwd)
    }

    fn kept_graph_repos(&self, argv: &[String], cwd: &Path) -> Option<BTreeSet<String>> {
        self.fake.kept_graph_repos(argv, cwd)
    }
}

fn affected_by(path: &str, workspace: &Path, runner: &dyn QueryRunner) -> Vec<String> {
    let selection = resolve_affected(
        &[change(path, dx_adopt::ChangeKind::Modified)],
        &BTreeSet::new(),
        workspace,
        runner,
        &[],
        &[],
        None,
    )
    .expect("watched change resolves");
    selection
        .graph
        .as_ref()
        .map(|graph| graph.affected(&selection.targets))
        .unwrap_or_default()
}

#[test]
fn affected_matches_plain_resolve_for_attributed_files() {
    let workspace_files = ["pkg/a.py", "pkg/b.py"];
    let rules: [(&str, &[&str]); 2] = [
        ("//pkg:lib", &["//pkg:a.py", "//pkg:b.py"]),
        ("//pkg:extra", &["//pkg:a.py", "//pkg:b.py"]),
    ];
    let mut affected_targets = Vec::new();
    let mut resolved_targets = Vec::new();
    for _ in 0i32..2i32 {
        let scratch = dx_test_scratch::tempdir("dx-changed-parity-");
        let workspace = scratch.path().to_path_buf();
        write(&workspace, "pkg/BUILD.bazel", "").unwrap();
        write(&workspace, "pkg/a.py", "x = 1\n").unwrap();
        write(&workspace, "pkg/b.py", "x = 1\n").unwrap();
        let affected_query = FakeQuery::new(vec![graph(&rules)]);
        let affected = resolve_affected(
            &workspace_files
                .iter()
                .map(|path| change(path, dx_adopt::ChangeKind::Modified))
                .collect::<Vec<_>>(),
            &BTreeSet::new(),
            &workspace,
            &affected_query,
            &[],
            &[],
            None,
        )
        .expect("affected");
        assert_eq!(affected.widened, Vec::<WidenedScope>::new());
        assert_eq!(affected_query.calls().len(), 1);
        assert!(affected.graph.is_some());
        affected_targets.push(affected.targets);
        let resolved_query = FakeQuery::new(vec![graph(&rules)]);
        let resolved = resolve(
            &workspace_files
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>(),
            &workspace,
            &resolved_query,
            &[],
        )
        .expect("resolve");
        resolved_targets.push(resolved.targets);
    }
    assert_eq!(affected_targets[0], affected_targets[1]);
    assert_eq!(affected_targets, resolved_targets);
}

#[test]
fn resolve_rejects_deleted_paths_that_affected_widens() {
    let scratch = dx_test_scratch::tempdir("dx-changed-deleted-parity-");
    let workspace = scratch.path().to_path_buf();
    write(&workspace, "pkg/BUILD.bazel", "").unwrap();
    let err = resolve(&strings(&["pkg/gone.py"]), &workspace, &NeverQuery, &[])
        .expect_err("deleted path has no worktree file");
    assert_eq!(
        err,
        ResolveError::PathNotFound {
            scope: "pkg/gone.py".to_owned(),
        }
    );
    let query = FakeQuery::new(vec![graph(&[("//pkg:lib", &[])])]);
    let selection = resolve_affected(
        &[change("pkg/gone.py", dx_adopt::ChangeKind::Deleted)],
        &BTreeSet::new(),
        &workspace,
        &query,
        &[],
        &[],
        None,
    )
    .expect("affected widens instead of failing");
    assert_eq!(selection.targets, strings(&["//pkg:all"]));
}

#[test]
fn control_names_fail_before_any_query() {
    let scratch = dx_test_scratch::tempdir("dx-changed-control-");
    let workspace = scratch.path().to_path_buf();
    write(&workspace, "pkg/BUILD.bazel", "").unwrap();
    write(&workspace, "pkg/ok.py", "x = 1\n").unwrap();
    let err = resolve_affected(
        &[change("pkg/we\nird.py", dx_adopt::ChangeKind::Added)],
        &BTreeSet::new(),
        &workspace,
        &NeverQuery,
        &[],
        &[],
        None,
    )
    .expect_err("control characters fail");
    assert_eq!(
        err,
        ResolveError::UnsupportedName {
            scope: "pkg/we\nird.py".to_owned(),
        }
    );
}

#[test]
fn escaping_paths_fail_before_any_query() {
    let scratch = dx_test_scratch::tempdir("dx-changed-escape-");
    let workspace = scratch.path().to_path_buf();
    for scope in ["../escape.py", "pkg/../../escape.py", "/abs/path.py"] {
        let err = resolve_affected(
            &[change(scope, dx_adopt::ChangeKind::Modified)],
            &BTreeSet::new(),
            &workspace,
            &NeverQuery,
            &[],
            &[],
            None,
        )
        .expect_err("escape fails");
        assert_eq!(
            err,
            ResolveError::OutsideWorkspace {
                scope: scope.to_owned(),
            },
            "{scope}"
        );
    }
}

#[test]
fn files_without_enclosing_package_select_nothing() {
    let scratch = dx_test_scratch::tempdir("dx-changed-no-package-");
    let workspace = scratch.path().to_path_buf();
    write(&workspace, "docs/guide.md", "# guide\n").unwrap();
    let selection = resolve_affected(
        &[change("docs/guide.md", dx_adopt::ChangeKind::Added)],
        &BTreeSet::new(),
        &workspace,
        &FakeQuery::new(Vec::new()).holding(&["bazel_tools"]),
        &[],
        &[],
        None,
    )
    .expect("no package resolves");
    assert_eq!(selection.targets, Vec::<String>::new());
    assert_eq!(selection.widened, Vec::<WidenedScope>::new());
}

#[test]
fn nested_packages_widen_to_the_nearest_pattern() {
    let scratch = dx_test_scratch::tempdir("dx-changed-nested-");
    let workspace = scratch.path().to_path_buf();
    write(&workspace, "outer/BUILD.bazel", "").unwrap();
    write(&workspace, "outer/inner/BUILD.bazel", "").unwrap();
    let query = FakeQuery::new(vec![graph(&[("//outer/inner:lib", &[])])]);
    let selection = resolve_affected(
        &[change("outer/inner/gone.py", dx_adopt::ChangeKind::Deleted)],
        &BTreeSet::new(),
        &workspace,
        &query,
        &[],
        &[],
        None,
    )
    .expect("nested widens");
    assert_eq!(selection.targets, strings(&["//outer/inner:all"]));
}

#[test]
fn a_change_an_external_repo_reads_selects_the_users_of_that_repo() {
    let scratch = dx_test_scratch::tempdir("dx-changed-watched-");
    let workspace = scratch.path();
    write(workspace, "MODULE.bazel", "module(name = \"w\")\n").unwrap();
    for package in ["app", "other", "gen", "hub"] {
        write(workspace, &format!("{package}/BUILD.bazel"), "").unwrap();
    }
    write(workspace, "vendored/lib.cc", "int x;\n").unwrap();
    write(workspace, "docs/guide.md", "# guide\n").unwrap();
    write(workspace, "VERSION", "1.0\n").unwrap();
    let output_base = dx_test_scratch::tempdir("dx-changed-watched-base-");
    let external = output_base.path().join("external");
    let contents = output_base.path().join("cache/repos/v1/contents/ab");
    write(&contents, "1234/BUILD.bazel", "").unwrap();
    write(
        &contents,
        "1234.recorded_inputs",
        "abc\nFILE:@@//VERSION 0123\n",
    )
    .unwrap();
    write(
        &external,
        "@+sources+snapshot.marker",
        "abc\nFILE:@@//docs DIR\nDIRENTS:@@//docs 0123\n",
    )
    .unwrap();
    write(&external, "@+hub+hub.marker", "abc\nREPO:+gen+stamp \n").unwrap();
    dx_os_sys_core::fs::link_dir(&contents.join("1234"), &external.join("+gen+stamp")).unwrap();
    dx_os_sys_core::fs::link_dir(
        &workspace.join("vendored"),
        &external.join("+local_repository+vendored"),
    )
    .unwrap();
    let rules: [(&str, &[&str]); 8] = [
        ("//app:test", &["@@+local_repository+vendored//:lib"]),
        ("@@+local_repository+vendored//:lib", &[]),
        ("//other:z_test", &["@snapshot//:paths"]),
        ("@snapshot//:paths", &[]),
        ("//gen:test", &["@@+gen+stamp//:out"]),
        ("@@+gen+stamp//:out", &[]),
        ("//hub:test", &["@hub//:all_tools"]),
        ("@hub//:all_tools", &[]),
    ];
    let mapping = FakeQuery::ok(r#"{"snapshot":"+sources+snapshot","hub":"+hub+hub"}"#);
    for (path, kind, expected) in [
        (
            "vendored/lib.cc",
            dx_adopt::ChangeKind::Modified,
            &["//app:test"][..],
        ),
        ("docs/guide.md", dx_adopt::ChangeKind::Modified, &[]),
        (
            "docs/new.md",
            dx_adopt::ChangeKind::Added,
            &["//other:z_test"],
        ),
        (
            "VERSION",
            dx_adopt::ChangeKind::Modified,
            &["//gen:test", "//hub:test"],
        ),
    ] {
        let fake = FakeQuery::new(vec![graph(&rules), mapping.clone()])
            .with_info(FakeQuery::ok(&format!(
                "{}\n",
                output_base.path().display()
            )))
            .keeping(&[
                "@@+local_repository+vendored",
                "@@+sources+snapshot",
                "@@+gen+stamp",
                "@@+hub+hub",
            ]);
        let selection = resolve_affected(
            &[change(path, kind)],
            &BTreeSet::new(),
            workspace,
            &fake,
            &[],
            &[],
            None,
        )
        .expect("watched change resolves");
        let affected = selection
            .graph
            .as_ref()
            .map(|graph| graph.affected(&selection.targets))
            .unwrap_or_default();
        assert_eq!(affected, strings(expected), "{path}");
        assert_eq!(fake.calls().is_empty(), expected.is_empty(), "{path}");
    }
}

#[test]
fn an_output_base_that_cannot_say_what_its_repos_read_selects_their_users() {
    let scratch = dx_test_scratch::tempdir("dx-changed-cold-");
    let workspace = scratch.path();
    write(workspace, "MODULE.bazel", "module(name = \"w\")\n").unwrap();
    for package in ["gen", "other"] {
        write(workspace, &format!("{package}/BUILD.bazel"), "").unwrap();
    }
    write(workspace, "VERSION", "1.0\n").unwrap();
    let rules: [(&str, &[&str]); 4] = [
        ("//gen:test", &["@@+gen+stamp//:out"]),
        ("@@+gen+stamp//:out", &[]),
        ("//other:z_test", &["@@+other+repo//:x"]),
        ("@@+other+repo//:x", &[]),
    ];
    let output_base = dx_test_scratch::tempdir("dx-changed-cold-base-");
    let external = output_base.path().join("external");
    let contents = output_base.path().join("cache/repos/v1/contents/ab");
    let fetch = || {
        write(&contents, "1234/BUILD.bazel", "").unwrap();
        write(
            &contents,
            "1234.recorded_inputs",
            "abc\nFILE:@@//VERSION 0123\n",
        )
        .unwrap();
        write(&external, "@+other+repo.marker", "abc\n").unwrap();
        if fs::symlink_metadata(external.join("+gen+stamp")).is_err() {
            dx_os_sys_core::fs::link_dir(&contents.join("1234"), &external.join("+gen+stamp"))
                .unwrap();
        }
    };
    let info = FakeQuery::ok(&format!("{}\n", output_base.path().display()));
    let cold = FakeQuery::new(vec![graph(&rules)]).with_info(info.clone());
    let runner = Fetching {
        fake: &cold,
        fetch: &fetch,
    };
    assert_eq!(
        affected_by("VERSION", workspace, &runner),
        strings(&["//gen:test"])
    );
    let fetched = FakeQuery::new(vec![graph(&rules)]).with_info(info.clone());
    fs::remove_dir_all(&contents).unwrap();
    assert_eq!(
        affected_by("VERSION", workspace, &fetched),
        strings(&["//gen:test"]),
        "a repo whose cache entry is gone"
    );
    let silent = FakeQuery::new(vec![graph(&rules)]);
    assert_eq!(
        affected_by("VERSION", workspace, &silent),
        strings(&["//gen:test", "//other:z_test"]),
        "bazel info fails"
    );
    fetch();
    let warm = FakeQuery::new(vec![graph(&rules)])
        .with_info(info)
        .keeping(&["@@+gen+stamp", "@@+other+repo"]);
    assert_eq!(
        affected_by("docs/notes.md", workspace, &warm),
        Vec::<String>::new()
    );
    assert!(warm.calls().is_empty(), "a held output base needs no graph");
}

#[test]
fn a_kept_graph_repo_the_output_base_never_fetched_selects_its_users() {
    let scratch = dx_test_scratch::tempdir("dx-changed-unfetched-");
    let workspace = scratch.path();
    write(workspace, "MODULE.bazel", "module(name = \"w\")\n").unwrap();
    for package in ["gen", "other"] {
        write(workspace, &format!("{package}/BUILD.bazel"), "").unwrap();
    }
    write(workspace, "config/version.txt", "1.0\n").unwrap();
    let rules: [(&str, &[&str]); 4] = [
        ("//gen:test", &["@@+gen+stamp//:out"]),
        ("@@+gen+stamp//:out", &[]),
        ("//other:z_test", &["@@+other+repo//:x"]),
        ("@@+other+repo//:x", &[]),
    ];
    let kept = ["@@+gen+stamp", "@@+other+repo"];
    let output_base = dx_test_scratch::tempdir("dx-changed-unfetched-base-");
    let external = output_base.path().join("external");
    write(&external, "@+other+repo.marker", "abc\n").unwrap();
    let info = FakeQuery::ok(&format!("{}\n", output_base.path().display()));
    let unfetched = FakeQuery::new(vec![graph(&rules)])
        .with_info(info.clone())
        .keeping(&kept);
    assert_eq!(
        affected_by("config/version.txt", workspace, &unfetched),
        strings(&["//gen:test"])
    );
    let contents = output_base.path().join("cache/repos/v1/contents/ab");
    write(
        &contents,
        "1234.recorded_inputs",
        "abc\nFILE:@@//config/version.txt 0123\n",
    )
    .unwrap();
    dx_os_sys_core::fs::link_dir(&contents.join("gone"), &external.join("+gen+stamp")).unwrap();
    let collected = FakeQuery::new(vec![graph(&rules)])
        .with_info(info.clone())
        .keeping(&kept);
    assert_eq!(
        affected_by("config/version.txt", workspace, &collected),
        strings(&["//gen:test"]),
        "a collected cache entry reads what its siblings read"
    );
    let unrelated = FakeQuery::new(Vec::new()).with_info(info).keeping(&kept);
    assert_eq!(
        affected_by("docs/notes.md", workspace, &unrelated),
        Vec::<String>::new()
    );
    assert!(
        unrelated.calls().is_empty(),
        "a held kept graph needs no load"
    );
}

fn watch_table(json: &serde_json::Value) -> Option<WatchTable> {
    Some(serde_json::from_value(json.clone()).expect("watch table"))
}

#[test]
fn a_baseline_watch_table_answers_for_repos_the_output_base_does_not_hold() {
    let scratch = dx_test_scratch::tempdir("dx-changed-table-");
    let workspace = scratch.path();
    write(workspace, "MODULE.bazel", "module(name = \"w\")\n").unwrap();
    for package in ["gen", "mac", "fix", "use"] {
        write(workspace, &format!("{package}/BUILD.bazel"), "").unwrap();
    }
    write(workspace, "config/version.txt", "1.0\n").unwrap();
    let rules: [(&str, &[&str]); 8] = [
        ("//gen:test", &["@@+gen+stamp//:out"]),
        ("@@+gen+stamp//:out", &[]),
        ("//mac:test", &["@@+mac+sdk//:x"]),
        ("@@+mac+sdk//:x", &[]),
        ("//fix:test", &["@fixtures//:x"]),
        ("@fixtures//:x", &[]),
        ("//use:test", &["@@+use+stamp//:x"]),
        ("@@+use+stamp//:x", &[]),
    ];
    let base = |table: serde_json::Value| Baseline {
        fetched: watch_table(&table),
        ..Baseline::default()
    };
    let known = base(serde_json::json!({
        "live": ["+gen+stamp", "+mac+sdk", "+use+stamp"],
        "recorded": {"+gen+stamp": [["config/version.txt", "File"]]},
        "deps": {"+use+stamp": ["+gen+stamp"]},
    }));
    let affected = |path: &str, fake: &FakeQuery, baseline: &Baseline| {
        let selection = resolve_affected(
            &[change(path, dx_adopt::ChangeKind::Modified)],
            &BTreeSet::new(),
            workspace,
            fake,
            &[],
            &[],
            Some(baseline),
        )
        .expect("watched change resolves");
        selection
            .graph
            .as_ref()
            .map(|graph| graph.affected(&selection.targets))
            .unwrap_or_default()
    };
    let fresh = FakeQuery::new(vec![graph(&rules)]);
    assert_eq!(
        affected("config/version.txt", &fresh, &known),
        strings(&["//gen:test", "//use:test"]),
        "a watched path selects its repo and the repos that read it"
    );
    assert!(
        !fresh
            .calls()
            .iter()
            .any(|(argv, _)| argv.iter().any(|arg| arg == "info")),
        "the table needs no output base"
    );
    let docs = FakeQuery::new(Vec::new());
    assert_eq!(
        affected("docs/notes.md", &docs, &known),
        Vec::<String>::new()
    );
    assert!(
        docs.calls().is_empty(),
        "an edit no table row reads needs no graph and no output base"
    );
    let opaque = base(serde_json::json!({
        "live": ["+gen+stamp"],
        "opaque": ["+mac+sdk"],
        "deps": {"+use+stamp": ["+mac+sdk"]},
    }));
    let unknown = FakeQuery::new(vec![graph(&rules)]);
    assert_eq!(
        affected("docs/notes.md", &unknown, &opaque),
        strings(&["//mac:test", "//use:test"]),
        "a repo whose reads are unknown counts as changed by any edit"
    );
}

#[test]
fn a_repo_whose_refetch_was_interrupted_selects_its_users() {
    let scratch = dx_test_scratch::tempdir("dx-changed-partial-");
    let workspace = scratch.path();
    write(workspace, "MODULE.bazel", "module(name = \"w\")\n").unwrap();
    for package in ["gen", "other"] {
        write(workspace, &format!("{package}/BUILD.bazel"), "").unwrap();
    }
    write(workspace, "config/version.txt", "1.0\n").unwrap();
    let rules: [(&str, &[&str]); 4] = [
        ("//gen:test", &["@@+gen+stamp//:out"]),
        ("@@+gen+stamp//:out", &[]),
        ("//other:z_test", &["@@+other+repo//:x"]),
        ("@@+other+repo//:x", &[]),
    ];
    let output_base = dx_test_scratch::tempdir("dx-changed-partial-base-");
    let external = output_base.path().join("external");
    write(&external, "@+other+repo.marker", "abc\n").unwrap();
    write(&external, "+gen+stamp/BUILD.bazel", "").unwrap();
    let partial = FakeQuery::new(vec![graph(&rules)])
        .with_info(FakeQuery::ok(&format!(
            "{}\n",
            output_base.path().display()
        )))
        .keeping(&["@@+gen+stamp", "@@+other+repo"]);
    assert_eq!(
        affected_by("config/version.txt", workspace, &partial),
        strings(&["//gen:test"])
    );
}

#[test]
fn a_local_repository_at_the_workspace_root_selects_the_users_of_every_path() {
    let scratch = dx_test_scratch::tempdir("dx-changed-self-");
    let workspace = scratch.path();
    write(workspace, "MODULE.bazel", "module(name = \"w\")\n").unwrap();
    write(workspace, "app/BUILD.bazel", "").unwrap();
    write(workspace, "lib/x.cc", "int x;\n").unwrap();
    let output_base = dx_test_scratch::tempdir("dx-changed-self-base-");
    let external = output_base.path().join("external");
    write(&external, "@+local_repository+self.marker", "abc\n").unwrap();
    dx_os_sys_core::fs::link_dir(workspace, &external.join("+local_repository+self")).unwrap();
    dx_os_sys_core::fs::link_dir(workspace, &external.join("_main")).unwrap();
    let rules: [(&str, &[&str]); 3] = [
        ("//app:t", &["@self//lib:x"]),
        ("@self//lib:x", &[]),
        ("//app:other", &[]),
    ];
    let fake = FakeQuery::new(vec![
        graph(&rules),
        FakeQuery::ok(r#"{"self":"+local_repository+self"}"#),
    ])
    .with_info(FakeQuery::ok(&format!(
        "{}\n",
        output_base.path().display()
    )));
    assert_eq!(
        affected_by("lib/x.cc", workspace, &fake),
        strings(&["//app:t"])
    );
}
