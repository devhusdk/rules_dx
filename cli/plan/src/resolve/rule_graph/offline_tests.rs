use super::*;
use crate::args::BuildMode;
use crate::resolve::types::KEEP_GOING_PARTIAL;
use crate::resolve::{FakeQuery, tree, with_analysis_query};
use dx_test_scratch::{tempdir, write};
use dx_testing::cli::{graph_rule, strings};

#[test]
fn a_file_scope_is_resolved_without_downloads() {
    let workspace = tempdir("dx-resolve-offline-");
    write(workspace.path(), "pkg/BUILD.bazel", "").unwrap();
    write(workspace.path(), "pkg/a.py", "").unwrap();
    let blocked = "ERROR: /w/pkg/BUILD.bazel:1:1: error loading package 'pkg': at /w/x.bzl:1:1: no such package '@@rules_x+//': download is disabled\n";
    let owner = [graph_rule("//pkg:lib", &["//pkg:a.py"], &[])];
    for (answer, expected) in [
        (FakeQuery::graph(&owner), Ok(strings(&["//pkg:lib"]))),
        (
            QueryResult {
                code: Some(3),
                ..FakeQuery::failed(blocked)
            },
            Err(UsedRepositoriesError::DownloadNeeded {
                excluded: Vec::new(),
                repositories: strings(&["@@rules_x+"]),
            }),
        ),
    ] {
        let fake = FakeQuery::new(vec![answer]);
        let found = with_analysis_query(&fake, &[], BuildMode::Dev, |runner| {
            resolve_offline(
                &strings(&["pkg/a.py"]),
                &tree(workspace.path()),
                runner,
                &[],
            )
        });
        assert_eq!(found.map(|scope| scope.resolved.targets), expected);
        for (argv, _) in fake.calls() {
            assert!(argv.contains(&OFFLINE_FLAG.to_owned()), "{argv:?}");
        }
    }
}

#[test]
fn an_incomplete_graph_never_names_only_some_users_of_a_file() {
    let workspace = tempdir("dx-resolve-offline-partial-");
    for file in ["a/BUILD.bazel", "b/BUILD.bazel", "data/BUILD.bazel"] {
        write(workspace.path(), file, "").unwrap();
    }
    write(workspace.path(), "data/shared.json", "{}").unwrap();
    let users = [
        graph_rule("//a:x", &["//data:shared.json"], &[]),
        graph_rule("//data:own", &["//data:shared.json"], &[]),
    ];
    let load = |main: QueryResult| {
        let fake = FakeQuery::new(vec![main]);
        resolve_offline(
            &strings(&["data/shared.json"]),
            &tree(workspace.path()),
            &fake,
            &[],
        )
    };
    let partial = |stderr: &str| QueryResult {
        code: Some(KEEP_GOING_PARTIAL),
        stderr: stderr.as_bytes().to_vec(),
        ..FakeQuery::graph(&users)
    };
    assert_eq!(
        load(FakeQuery::graph(&users)).map(|scope| scope.resolved.targets),
        Ok(strings(&["//a:x", "//data:own"]))
    );
    assert_eq!(
        load(partial(
            "ERROR: /w/b/BUILD.bazel:1:1: error loading package 'b': at /w/x.bzl:1:1: no such package '@@rules_x+//': download is disabled\n"
        )),
        Err(UsedRepositoriesError::DownloadNeeded {
            excluded: Vec::new(),
            repositories: strings(&["@@rules_x+"]),
        })
    );
    let broken = load(partial("ERROR: package contains errors: b\n"));
    assert!(
        matches!(&broken, Err(UsedRepositoriesError::NotLoaded { packages, .. }) if *packages == ["//b"]),
        "{broken:?}"
    );
}

