use alloc::collections::BTreeSet;
use std::fs;

use dx_adopt::SourceTree;
use dx_adopt::preset::BAZELRC;
use dx_output::{DiagnosticEvent, Severity};
use dx_path::state::{DX_DIR, LOCAL_DIR, PRESET, RENDERED};
use dx_plan::resolve::QueryRunner;
use dx_process_core::capture;
use dx_shipped_configs::SHIPPED_CONFIGS;

use dx_exec_core::common::git_output;
use dx_generate::GITIGNORE;

const TOOL: &str = "dx";
const DRIFT_RULE: &str = "dx/generated-drift";
const STATE_RULE: &str = "dx/tracked-local-state";
const UNSTAGED: &str = "C";

#[derive(Default)]
struct Index {
    tracked: BTreeSet<String>,
    unstaged: BTreeSet<String>,
}

pub(crate) fn findings(
    tree: &SourceTree,
    runner: &dyn QueryRunner,
    rewritten: &[String],
) -> Vec<DiagnosticEvent> {
    let workspace = tree.root();
    if !workspace.join("MODULE.bazel").is_file() || capture::no_repository(workspace) {
        return Vec::new();
    }
    checked(tree, runner, rewritten).unwrap_or_else(|reason| {
        vec![finding(
            DRIFT_RULE,
            DX_DIR,
            format!("cannot check the generated files: {reason}"),
        )]
    })
}

fn checked(
    tree: &SourceTree,
    runner: &dyn QueryRunner,
    rewritten: &[String],
) -> Result<Vec<DiagnosticEvent>, String> {
    let workspace = tree.root();
    let listed = git_output(
        runner,
        workspace,
        "ls-files",
        &[
            "ls-files",
            "-z",
            "-t",
            "--cached",
            "--modified",
            "--",
            DX_DIR,
            LOCAL_DIR,
            BAZELRC,
            GITIGNORE,
        ],
    )
    .map_err(|error| error.to_string())?;
    let Index { tracked, unstaged } = index_of(&listed);
    let mut found = Vec::new();
    if tracked.iter().any(|path| dx_adopt::is_dx_state(path)) {
        found.push(finding(
            STATE_RULE,
            LOCAL_DIR,
            format!("{LOCAL_DIR} is committed; run `git rm -r --cached {LOCAL_DIR}`"),
        ));
    }
    let planned = tree
        .generated(SHIPPED_CONFIGS)
        .map_err(|error| error.to_string())?;
    for path in &tracked {
        let Some(bytes) = planned.get(path) else {
            if rewritten.contains(path) {
                found.push(drift(
                    path,
                    if path == GITIGNORE {
                        "does not list the files dx makes"
                    } else {
                        "is not rendered by the generator any more"
                    },
                ));
            }
            continue;
        };
        let on_disk = fs::read(workspace.join(path)).ok();
        if on_disk.as_ref() != Some(bytes) || rewritten.contains(path) {
            found.push(drift(path, "differs from the generator output"));
        } else if unstaged.contains(path) {
            found.push(finding(
                DRIFT_RULE,
                path,
                format!("{path} is up to date but not staged; run `git add {path}` and commit it"),
            ));
        }
    }
    let uncommitted: Vec<&str> = RENDERED
        .into_iter()
        .filter(|path| !tracked.contains(*path))
        .collect();
    if tracked.contains(BAZELRC)
        && !uncommitted.is_empty()
        && dx_adopt::inspect_preset(workspace).is_ok_and(|state| state.is_imported())
    {
        found.extend(uncommitted.into_iter().map(|path| {
            finding(
                DRIFT_RULE,
                path,
                format!(
                    "{path} is not committed, but {BAZELRC} imports {PRESET}; commit it, and remove any {GITIGNORE} line that matches it"
                ),
            )
        }));
    }
    Ok(found)
}

fn index_of(listing: &[u8]) -> Index {
    let mut index = Index::default();
    for record in listing.split(|byte| *byte == 0) {
        let text = String::from_utf8_lossy(record);
        let Some((tag, path)) = text.split_once(' ') else {
            continue;
        };
        let paths = if tag == UNSTAGED {
            &mut index.unstaged
        } else {
            &mut index.tracked
        };
        let _inserted = paths.insert(path.to_owned());
    }
    index
}

fn drift(path: &str, what: &str) -> DiagnosticEvent {
    finding(
        DRIFT_RULE,
        path,
        format!("{path} {what}; run `dx check --apply` and commit it"),
    )
}

