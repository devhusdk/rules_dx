use alloc::collections::BTreeSet;
use std::fs;
use std::path::Path;

use dx_output::{DiagnosticEvent, Severity};
use dx_plan::resolve::QueryRunner;

use dx_exec_core::common::git_output;

const TOOL: &str = "dx";
const DRIFT_RULE: &str = "dx/generated-drift";
const PIN_RULE: &str = "dx/pin-mismatch";

pub(crate) fn findings(
    workspace: &Path,
    runner: &dyn QueryRunner,
    rewritten: &[String],
) -> Vec<DiagnosticEvent> {
    if !workspace.join("MODULE.bazel").is_file() {
        return Vec::new();
    }
    let Ok(tracked) = git_output(
        runner,
        workspace,
        "ls-files",
        &["ls-files", "-z", "--", ".dx"],
    ) else {
        return Vec::new();
    };
    let tracked_paths = paths(&tracked);
    let mut found = pin_mismatch(workspace, &tracked_paths);
    let Ok(planned) = dx_generate::plan(workspace, &mut dx_adopt::detected_families) else {
        return found;
    };
    let unstaged = git_output(
        runner,
        workspace,
        "diff",
        &["diff", "--relative", "--name-only", "-z", "--", ".dx"],
    )
    .ok()
    .map(|out| paths(&out));
    for path in &tracked_paths {
        let Some(bytes) = planned.get(path) else {
            if rewritten.contains(path) {
                found.push(drift(path, "is not rendered by the generator any more"));
            }
            continue;
        };
        let staged = unstaged
            .as_ref()
            .is_some_and(|listed| !listed.contains(path));
        let on_disk = fs::read(workspace.join(path)).ok();
        if !staged || on_disk.as_ref() != Some(bytes) || rewritten.contains(path) {
            found.push(drift(path, "differs from the generator output"));
        }
    }
    found
}

fn paths(listing: &[u8]) -> BTreeSet<String> {
    listing
        .split(|byte| *byte == 0)
        .filter(|raw| !raw.is_empty())
        .map(|raw| String::from_utf8_lossy(raw).into_owned())
        .collect()
}

fn drift(path: &str, what: &str) -> DiagnosticEvent {
    DiagnosticEvent {
        rule: Some(DRIFT_RULE.to_owned()),
        path: Some(path.to_owned()),
        ..DiagnosticEvent::new(
            Severity::Error,
            TOOL,
            format!("{path} {what}; run `dx upgrade` or commit .dx/"),
        )
    }
}

