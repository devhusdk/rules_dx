use dx_error::DxError;
use dx_plan::resolve::QueryRunner;
use std::path::Path;

pub(crate) mod agents;
pub(crate) mod claude_md;
mod completion;
mod config;
mod copilot_md;
mod init;
mod init_files;
mod status;
mod status_tools;
#[cfg(test)]
mod test_support;
mod upgrade;
pub(crate) mod watch;
mod wiring;

use std::io::Write;

use dx_output::OutputMode;
use dx_plan::args::{Command, Invocation};

pub(crate) use dx_exec_core::common::{operational, pre_exec};

/// The adopt env type.
pub struct AdoptEnv<'input> {
    /// The err field.
    pub err: &'input mut dyn Write,
    /// The out field.
    pub out: &'input mut dyn Write,
    /// The query runner field.
    pub query_runner: Option<&'input dyn QueryRunner>,
    /// The runner field.
    pub runner: &'input dyn dx_process::Runner,
    /// The workspace field.
    pub workspace: &'input Path,
}

pub(crate) fn from_adopt(prefix: &str, error: &dx_adopt::AdoptError) -> DxError {
    use dx_adopt::AdoptError as E;
    let message = match error {
        E::NotADirectory { path } => format!("{prefix}{path} is not a directory"),
        E::CreateParent {
            parent: _,
            detail: _,
        }
        | E::WriteFile { path: _, detail: _ }
        | E::ReadFile { path: _, detail: _ }
        | E::ReadVersionPin { detail: _ }
        | E::MissingVersionPin { command: _ }
        | E::ReadModuleFile { detail: _ }
        | E::LoadModuleFile { detail: _ }
        | E::ModulePin { path: _, detail: _ }
        | E::EmptyVersion
        | E::InvalidVersionPin { version: _ }
        | E::LauncherPins { detail: _ }
        | E::CreateDxDir { detail: _ }
        | E::WriteVersionPin { detail: _ }
        | E::WatchRefusesCi
        | E::NotWatchable { command: _ }
        | E::UnknownShell { shell: _ }
        | E::WatchSpawn { detail: _ }
        | E::WatchFailed { detail: _ }
        | E::InitInvalidDir { dir: _, reason: _ }
        | E::InitInvalidModule {
            module: _,
            reason: _,
        }
        | E::ScaffoldEscapesRoot { path: _ }
        | E::WorkspaceScan { detail: _ }
        | E::Generate { detail: _ }
        | E::InvalidDefaults { detail: _ }
        | E::DxConfig { detail: _ } => error.to_string(),
        _ => error.to_string(),
    };
    match error {
        E::InitInvalidDir { dir: _, reason: _ }
        | E::InitInvalidModule {
            module: _,
            reason: _,
        }
        | E::UnknownShell { shell: _ }
        | E::NotWatchable { command: _ }
        | E::WatchRefusesCi
        | E::EmptyVersion
        | E::InvalidDefaults { detail: _ } => DxError::usage(message),
        E::CreateParent {
            parent: _,
            detail: _,
        }
        | E::WriteFile { path: _, detail: _ }
        | E::ReadFile { path: _, detail: _ }
        | E::ReadVersionPin { detail: _ }
        | E::ReadModuleFile { detail: _ }
        | E::CreateDxDir { detail: _ }
        | E::WriteVersionPin { detail: _ }
        | E::WatchSpawn { detail: _ }
        | E::WorkspaceScan { detail: _ } => DxError::infra(message),
        E::MissingVersionPin { command: _ }
        | E::LoadModuleFile { detail: _ }
        | E::ModulePin { path: _, detail: _ }
        | E::InvalidVersionPin { version: _ }
        | E::LauncherPins { detail: _ }
        | E::WatchFailed { detail: _ }
        | E::ScaffoldEscapesRoot { path: _ }
        | E::NotADirectory { path: _ }
        | E::Generate { detail: _ }
        | E::DxConfig { detail: _ }
        | _ => DxError::failure(message),
    }
}

fn summaries_suppressed(invocation: &Invocation) -> bool {
    invocation.quiet || matches!(invocation.output, OutputMode::Text { quiet: true })
}