#[test]
fn an_excluded_folder_is_kept_only_when_the_scope_names_it_or_its_files() {
    let workspace = tempdir("dx-resolve-offline-excluded-");
    write(workspace.path(), "apps/web/BUILD.bazel", "").unwrap();
    write(workspace.path(), "apps/old/BUILD.bazel", "# dx:exclude\n").unwrap();
    write(workspace.path(), "apps/old/a.py", "").unwrap();
    let owner = [graph_rule("//apps/old:lib", &["//apps/old:a.py"], &[])];
    for (scopes, targets, kept, excluded) in [
        (
            &["apps/old", "apps/web"][..],
            &["//apps/old/...", "//apps/web/..."][..],
            &["//apps/old/..."][..],
            &[][..],
        ),
        (
            &["apps/old/a.py"],
            &["//apps/old:lib"],
            &["//apps/old:lib"],
            &[],
        ),
        (&["apps"], &["//apps/..."], &[], &["//apps/old/..."]),
    ] {
        let fake = FakeQuery::new(vec![FakeQuery::graph(&owner)]);
        let found = resolve_offline(&strings(scopes), &tree(workspace.path()), &fake, &[])
            .unwrap_or_else(|error| panic!("{scopes:?}: {error}"))
            .resolved;
        assert_eq!(found.targets, strings(targets), "{scopes:?}");
        assert_eq!(found.kept, strings(kept), "{scopes:?}");
        assert_eq!(found.excluded, strings(excluded), "{scopes:?}");
    }
}

#[test]
fn only_an_excluded_folder_the_files_do_not_need_may_fail_to_load() {
    let workspace = tempdir("dx-resolve-offline-excluded-broken-");
    write(workspace.path(), "app/BUILD.bazel", "").unwrap();
    write(workspace.path(), "app/a.py", "").unwrap();
    write(workspace.path(), "app/loose.py", "").unwrap();
    write(workspace.path(), "lib/BUILD.bazel", "").unwrap();
    write(workspace.path(), "old/BUILD.bazel", "# dx:exclude\n").unwrap();
    write(workspace.path(), "old/sub/BUILD.bazel", "").unwrap();
    write(workspace.path(), "old/sub/b.py", "").unwrap();
    let graph = [
        graph_rule("//app:app", &["//app:a.py"], &[]),
        graph_rule("//old/sub:half", &["//app:a.py", "//app:loose.py"], &[]),
    ];
    let load = |scope: &str, stderr: &str| {
        let fake = FakeQuery::new(vec![QueryResult {
            code: Some(KEEP_GOING_PARTIAL),
            stderr: stderr.as_bytes().to_vec(),
            ..FakeQuery::graph(&graph)
        }]);
        resolve_offline(&strings(&[scope]), &tree(workspace.path()), &fake, &[])
    };
    let old = "ERROR: package contains errors: old/sub\n";
    let lib = "ERROR: /w/lib/BUILD.bazel:1:1: error loading package 'lib': at /w/x.bzl:1:1: no such package '@@rules_x+//': download is disabled\n";
    let found = load("app/a.py", old).expect("only the excluded folder is broken");
    assert_eq!(found.resolved.targets, strings(&["//app:app"]));
    assert_eq!(found.not_loaded, strings(&["//old/..."]));
    for scope in ["app/loose.py", "old/sub/b.py"] {
        let broken = load(scope, old);
        assert!(
            matches!(&broken, Err(UsedRepositoriesError::NotLoaded { packages, .. }) if *packages == ["//old/sub"]),
            "{scope}: {broken:?}"
        );
    }
    assert_eq!(
        load("app/a.py", &format!("{old}{lib}")),
        Err(UsedRepositoriesError::DownloadNeeded {
            excluded: Vec::new(),
            repositories: strings(&["@@rules_x+"]),
        })
    );
    for unknown in [
        "ERROR: something else\n".to_owned(),
        format!("{old}ERROR: something else\n"),
        "ERROR: no such package '@@x+//y': BUILD file not found\n".to_owned(),
    ] {
        let failed = load("app/a.py", &unknown);
        assert!(
            matches!(failed, Err(UsedRepositoriesError::Query(_))),
            "{unknown}: {failed:?}"
        );
    }
}