fn pin_mismatch(workspace: &Path, tracked: &BTreeSet<String>) -> Vec<DiagnosticEvent> {
    let running = dx_adopt::DX_VERSION;
    if !tracked.contains(".dx/pins") {
        return Vec::new();
    }
    match dx_adopt::read_version_pin(workspace) {
        Ok(pinned) if !pinned.is_empty() && pinned != running => vec![DiagnosticEvent {
            rule: Some(PIN_RULE.to_owned()),
            path: Some(".dx/pins".to_owned()),
            ..DiagnosticEvent::new(
                Severity::Error,
                TOOL,
                format!(".dx/pins is {pinned} but this dx is {running}; run `dx upgrade`"),
            )
        }],
        _ => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::cell::RefCell;
    use core::time::Duration;
    use dx_plan::resolve::QueryResult;
    use dx_process_core::capture;
    use std::io;
    use std::process::Command;

    const BASE: &str = ".dx/config/ruff/base.toml";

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
            let output = capture::run_captured(&mut command, Duration::from_secs(60))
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

    fn committed_in(dir: &str) -> dx_test_scratch::TempDir {
        let scratch = dx_test_scratch::scratch("dx-drift-").unwrap();
        let repo = scratch.path();
        let root = repo.join(dir);
        dx_test_scratch::write(&root, "MODULE.bazel", "").unwrap();
        dx_test_scratch::write(&root, "dx.toml", "schema_version = 1\n").unwrap();
        dx_test_scratch::write(&root, "pkg/a.py", "").unwrap();
        let _unused2 = dx_generate::sync(
            &root,
            dx_generate::Mode::Full,
            &mut dx_adopt::detected_families,
        )
        .expect("sync");
        let _unused3 = dx_test_scratch::git(repo, repo, &["init", "--quiet"]).unwrap();
        let _unused4 = dx_test_scratch::git(repo, repo, &["add", "."]).unwrap();
        let _unused5 =
            dx_test_scratch::git(repo, repo, &["commit", "--quiet", "-m", "base"]).unwrap();
        scratch
    }

    fn rules(root: &Path, rewritten: &[String]) -> Vec<(Option<String>, Option<String>)> {
        findings(root, &Git::default(), rewritten)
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
        dx_test_scratch::write(repo, BASE, "root\n").unwrap();
        let _unused6 = dx_test_scratch::git(repo, repo, &["add", BASE]).unwrap();
        let _unused7 =
            dx_test_scratch::git(repo, repo, &["commit", "--quiet", "-m", "root"]).unwrap();
        let root = repo.join("e2e");
        assert!(rules(&root, &[]).is_empty(), "{:?}", rules(&root, &[]));
        dx_test_scratch::write(&root, BASE, "edited\n").unwrap();
        let want = vec![(Some(DRIFT_RULE.to_owned()), Some(BASE.to_owned()))];
        assert_eq!(rules(&root, &[]), want);
    }

    #[test]
    fn a_hand_edit_is_drift() {
        let scratch = committed();
        let root = scratch.path();
        dx_test_scratch::write(root, BASE, "edited\n").unwrap();
        let want = vec![(Some(DRIFT_RULE.to_owned()), Some(BASE.to_owned()))];
        assert_eq!(rules(root, &[]), want);
    }

    #[test]
    fn a_staged_edit_the_disk_no_longer_shows_is_drift() {
        let scratch = committed();
        let root = scratch.path();
        let planned = fs::read(root.join(BASE)).unwrap();
        dx_test_scratch::write(root, BASE, "edited\n").unwrap();
        let _unused12 = dx_test_scratch::git(root, root, &["add", BASE]).unwrap();
        fs::write(root.join(BASE), planned).unwrap();
        let want = vec![(Some(DRIFT_RULE.to_owned()), Some(BASE.to_owned()))];
        assert_eq!(rules(root, &[]), want);
    }

    #[test]
    fn the_check_runs_git_twice_whatever_the_file_count() {
        let scratch = committed();
        let root = scratch.path();
        let runner = Git::default();
        let found = findings(root, &runner, &[]);
        assert!(found.is_empty(), "{found:?}");
        let tracked = dx_test_scratch::git(root, root, &["ls-files", "--", ".dx"]).unwrap();
        assert!(tracked.lines().count() > 2, "{tracked}");
        assert_eq!(*runner.verbs.borrow(), ["ls-files", "diff"]);
    }

    #[test]
    fn a_committed_edit_the_hook_rewrote_is_drift() {
        let scratch = committed();
        let root = scratch.path();
        dx_test_scratch::write(root, BASE, "edited\n").unwrap();
        let _unused8 = dx_test_scratch::git(root, root, &["add", BASE]).unwrap();
        let _unused9 =
            dx_test_scratch::git(root, root, &["commit", "--quiet", "-m", "edit"]).unwrap();
        let _unused10 = dx_generate::sync(
            root,
            dx_generate::Mode::Full,
            &mut dx_adopt::detected_families,
        )
        .expect("hook");
        let want = vec![(Some(DRIFT_RULE.to_owned()), Some(BASE.to_owned()))];
        assert_eq!(rules(root, &[BASE.to_owned()]), want);
    }

    #[test]
    fn untracked_dx_is_not_drift() {
        let scratch = committed();
        let root = scratch.path();
        let _unused11 =
            dx_test_scratch::git(root, root, &["rm", "--quiet", "--cached", "-r", ".dx"]).unwrap();
        dx_test_scratch::write(root, BASE, "edited\n").unwrap();
        assert!(
            rules(root, &[BASE.to_owned()]).is_empty(),
            "{:?}",
            rules(root, &[BASE.to_owned()])
        );
    }
}
