extern crate alloc;

mod agents;
mod attributes;
mod claude_md;
mod completion;
mod config;
mod copilot_md;
mod import;
mod init;
mod init_files;
mod pinned_lock;
mod prompt;
mod release_override;
mod status;
mod status_environment;
mod status_tools;
mod status_unsupported;
#[cfg(test)]
mod test_support;
mod upgrade;
mod wiring;

use dx_adopt::user_patches::{MODULES, Module};
use dx_error::{DxError, ErrorKind};
use dx_update::discover::Fetch;
use std::path::Path;

use std::io::Write;

use dx_output::OutputMode;
use dx_plan::args::{Command, Invocation};
use dx_plan::resolve::QueryRunner;

pub use attributes::execute_attributes;
pub use import::{ImportEnv, execute_import};
pub use init::NextSteps;
pub use init::questions::ask_init;

pub(crate) use dx_exec_core::common::{operational, pre_exec};

pub struct AdoptEnv<'input> {
    pub err: &'input mut dyn Write,
    pub host: Option<&'input str>,
    pub out: &'input mut dyn Write,
    pub query_runner: &'input dyn QueryRunner,
    pub refresh_ide: &'input dyn Fn(&str) -> Option<DxError>,
    pub registry: &'input dyn Fetch,
    pub release_base: Option<&'input str>,
    pub release_source: &'input dyn Fn(&str) -> Result<Option<String>, DxError>,
    pub runner: &'input dyn dx_process::Runner,
    pub workspace: &'input Path,
}

impl std::fmt::Debug for AdoptEnv<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AdoptEnv")
            .field("workspace", &self.workspace)
            .finish_non_exhaustive()
    }
}

#[inline]
#[must_use]
pub fn from_adopt(prefix: &str, error: &dx_adopt::AdoptError) -> DxError {
    use dx_adopt::AdoptError as AdoptFailure;
    let message = match *error {
        AdoptFailure::NotADirectory { ref path } => format!("{prefix}{path} is not a directory"),
        _ => error.to_string(),
    };
    let mapped = match *error {
        AdoptFailure::InitHomeDir
        | AdoptFailure::InitInvalidDir { .. }
        | AdoptFailure::InitInvalidModule { .. }
        | AdoptFailure::UnknownShell { .. }
        | AdoptFailure::NotWatchable { .. }
        | AdoptFailure::WatchRefusesCi
        | AdoptFailure::EmptyVersion
        | AdoptFailure::InvalidDefaults { .. } => DxError::usage(message),
        AdoptFailure::CreateParent { .. }
        | AdoptFailure::WriteFile { .. }
        | AdoptFailure::ReadFile { .. }
        | AdoptFailure::ReadModuleFile { .. }
        | AdoptFailure::WatchSpawn { .. }
        | AdoptFailure::WorkspaceScan { .. } => DxError::infra(message),
        AdoptFailure::PathIo { ref detail } if detail.kind() == ErrorKind::Infra => {
            DxError::infra(message)
        }
        _ => DxError::failure(message),
    };
    mapped.with_location(error.location().map(|place| place.under(prefix)))
}

#[inline]
#[must_use]
pub const fn summaries_suppressed(invocation: &Invocation) -> bool {
    invocation.quiet || matches!(invocation.output, OutputMode::Text { quiet: true })
}

#[must_use]
#[inline]
pub fn execute_adoption(invocation: &Invocation, env: AdoptEnv<'_>) -> i32 {
    execute_with(invocation, env, MODULES)
}

#[must_use]
#[inline]
pub fn execute_init_holding_steps(invocation: &Invocation, env: AdoptEnv<'_>) -> (i32, NextSteps) {
    let mut held = NextSteps::default();
    let code = init::execute_init(invocation, env, MODULES, Some(&mut held));
    (code, held)
}