#[test]
fn a_missing_repository_is_blamed_on_an_excluded_folder_only_when_all_else_loads() {
    let workspace = tempdir("dx-resolve-offline-unnamed-");
    write(workspace.path(), "app/BUILD.bazel", "").unwrap();
    write(workspace.path(), "app/a.py", "").unwrap();
    write(workspace.path(), "old/BUILD.bazel", "# dx:exclude\n").unwrap();
    write(workspace.path(), "old/sub/BUILD.bazel", "").unwrap();
    let missing = "no such package '@@rules_x+//': download is disabled";
    let unnamed = format!("ERROR: {missing}\n");
    let skipped = format!("ERROR: Skipping '//old/sub:all': {missing}\n");
    let partial = |stderr: &str| QueryResult {
        code: Some(KEEP_GOING_PARTIAL),
        stderr: stderr.as_bytes().to_vec(),
        ..FakeQuery::graph(&[graph_rule("//app:app", &["//app:a.py"], &[])])
    };
    let needs_a_download = |excluded: &[&str]| {
        Err(UsedRepositoriesError::DownloadNeeded {
            excluded: strings(excluded),
            repositories: strings(&["@@rules_x+"]),
        })
    };
    for (excluded, rest, expected) in [
        (Some(&skipped), None, Ok(strings(&["//old/..."]))),
        (None, None, needs_a_download(&[])),
        (
            Some(&skipped),
            Some(unnamed.as_str()),
            needs_a_download(&["//old/..."]),
        ),
        (
            Some(&skipped),
            Some("ERROR: error loading package 'app': it loads a file of old/sub\n"),
            needs_a_download(&["//old/..."]),
        ),
        (
            Some(&skipped),
            Some("ERROR: something else\n"),
            needs_a_download(&["//old/..."]),
        ),
    ] {
        let healthy = || FakeQuery::graph(&[]);
        let fake = FakeQuery::new(vec![
            partial(&unnamed),
            excluded.map_or_else(healthy, |stderr| partial(stderr)),
            rest.map_or_else(healthy, partial),
        ]);
        let found = resolve_offline(&strings(&["app/a.py"]), &tree(workspace.path()), &fake, &[]);
        assert_eq!(found.map(|scope| scope.not_loaded), expected, "{rest:?}");
        if excluded.is_some() {
            let calls = fake.calls();
            let (rest_query, _) = calls.last().expect("a query");
            assert!(
                rest_query.contains(&"--deleted_packages=old/sub".to_owned()),
                "{rest_query:?}"
            );
        }
    }
}

#[test]
fn only_excluded_folders_that_miss_a_repository_are_named() {
    let workspace = tempdir("dx-resolve-offline-hint-");
    for (file, text) in [
        ("app/BUILD.bazel", ""),
        ("app/a.py", ""),
        ("app/loose.py", ""),
        ("syntax/BUILD.bazel", "# dx:exclude\n"),
        ("fetch/BUILD.bazel", "# dx:exclude\n"),
    ] {
        write(workspace.path(), file, text).unwrap();
    }
    let missing = "no such package '@@rules_x+//': download is disabled";
    let syntax = "ERROR: package contains errors: syntax\n";
    let fetch = format!("ERROR: error loading package 'fetch': {missing}\n");
    let partial = |stderr: &str, rules: &[String]| QueryResult {
        code: Some(KEEP_GOING_PARTIAL),
        stderr: stderr.as_bytes().to_vec(),
        ..FakeQuery::graph(rules)
    };
    let owner = [graph_rule("//app:app", &["//app:a.py"], &[])];
    let unnamed = partial(&format!("ERROR: {missing}\n"), &owner);
    let excluded = partial(&format!("{syntax}{fetch}"), &[]);
    let rest = partial("ERROR: something else\n", &[]);
    let named = partial(&format!("{syntax}{fetch}"), &owner);
    for (case, scope, answers) in [
        ("the scope", "app/a.py", vec![unnamed, excluded, rest]),
        ("a package", "app/loose.py", vec![named]),
    ] {
        let fake = FakeQuery::new(answers);
        assert_eq!(
            resolve_offline(&strings(&[scope]), &tree(workspace.path()), &fake, &[])
                .map(|found| found.resolved.targets),
            Err(UsedRepositoriesError::DownloadNeeded {
                excluded: strings(&["//fetch/..."]),
                repositories: strings(&["@@rules_x+"]),
            }),
            "{case}"
        );
    }
}
