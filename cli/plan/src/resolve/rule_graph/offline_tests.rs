use super::*;
use crate::args::BuildMode;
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
