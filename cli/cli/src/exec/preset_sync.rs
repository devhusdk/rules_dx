use std::io::Write;
use std::path::Path;

use dx_exec_core::common;
use dx_generate::Mode;
use dx_plan::args::{Command, Invocation};

#[inline]
pub fn sync_preset(invocation: &Invocation, workspace: &Path, err: &mut dyn Write) {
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
    let mode = match invocation.command {
        Command::Generate | Command::Check => Mode::Full,
        Command::Security
        | Command::License
        | Command::Lint
        | Command::Typecheck
        | Command::Format
        | Command::Build
        | Command::Test
        | Command::Coverage
        | Command::Bench
        | Command::Run
        | Command::Deploy
        | Command::Clean
        | Command::Lock
        | Command::Update
        | Command::Sync
        | Command::Init
        | Command::Upgrade
        | Command::Status
        | Command::Watch
        | Command::Completion
        | Command::Docs
        | Command::Worktree
        | Command::Fuzz
        | Command::Config
        | Command::Fetch => Mode::Fast,
    };
    match dx_generate::sync(workspace, mode, &mut dx_adopt::detected_families) {
        Ok(report) => {
            common::record_preset_rewritten(report.written.iter().chain(&report.deleted).cloned());
            for warning in report.warnings {
                dx_output::write_stderr(err, format_args!("{warning}\n"));
            }
        }
        Err(error) => {
            dx_output::write_stderr(
                err,
                format_args!("dx: warning: .dx not refreshed: {error}\n"),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dx_plan::args;
    use std::fs;

    const PRESET: &str = ".dx/bazelrc";

    fn workspace(module: bool) -> dx_test_scratch::TempDir {
        let scratch = dx_test_scratch::scratch("dx-preset-sync-").unwrap();
        let root = scratch.path();
        if module {
            fs::write(root.join("MODULE.bazel"), "").expect("module");
        }
        fs::write(root.join("dx.toml"), "schema_version = 1\n").expect("dx.toml");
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
        sync_preset(&invocation, root, &mut err);
        String::from_utf8(err).expect("utf8")
    }

    #[test]
    fn a_fast_run_writes_the_preset_quietly() {
        let scratch = workspace(true);
        let root = scratch.path();
        assert_eq!(run("build", root), "");
        assert!(root.join(PRESET).is_file());
        assert!(root.join(".dx/BUILD.bazel").is_file());
    }

    #[test]
    fn init_status_upgrade_completion_and_worktree_do_not_write() {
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
            sync_preset(&invocation, scratch.path(), &mut err);
            assert!(err.is_empty(), "{argv:?}");
            assert!(!scratch.path().join(".dx").exists(), "{argv:?}");
        }
        assert!(crate::exec::hook_kind(&["worktree", "hook", "guard"]).is_some());
    }

    #[test]
    fn no_module_does_not_write() {
        let scratch = workspace(false);
        drop(run("build", scratch.path()));
        assert!(!scratch.path().join(".dx").exists());
    }

    #[test]
    fn generate_wires_a_language_added_after_the_first_sync() {
        let scratch = workspace(true);
        let root = scratch.path();
        assert_eq!(run("build", root), "");
        let policy = || fs::read_to_string(root.join(".dx/BUILD.bazel")).expect("policy");
        assert!(!policy().contains("\"python\""), "{}", policy());
        dx_test_scratch::write(root, "pkg/a.py", "").unwrap();
        assert_eq!(run("generate", root), "");
        assert!(policy().contains("\"python\""), "{}", policy());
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
