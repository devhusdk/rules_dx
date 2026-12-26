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
        assert_eq!(found.map(|resolved| resolved.targets), expected);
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
        load(FakeQuery::graph(&users)).map(|resolved| resolved.targets),
        Ok(strings(&["//a:x", "//data:own"]))
    );
    assert_eq!(
        load(partial(
            "ERROR: /w/b/BUILD.bazel:1:1: error loading package 'b': at /w/x.bzl:1:1: no such package '@@rules_x+//': download is disabled\n"
        )),
        Err(UsedRepositoriesError::DownloadNeeded {
            repositories: strings(&["@@rules_x+"]),
        })
    );
    let broken = load(partial("ERROR: package contains errors: b\n"));
    assert!(
        matches!(
            broken,
            Err(UsedRepositoriesError::Query(
                ResolveError::QueryFailed { .. }
            ))
        ),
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
            .unwrap_or_else(|error| panic!("{scopes:?}: {error}"));
        assert_eq!(found.targets, strings(targets), "{scopes:?}");
        assert_eq!(found.kept, strings(kept), "{scopes:?}");
        assert_eq!(found.excluded, strings(excluded), "{scopes:?}");
    }
}