fn finding(rule: &str, path: &str, message: String) -> DiagnosticEvent {
    DiagnosticEvent {
        rule: Some(rule.to_owned()),
        path: Some(path.to_owned()),
        ..DiagnosticEvent::new(Severity::Error, TOOL, message)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::cell::RefCell;
    use dx_path::state::ATTRIBUTES;
    use dx_plan::resolve::QueryResult;
    use std::io;
    use std::path::Path;
    use std::process::Command;

    #[derive(Default)]
    struct Git {
        verbs: RefCell<Vec<String>>,
    }

    impl QueryRunner for Git {
        fn run_query(&self, argv: &[String], cwd: &Path) -> io::Result<QueryResult> {
            self.verbs
                .borrow_mut()
                .push(argv.get(1).cloned().unwrap_or_default());
            let mut command = Command::new(&argv[0]);
            let _unused1 = command.args(&argv[1..]).current_dir(cwd);
            let output = capture::run_captured(&mut command, dx_test_wait::time_left())
                .map_err(io::Error::other)?;
            Ok(QueryResult {
                code: output.code,
                stdout: output.stdout,
                stderr: output.stderr,
            })
        }
    }

    fn committed() -> dx_test_scratch::TempDir {
        committed_in("")
    }

    fn committed_in(dir: &'static str) -> dx_test_scratch::TempDir {
        let key = if dir.is_empty() {
            "dx-drift-root"
        } else {
            "dx-drift-e2e"
        };
        let base = dx_testing::cached_tree(key, |repo| {
            let root = repo.join(dir);
            dx_test_scratch::write(&root, "MODULE.bazel", "").unwrap();
            dx_test_scratch::write(&root, "pkg/a.py", "").unwrap();
            dx_test_scratch::write(&root, ".gitignore", "/.cache/dx/\n").unwrap();
            let _unused2 = dx_generate::sync(&root, SHIPPED_CONFIGS, &mut || {
                dx_adopt::detected(&SourceTree::changing(&root))
            })
            .expect("sync");
            dx_test_git::init_main(repo, repo);
            dx_test_git::commit_all(repo, repo, "base");
        });
        let scratch = dx_test_scratch::tempdir("dx-drift-");
        dx_testing::copy_tree(base, scratch.path());
        scratch
    }

    fn rules(root: &Path, rewritten: &[String]) -> Vec<(Option<String>, Option<String>)> {
        findings(&SourceTree::changing(root), &Git::default(), rewritten)
            .into_iter()
            .map(|found| (found.rule, found.path))
            .collect()
    }

    #[test]
    fn a_clean_checkout_passes() {
        let scratch = committed();
        assert!(
            rules(scratch.path(), &[]).is_empty(),
            "{:?}",
            rules(scratch.path(), &[])
        );
    }

    #[test]
    fn a_workspace_below_the_repository_root_reads_its_own_dx() {
        let scratch = committed_in("e2e");
        let repo = scratch.path();
        dx_test_scratch::write(repo, PRESET, "root\n").unwrap();
        drop(dx_test_git::git_ok(repo, repo, &["add", PRESET]));
        drop(dx_test_git::git_ok(
            repo,
            repo,
            &["commit", "--quiet", "-m", "root"],
        ));
        let root = repo.join("e2e");
        assert!(rules(&root, &[]).is_empty(), "{:?}", rules(&root, &[]));
        dx_test_scratch::write(&root, PRESET, "edited\n").unwrap();
        let want = vec![(Some(DRIFT_RULE.to_owned()), Some(PRESET.to_owned()))];
        assert_eq!(rules(&root, &[]), want);
    }

    #[test]
    fn a_repository_git_cannot_read_fails_the_check() {
        let scratch = committed();
        let root = scratch.path();
        dx_test_scratch::write(root, ".git/config", "[").unwrap();
        let found = findings(&SourceTree::changing(root), &Git::default(), &[]);
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(found[0].severity, Severity::Error);
        assert!(found[0].message.contains("bad config"), "{found:?}");
    }

    #[test]
    fn a_workspace_outside_git_is_not_checked() {
        let test = "generated_drift::tests::a_workspace_outside_git_is_not_checked";
        dx_testing::outside_git(test, || {
            let scratch = dx_test_scratch::tempdir("dx-drift-bare-");
            dx_test_scratch::write(scratch.path(), "MODULE.bazel", "").unwrap();
            let runner = Git::default();
            let found = findings(&SourceTree::changing(scratch.path()), &runner, &[]);
            assert!(found.is_empty(), "{found:?}");
            assert!(runner.verbs.borrow().is_empty());
        });
    }

    #[test]
    fn a_hand_edit_is_drift() {
        let scratch = committed();
        let root = scratch.path();
        dx_test_scratch::write(root, PRESET, "edited\n").unwrap();
        let want = vec![(Some(DRIFT_RULE.to_owned()), Some(PRESET.to_owned()))];
        assert_eq!(rules(root, &[]), want);
    }

    #[test]
    fn a_staged_edit_the_disk_no_longer_shows_is_drift() {
        let scratch = committed();
        let root = scratch.path();
        let planned = fs::read(root.join(PRESET)).unwrap();
        dx_test_scratch::write(root, PRESET, "edited\n").unwrap();
        drop(dx_test_git::git_ok(root, root, &["add", PRESET]));
        fs::write(root.join(PRESET), planned).unwrap();
        let want = vec![(Some(DRIFT_RULE.to_owned()), Some(PRESET.to_owned()))];
        assert_eq!(rules(root, &[]), want);
    }

    #[test]
    fn the_check_runs_git_once_whatever_the_file_count() {
        let scratch = committed();
        let root = scratch.path();
        dx_test_scratch::write(root, ".dx/notes.txt", "").unwrap();
        drop(dx_test_git::git_ok(root, root, &["add", ".dx/notes.txt"]));
        let runner = Git::default();
        let found = findings(&SourceTree::changing(root), &runner, &[]);
        assert!(found.is_empty(), "{found:?}");
        let tracked = dx_test_git::git_ok(root, root, &["ls-files", "--", ".dx"]);
        assert!(tracked.lines().count() > 1, "{tracked}");
        assert_eq!(*runner.verbs.borrow(), ["ls-files"]);
    }

    #[test]
    fn a_regenerated_file_not_yet_staged_asks_to_stage_it() {
        let scratch = committed();
        let root = scratch.path();
        let planned = fs::read(root.join(PRESET)).unwrap();
        dx_test_scratch::write(root, PRESET, "edited\n").unwrap();
        drop(dx_test_git::git_ok(root, root, &["add", PRESET]));
        drop(dx_test_git::git_ok(
            root,
            root,
            &["commit", "--quiet", "-m", "edit"],
        ));
        fs::write(root.join(PRESET), planned).unwrap();
        let found = findings(&SourceTree::changing(root), &Git::default(), &[]);
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(found[0].message.contains("git add"), "{found:?}");
    }

    #[test]
    fn a_deleted_file_is_drift() {
        let scratch = committed();
        let root = scratch.path();
        fs::remove_file(root.join(PRESET)).unwrap();
        let want = vec![(Some(DRIFT_RULE.to_owned()), Some(PRESET.to_owned()))];
        assert_eq!(rules(root, &[]), want);
    }

    #[test]
    fn a_committed_edit_the_hook_rewrote_is_drift() {
        let scratch = committed();
        let root = scratch.path();
        dx_test_scratch::write(root, PRESET, "edited\n").unwrap();
        drop(dx_test_git::git_ok(root, root, &["add", PRESET]));
        drop(dx_test_git::git_ok(
            root,
            root,
            &["commit", "--quiet", "-m", "edit"],
        ));
        let _unused10 = dx_generate::sync(root, SHIPPED_CONFIGS, &mut || {
            dx_adopt::detected(&SourceTree::changing(root))
        })
        .expect("hook");
        let want = vec![(Some(DRIFT_RULE.to_owned()), Some(PRESET.to_owned()))];
        assert_eq!(rules(root, &[PRESET.to_owned()]), want);
    }

    #[test]
    fn an_ignore_list_the_hook_rewrote_is_drift() {
        let scratch = committed();
        let root = scratch.path();
        dx_test_scratch::write(root, GITIGNORE, "/.cache/dx/\n").unwrap();
        assert_eq!(rules(root, &[]), Vec::new());
        let want = vec![(Some(DRIFT_RULE.to_owned()), Some(GITIGNORE.to_owned()))];
        assert_eq!(rules(root, &[GITIGNORE.to_owned()]), want);
    }

    #[test]
    fn untracked_dx_is_not_drift() {
        let scratch = committed();
        let root = scratch.path();
        drop(dx_test_git::git_ok(
            root,
            root,
            &["rm", "--quiet", "--cached", "-r", ".dx"],
        ));
        dx_test_scratch::write(root, PRESET, "edited\n").unwrap();
        assert!(
            rules(root, &[PRESET.to_owned()]).is_empty(),
            "{:?}",
            rules(root, &[PRESET.to_owned()])
        );
    }

    #[test]
    fn committed_local_state_is_one_error() {
        let scratch = committed();
        let root = scratch.path();
        for name in ["one", "two"] {
            dx_test_scratch::write(root, &format!("{LOCAL_DIR}/{name}"), "").unwrap();
        }
        drop(dx_test_git::git_ok(root, root, &["add", "-f", LOCAL_DIR]));
        let want = vec![(Some(STATE_RULE.to_owned()), Some(LOCAL_DIR.to_owned()))];
        assert_eq!(rules(root, &[]), want);
    }

    #[test]
    fn the_files_beside_an_imported_preset_must_be_committed() {
        let import = dx_adopt::preset_files()
            .into_iter()
            .find_map(|(path, text)| (path == BAZELRC).then_some(text))
            .unwrap();
        let commented = import.replace("try-import", "# try-import");
        for (rc, add, untracked, reported) in [
            (&import, true, &[PRESET][..], true),
            (&import, true, &[ATTRIBUTES], true),
            (&import, true, &RENDERED, true),
            (&import, false, &RENDERED, false),
            (&commented, true, &RENDERED, false),
        ] {
            let scratch = committed();
            let root = scratch.path();
            drop(dx_test_git::git_ok(
                root,
                root,
                &[&["rm", "--quiet", "--cached"], untracked].concat(),
            ));
            dx_test_scratch::write(root, BAZELRC, rc).unwrap();
            if add {
                drop(dx_test_git::git_ok(root, root, &["add", BAZELRC]));
            }
            let want: Vec<_> = untracked
                .iter()
                .filter(|_| reported)
                .map(|path| (Some(DRIFT_RULE.to_owned()), Some((*path).to_owned())))
                .collect();
            assert_eq!(rules(root, &[]), want, "{rc:?} added: {add} {untracked:?}");
        }
    }
}
