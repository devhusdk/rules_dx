use std::io::Write;

use dx_adopt::SourceTree;
use dx_exec_core::common;
use dx_plan::args::{Command, Invocation};
use dx_shipped_configs::SHIPPED_CONFIGS;

#[inline]
pub fn sync_preset(invocation: &Invocation, tree: &SourceTree, err: &mut dyn Write) {
    let workspace = tree.root();
    if matches!(
        invocation.command,
        Command::Init
            | Command::Status
            | Command::Upgrade
            | Command::Completion
            | Command::Worktree
    ) || !workspace.join("MODULE.bazel").is_file()
    {
        return;
    }
    let (report, synced) = tree.sync_generated(SHIPPED_CONFIGS);
    common::record_preset_rewritten(report.written.iter().chain(&report.deleted).cloned());
    for warning in report.warnings {
        dx_output::write_stderr(err, format_args!("{warning}\n"));
    }
    if let Err(error) = synced {
        dx_output::write_stderr(
            err,
            format_args!("dx: warning: .dx not refreshed: {error}\n"),
        );
        return;
    }
    match dx_adopt::move_older_bazel_pin(workspace) {
        Ok(None) => {}
        Ok(Some((old, new))) => {
            common::record_preset_rewritten([".bazelversion".to_owned()]);
            dx_output::write_stderr(
                err,
                format_args!(
                    "dx: .bazelversion moved from {old} to {new}, which .dx/bazelrc needs\n"
                ),
            );
        }
        Err(error) => dx_output::write_stderr(
            err,
            format_args!("dx: warning: .bazelversion not moved: {error}\n"),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dx_plan::args;
    use std::fs;
    use std::path::Path;

    const PRESET: &str = ".dx/bazelrc";

    fn workspace(module: bool) -> dx_test_scratch::TempDir {
        let scratch = dx_test_scratch::tempdir("dx-preset-sync-");
        let root = scratch.path();
        if module {
            fs::write(root.join("MODULE.bazel"), "").expect("module");
        }
        scratch
    }

    fn run(command: &str, root: &Path) -> String {
        let argv: &[&str] = if command == "upgrade" {
            &["upgrade", "--to", "1.0.0"]
        } else if command == "completion" {
            &["completion", "bash"]
        } else if command == "worktree" {
            &["worktree", "release"]
        } else {
            &[command]
        };
        let invocation = args::parse(argv).expect("parse");
        let mut err = Vec::new();
        sync_preset(&invocation, &SourceTree::changing(root), &mut err);
        String::from_utf8(err).expect("utf8")
    }

    #[test]
    fn a_fast_run_writes_the_preset_quietly() {
        let scratch = workspace(true);
        let root = scratch.path();
        assert_eq!(run("build", root), "");
        assert!(root.join(PRESET).is_file());
    }

    #[test]
    fn init_status_upgrade_completion_explain_and_worktree_do_not_write() {
        for command in ["init", "status", "upgrade", "completion", "worktree"] {
            let scratch = workspace(true);
            drop(run(command, scratch.path()));
            assert!(!scratch.path().join(".dx").exists(), "{command}");
        }
    }

    #[test]
    fn worktree_add_hook_and_release_never_sync() {
        for argv in [
            &["worktree", "add", "branch"][..],
            &["worktree", "release", "/slot"],
            &["worktree", "hook", "guard"],
            &["worktree", "hook", "bazel"],
        ] {
            let scratch = workspace(true);
            let invocation = args::parse(argv).expect("parse");
            let mut err = Vec::new();
            sync_preset(&invocation, &SourceTree::changing(scratch.path()), &mut err);
            assert!(err.is_empty(), "{argv:?}");
            assert!(!scratch.path().join(".dx").exists(), "{argv:?}");
        }
        assert!(dx_exec_worktree::hook_kind(&["worktree", "hook", "guard"]).is_some());
    }

    #[test]
    fn no_module_does_not_write() {
        let scratch = workspace(false);
        drop(run("build", scratch.path()));
        assert!(!scratch.path().join(".dx").exists());
    }

    #[test]
    fn every_syncing_command_wires_a_language_added_after_the_first_sync() {
        for command in ["build", "generate"] {
            let scratch = workspace(true);
            let root = scratch.path();
            dx_test_scratch::write(root, "pkg/notes.txt", "").unwrap();
            assert_eq!(run("build", root), "");
            let families = || {
                let rc = fs::read_to_string(root.join(PRESET)).expect("rc");
                rc.lines()
                    .find_map(|line| line.strip_prefix("common --repo_env=DX_FAMILIES="))
                    .expect("the families line")
                    .split(',')
                    .map(str::to_owned)
                    .collect::<Vec<String>>()
            };
            let python = "python".to_owned();
            assert!(!families().contains(&python), "{:?}", families());
            dx_test_scratch::write(root, "pkg/a.py", "").unwrap();
            assert_eq!(run(command, root), "");
            assert!(families().contains(&python), "{command}: {:?}", families());
        }
    }

    #[test]
    fn every_syncing_command_names_a_config_dx_does_not_read_until_bazelrc_binds_it() {
        let scratch = workspace(true);
        let root = scratch.path();
        for name in ["App.cs", ".globalconfig"] {
            fs::write(root.join(name), "").expect("file");
        }
        for command in ["build", "check", "generate"] {
            let err = run(command, root);
            assert_eq!(err.lines().count(), 1, "{command}: {err}");
            assert!(
                err.starts_with("dx: warning: dx check does not read .globalconfig"),
                "{command}: {err}"
            );
        }
        fs::write(
            root.join(".bazelrc"),
            "build --@rules_dx//config:config_roslyn=//:roslyn\n",
        )
        .expect("rc");
        assert_eq!(run("check", root), "");
    }

    #[test]
    fn a_bazelrc_dx_cannot_read_is_named_when_a_config_might_be_bound() {
        let scratch = workspace(true);
        let root = scratch.path();
        fs::write(root.join("App.cs"), "").expect("file");
        fs::write(root.join(".bazelrc"), b"\xff").expect("not UTF-8");
        assert_eq!(run("check", root), "");
        fs::write(root.join(".globalconfig"), "").expect("file");
        let err = run("check", root);
        assert_eq!(err.lines().count(), 1, "{err}");
        assert!(
            err.starts_with(
                "dx: warning: dx cannot tell which configs .bazelrc binds: cannot read .bazelrc: "
            ),
            "{err}"
        );
        assert!(root.join(PRESET).is_file());
    }

    #[test]
    fn a_failure_warns_once() {
        let scratch = workspace(true);
        let root = scratch.path();
        fs::write(root.join(".dx"), "file").expect("blocker");
        let err = run("build", root);
        assert!(err.starts_with("dx: warning: .dx not refreshed: "), "{err}");
        assert_eq!(err.lines().count(), 1);
    }
}