#[must_use]
/// Execute adoption.
#[inline]
pub fn execute_adoption(invocation: &Invocation, env: AdoptEnv<'_>) -> i32 {
    let AdoptEnv {
        workspace,
        runner,
        query_runner,
        out,
        err,
    } = env;
    match invocation.command {
        Command::Init => init::execute_init(invocation, workspace, out, err),
        Command::Upgrade => {
            upgrade::execute_upgrade(invocation, workspace, runner, query_runner, out, err)
        }
        Command::Status => status::execute_status(invocation, workspace, out, err),
        Command::Config => config::execute_config(invocation, workspace, out, err),
        Command::Completion => completion::execute_completion(invocation, out, err),
        Command::Security
        | Command::License
        | Command::Lint
        | Command::Typecheck
        | Command::Format
        | Command::Generate
        | Command::Build
        | Command::Test
        | Command::Coverage
        | Command::Bench
        | Command::Run
        | Command::Deploy
        | Command::Check
        | Command::Clean
        | Command::Lock
        | Command::Update
        | Command::Sync
        | Command::Watch
        | Command::Docs
        | Command::Worktree
        | Command::Fuzz
        | Command::Fetch => pre_exec(invocation.output, out, err, "not an adoption command"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dx_adopt::{DX_VERSION, MODULE_VERSION};
    use std::fs;

    #[test]
    fn from_adopt_classifies_by_cause() {
        use dx_adopt::AdoptError as E;
        use dx_error::ErrorKind;
        let kind = |error: E| from_adopt("", &error).kind();
        assert_eq!(
            kind(E::InitInvalidDir {
                dir: "x".to_owned(),
                reason: "r".to_owned()
            }),
            ErrorKind::Usage
        );
        assert_eq!(
            kind(E::InvalidVersionPin {
                version: "x".to_owned()
            }),
            ErrorKind::Failure
        );
        assert_eq!(
            kind(E::WriteFile {
                path: "p".to_owned(),
                detail: "d".to_owned()
            }),
            ErrorKind::Infra
        );
        assert_eq!(
            from_adopt(
                "d/",
                &E::NotADirectory {
                    path: "p".to_owned()
                }
            )
            .message(),
            "d/p is not a directory"
        );
    }
    use crate::adopt::test_support::{Truncated, env, invocation, run};

    #[test]
    fn status_missing_pin_json_truncation_never_reports_success() {
        let scratch = dx_test_scratch::scratch("status-missing-pipe-").unwrap();
        fs::write(
            scratch.path().join("MODULE.bazel"),
            format!("bazel_dep(name = \"rules_dx\", version = \"{MODULE_VERSION}\")\n"),
        )
        .expect("module");
        let inv = invocation(&["status", "--output=json"]);
        let run =
            |out: &mut dyn Write| execute_adoption(&inv, env(scratch.path(), out, &mut Vec::new()));
        let mut baseline = Vec::new();
        assert_eq!(run(&mut baseline), 0);
        let events: Vec<serde_json::Value> = String::from_utf8(baseline.clone())
            .expect("stdout")
            .lines()
            .map(|line| serde_json::from_str(line).expect("event"))
            .collect();
        assert_eq!(events.last().expect("finished")["exit_code"], 0);
        for remaining in [
            0,
            baseline
                .iter()
                .position(|second| *second == b'\n')
                .expect("first event")
                + 1,
            baseline.len() - 1,
        ] {
            assert_eq!(run(&mut Truncated::after_bytes(remaining)), 141);
        }
    }

    #[test]
    fn status_drift_reports_propagate_broken_pipe() {
        let scratch = dx_test_scratch::scratch("adoption-live-pipe-").unwrap();
        dx_adopt::write_version_pin(scratch.path(), "9.9.9").expect("drifted pin");
        fs::write(
            scratch.path().join("MODULE.bazel"),
            format!("bazel_dep(name = \"rules_dx\", version = \"{MODULE_VERSION}\")\n"),
        )
        .expect("module");
        let inv = invocation(&["status", "--output=json"]);
        let mut baseline = Vec::new();
        let run =
            |out: &mut dyn Write| execute_adoption(&inv, env(scratch.path(), out, &mut Vec::new()));
        assert_eq!(run(&mut baseline), 0);
        for remaining in baseline
            .iter()
            .enumerate()
            .filter(|(_, byte)| **byte == b'\n')
            .map(|(index, _)| index + 1)
            .filter(|offset| *offset < baseline.len())
        {
            assert_eq!(run(&mut Truncated::after_bytes(remaining)), 141);
        }
    }

    #[test]
    fn status_output_truncation_fails_at_each_document_boundary() {
        truncation_fails_at_each_document_boundary(&[&["status"], &["status", "--output=json"]]);
    }

    #[test]
    fn status_capabilities_output_truncation_fails_at_each_document_boundary() {
        truncation_fails_at_each_document_boundary(&[&["status", "--capabilities"]]);
    }

    #[test]
    fn status_capabilities_json_output_truncation_fails_at_each_document_boundary() {
        truncation_fails_at_each_document_boundary(&[&[
            "status",
            "--output=json",
            "--capabilities",
        ]]);
    }

    #[test]
    fn upgrade_and_completion_output_truncation_fails_at_each_document_boundary() {
        truncation_fails_at_each_document_boundary(&[
            &["upgrade", "--to=2.0.0"],
            &["upgrade", "--to=2.0.0", "--output=json"],
            &["completion", "bash"],
        ]);
    }

    #[test]
    fn init_output_truncation_fails_at_each_document_boundary() {
        truncation_fails_at_each_document_boundary(&[&["init"]]);
    }

    #[test]
    fn init_demo_output_truncation_fails_at_each_document_boundary() {
        truncation_fails_at_each_document_boundary(&[&["init", "demo"]]);
    }

    fn truncation_fails_at_each_document_boundary(cases: &[&[&str]]) {
        for &words in cases {
            let scratch = dx_test_scratch::scratch("adoption-pipe-").unwrap();
            dx_adopt::write_version_pin(scratch.path(), "0.0.0").expect("pin");
            let inv = invocation(words);
            let run = |out: &mut dyn Write| {
                execute_adoption(&inv, env(scratch.path(), out, &mut Vec::new()))
            };
            let mut baseline = Vec::new();
            let code = run(&mut baseline);
            assert!(code <= 1 || words[0] == "upgrade", "{words:?}: {code}");
            if baseline.is_empty() {
                continue;
            }
            let mut boundaries = vec![0, baseline.len() - 1];
            if words[0] != "completion" {
                boundaries.extend(document_starts(&baseline));
            }
            boundaries.sort_unstable();
            boundaries.dedup();
            for remaining in boundaries {
                assert_eq!(
                    run(&mut Truncated::after_bytes(remaining)),
                    141,
                    "{words:?} after {remaining} bytes"
                );
            }
        }
    }

    fn document_starts(output: &[u8]) -> Vec<usize> {
        let kind = |line: &[u8]| -> String {
            serde_json::from_slice::<serde_json::Value>(line)
                .ok()
                .and_then(|event| event["event"].as_str().map(str::to_owned))
                .unwrap_or_else(|| {
                    String::from_utf8_lossy(line)
                        .split_whitespace()
                        .next()
                        .unwrap_or_default()
                        .to_owned()
                })
        };
        let mut starts = Vec::new();
        let mut previous = None;
        let mut offset = 0;
        for line in output.split_inclusive(|byte| *byte == b'\n') {
            let current = kind(line);
            if previous.as_ref() != Some(&current) {
                starts.push(offset);
                previous = Some(current);
            }
            offset += line.len();
        }
        starts
    }

    #[test]
    fn quiet_suppresses_summaries_but_not_results() {
        let inv = invocation(&["init", "--quiet", "demo"]);
        let scratch = dx_test_scratch::scratch("dx-adopt-cmd-quiet-init-").unwrap();
        let root = scratch.path().to_path_buf();
        let (code, out, _err) = run(&inv, &root);
        assert_eq!(code, 1);
        assert!(out.is_empty(), "{out:?}");

        let inv = invocation(&["status", "--quiet"]);
        let scratch = dx_test_scratch::scratch("dx-adopt-cmd-quiet-status-").unwrap();
        let root = scratch.path().to_path_buf();
        fs::create_dir_all(root.join(".dx")).expect("dx");
        fs::write(root.join(".dx/pins"), format!("{DX_VERSION}\n")).expect("pin");
        fs::write(
            root.join("MODULE.bazel"),
            format!("bazel_dep(name = \"rules_dx\", version = \"{MODULE_VERSION}\")\n"),
        )
        .expect("module");
        let (code, out, _err) = run(&inv, &root);
        assert_eq!(code, 0);
        assert!(!out.is_empty(), "expected non-empty");
    }
}