fn execute_with(invocation: &Invocation, env: AdoptEnv<'_>, patches: &[Module]) -> i32 {
    match invocation.command {
        Command::Init => init::execute_init(invocation, env, patches, None),
        Command::Upgrade => upgrade::execute_upgrade(invocation, env, patches),
        Command::Status => status::execute_status(invocation, env),
        Command::Config => config::execute_config(invocation, env.workspace, env.out, env.err),
        Command::Completion => completion::execute_completion(invocation, env.out, env.err),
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
        | Command::Add
        | Command::Remove
        | Command::Update
        | Command::Sync
        | Command::Watch
        | Command::Docs
        | Command::Worktree
        | Command::Fuzz
        | Command::Fetch => pre_exec(
            invocation.output,
            env.out,
            env.err,
            "not an adoption command",
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{Truncated, env, invocation, run};
    use dx_adopt::{AdoptError as AdoptFailure, MODULE_VERSION};
    use dx_error::Location;
    use std::fs;

    #[test]
    fn from_adopt_classifies_by_cause() {
        use dx_error::ErrorKind;
        let kind = |error: AdoptFailure| from_adopt("", &error).kind();
        assert_eq!(
            kind(AdoptFailure::InitInvalidDir {
                dir: "x".to_owned(),
                reason: "r".to_owned()
            }),
            ErrorKind::Usage
        );
        assert_eq!(
            kind(AdoptFailure::InvalidVersionPin {
                version: "x".to_owned()
            }),
            ErrorKind::Failure
        );
        assert_eq!(
            kind(AdoptFailure::WriteFile {
                path: "p".to_owned(),
                detail: "d".to_owned()
            }),
            ErrorKind::Infra
        );
        assert_eq!(
            from_adopt(
                "d/",
                &AdoptFailure::NotADirectory {
                    path: "p".to_owned()
                }
            )
            .message(),
            "d/p is not a directory"
        );
    }

    #[test]
    fn from_adopt_places_the_error_under_the_prefix() {
        let scratch = dx_test_scratch::tempdir("from-adopt-place-");
        let root = scratch.path();
        fs::write(root.join("MODULE.bazel"), "\nmodule(\n").expect("module");
        let detail = dx_settings::load(root).expect_err("broken");
        assert_eq!(
            from_adopt("d/", &AdoptFailure::Settings { detail }).location(),
            Some(&Location::new("d/MODULE.bazel").with_line(Some(3)))
        );
    }

    #[test]
    fn status_missing_pin_json_truncation_never_reports_success() {
        let scratch = dx_test_scratch::tempdir("status-missing-pipe-");
        fs::write(
            scratch.path().join("MODULE.bazel"),
            format!("bazel_dep(name = \"rules_dx\", version = \"{MODULE_VERSION}\")\n"),
        )
        .expect("module");
        let inv = invocation(&["status", "--output=json"]);
        let run =
            |out: &mut dyn Write| execute_adoption(&inv, env(scratch.path(), out, &mut Vec::new()));
        let mut baseline = Vec::new();
        assert_eq!(run(&mut baseline), 0i32);
        let events: Vec<serde_json::Value> = String::from_utf8(baseline.clone())
            .expect("stdout")
            .lines()
            .map(|line| serde_json::from_str(line).expect("event"))
            .collect();
        assert_eq!(events.last().expect("finished")["exit_code"], 0i32);
        for remaining in [
            0,
            baseline
                .iter()
                .position(|second| *second == b'\n')
                .expect("first event")
                + 1,
            baseline.len() - 1,
        ] {
            assert_eq!(run(&mut Truncated::after_bytes(remaining)), 141i32);
        }
    }

    #[test]
    fn status_drift_reports_propagate_broken_pipe() {
        let scratch = dx_test_scratch::tempdir("adoption-live-pipe-");
        fs::write(
            scratch.path().join("MODULE.bazel"),
            format!("bazel_dep(name = \"rules_dx\", version = \"{MODULE_VERSION}\")\n"),
        )
        .expect("module");
        let inv = invocation(&["status", "--output=json"]);
        let mut baseline = Vec::new();
        let run =
            |out: &mut dyn Write| execute_adoption(&inv, env(scratch.path(), out, &mut Vec::new()));
        assert_eq!(run(&mut baseline), 0i32);
        for remaining in baseline
            .iter()
            .enumerate()
            .filter(|&(_, byte)| *byte == b'\n')
            .map(|(index, _)| index + 1)
            .filter(|offset| *offset < baseline.len())
        {
            assert_eq!(run(&mut Truncated::after_bytes(remaining)), 141i32);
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
            let scratch = dx_test_scratch::tempdir("adoption-pipe-");
            let inv = invocation(words);
            let run = |out: &mut dyn Write| {
                execute_adoption(&inv, env(scratch.path(), out, &mut Vec::new()))
            };
            let mut baseline = Vec::new();
            let code = run(&mut baseline);
            assert!(code <= 1i32 || words[0] == "upgrade", "{words:?}: {code}");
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
                    141i32,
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
        let init_inv = invocation(&["init", "--quiet", "demo"]);
        let init_scratch = dx_test_scratch::tempdir("dx-adopt-cmd-quiet-init-");
        let init_root = init_scratch.path().to_path_buf();
        let (init_code, init_out, _init_err) = run(&init_inv, &init_root);
        assert_eq!(init_code, 1i32);
        assert!(init_out.is_empty(), "{init_out:?}");

        let status_inv = invocation(&["status", "--quiet"]);
        let status_scratch = dx_test_scratch::tempdir("dx-adopt-cmd-quiet-status-");
        let status_root = status_scratch.path().to_path_buf();
        fs::create_dir_all(status_root.join(".dx")).expect("dx");
        fs::write(
            status_root.join("MODULE.bazel"),
            format!("bazel_dep(name = \"rules_dx\", version = \"{MODULE_VERSION}\")\n"),
        )
        .expect("module");
        let (status_code, status_out, _status_err) = run(&status_inv, &status_root);
        assert_eq!(status_code, 0i32);
        assert!(!status_out.is_empty(), "expected non-empty");
    }
}
