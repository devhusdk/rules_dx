use alloc::collections::BTreeSet;
use std::io::Write;

use dx_adopt::Applied;
use dx_exec_core::common::{check_stdout_write, emit_built, emit_event, report_dx_error};
use dx_output::{
    ChangeKind, FileWrite, FinishedCounts, NoticeEvent, OutputMode, command_finished, notice_event,
    refusal_value, write_stderr, written_value,
};
use dx_plan::args::Invocation;

use dx_error::DxError;
use dx_error::code::ErrorCode;
use dx_error::notice::NoticeCode;

use super::summaries_suppressed;

const REASON_EXISTS: &str = "exists";

pub(super) fn report(
    invocation: &Invocation,
    applied: &Applied,
    notes: &[String],
    result: Result<(), DxError>,
    code: ErrorCode,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> i32 {
    for path in &applied.refused {
        write_stderr(
            err,
            format_args!("dx: {path} (absent-only, left untouched)\n"),
        );
    }
    for note in notes {
        write_stderr(err, format_args!("dx: {note}\n"));
    }
    let mut closed = None;
    if !summaries_suppressed(invocation) {
        for path in &applied.wrote {
            let line = match path.strip_prefix("removed:") {
                Some(removed) => format!("removed {removed}"),
                None => format!("wrote {path}"),
            };
            if let Err(exit) = check_stdout_write(writeln!(out, "{line}")) {
                closed = Some(exit);
                break;
            }
        }
    }
    match (result, closed) {
        (Err(error), _) => report_dx_error(invocation.output, out, err, code, &error),
        (Ok(()), Some(exit)) => exit,
        (Ok(()), None) => 0,
    }
}

pub(super) struct Written<'run> {
    pub(super) applied: &'run Applied,
    pub(super) existing: &'run BTreeSet<String>,
    pub(super) notes: &'run [String],
    pub(super) steps: &'run [String],
}

pub(super) fn emit(
    written: &Written<'_>,
    result: Result<(), DxError>,
    code: ErrorCode,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> i32 {
    let counts = match written.emit(out) {
        Ok(counts) => counts,
        Err(exit) => return exit,
    };
    match result {
        Err(error) => report_dx_error(OutputMode::Json, out, err, code, &error),
        Ok(()) => emit_event(out, &command_finished(0, &counts)).map_or_else(|exit| exit, |()| 0),
    }
}

impl Written<'_> {
    fn emit(&self, out: &mut dyn Write) -> Result<FinishedCounts, i32> {
        let (mut created, mut modified) = (0u64, 0u64);
        for entry in &self.applied.wrote {
            let (path, write) = match entry.strip_prefix("removed:") {
                Some(removed) => (removed, FileWrite::Delete),
                None if self.existing.contains(entry) => {
                    modified = modified.saturating_add(1);
                    (entry.as_str(), FileWrite::Modify)
                }
                None => {
                    created = created.saturating_add(1);
                    (entry.as_str(), FileWrite::Create)
                }
            };
            emit_event(out, &written_value(path, write))?;
        }
        for path in &self.applied.refused {
            emit_event(out, &refusal_value(path, ChangeKind::Create, REASON_EXISTS))?;
        }
        for (code, message) in self
            .notes
            .iter()
            .map(|note| (NoticeCode::Wiring, note))
            .chain(
                self.steps
                    .iter()
                    .map(|step| (NoticeCode::InitNextStep, step)),
            )
        {
            emit_built(out, notice_event(&NoticeEvent::info(code, message.clone())))?;
        }
        let total = |paths: &[String]| u64::try_from(paths.len()).unwrap_or(u64::MAX);
        Ok(FinishedCounts {
            changes: Some([created, modified]),
            effects: Some([total(&self.applied.wrote), total(&self.applied.refused)]),
            ..FinishedCounts::default()
        })
    }
}

#[cfg(test)]
mod tests {
    use crate::init_files::Drift;
    use crate::init_files::Mode;
    use crate::init_files::{self, InitFile, Kind};
    use crate::test_support;
    use std::fs;

    use std::path::Path;

    use dx_plan::args::Agent;

    use dx_adopt::Applied;

    use dx_error::code::ErrorCode;
    use dx_error::{DxError, ErrorKind};

    use crate::agents;
    use crate::test_support::{Truncated, invocation};
    use dx_testing::cli::{dx_notes, stderr_diagnostics};
    use dx_worktree::setup;

    fn error_codes(err: &str) -> Vec<&str> {
        stderr_diagnostics(err)
            .into_iter()
            .map(|found| found.0)
            .collect()
    }
    fn plan(root: &Path) -> Vec<InitFile> {
        init_files::plan(root, "my_project", true, &Agent::ALL).expect("plan")
    }

    fn applied(
        root: &Path,
        prefix: &str,
        code: ErrorCode,
        words: &[&str],
    ) -> (i32, String, String) {
        let inv = invocation(words);
        let (mut applied, mut notes) = (Applied::default(), Vec::new());
        let mut files = plan(root);
        files.retain(|file| !matches!(file.kind, Kind::Scaffold(_)));
        let result = init_files::apply(
            root,
            prefix,
            &files,
            Mode::Create(&dx_adopt::UserPatches::default()),
            &mut applied,
            &mut notes,
        );
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let exit = super::report(&inv, &applied, &notes, result, code, &mut out, &mut err);
        (
            exit,
            String::from_utf8_lossy(&out).into_owned(),
            String::from_utf8_lossy(&err).into_owned(),
        )
    }

    fn init(root: &Path) -> (i32, String, String) {
        applied(
            root,
            "",
            ErrorCode::InitFailed,
            &["init", "--apply", "--agents=claude,codex,gemini,copilot"],
        )
    }

    fn full_init(root: &Path) -> (i32, String, String) {
        test_support::run(
            &invocation(&["init", "--apply", "--agents=claude,codex,gemini,copilot"]),
            root,
        )
    }

    #[test]
    fn init_ci_gitlab_writes_a_gitlab_pipeline_and_no_github_workflow() {
        let scratch = dx_test_scratch::tempdir("dx-adopt-init-gitlab-");
        let root = scratch.path();
        let (code, _out, err) =
            test_support::run(&invocation(&["init", "--apply", "--ci", "gitlab"]), root);
        assert_eq!(code, 0i32, "{err}");
        let pipeline = fs::read_to_string(root.join(".gitlab-ci.yml")).expect("pipeline");
        assert!(
            pipeline.contains("/ci/gitlab/dx.gitlab-ci.yml"),
            "{pipeline}"
        );
        assert!(!root.join(".github/workflows").exists());
    }

    #[test]
    fn a_file_parent_fails_preflight_without_writing() {
        let scratch = dx_test_scratch::tempdir("dx-adopt-init-launcher-fail-");
        let root = scratch.path();
        fs::write(root.join(".dx"), "file").expect("blocker");
        let error = init_files::preflight(root, "demo/", &plan(root)).expect_err("blocked");
        assert_eq!(error.kind(), ErrorKind::Failure);
        assert_eq!(error.message(), "demo/.dx is not a directory");
        let (code, _out, err) = full_init(root);
        assert_eq!(code, 1i32);
        assert_eq!(error_codes(&err), [ErrorCode::InitFailed.name()], "{err}");
        let file = scratch.path().join("file");
        fs::write(&file, "x").expect("file");
        let file_error =
            init_files::preflight(&file, "file/", &plan(&file)).expect_err("not a dir");
        assert_eq!(file_error.kind(), ErrorKind::Failure);
        assert_eq!(file_error.message(), "file is not a directory");
        assert!(!root.join(".claude").exists());
    }

    #[test]
    fn drift_names_the_missing_import_and_apply_clears_it() {
        let scratch = dx_test_scratch::tempdir("dx-adopt-wiring-preset-");
        let root = scratch.path();
        let drift = test_support::drift_of(root);
        assert!(
            drift.missing.contains(&"MODULE.bazel".to_owned()),
            "{drift:?}"
        );
        assert_eq!(full_init(root).0, 0i32);
        assert!(
            test_support::drift_of(root).missing.is_empty(),
            "{:?}",
            test_support::drift_of(root).missing
        );
        let preset = root.join(".dx/bazelrc");
        fs::remove_file(&preset).expect("rm");
        assert!(
            test_support::drift_of(root).missing.is_empty(),
            "{:?}",
            test_support::drift_of(root).missing
        );
        assert_eq!(init(root).0, 0i32);
        assert!(preset.exists());
    }

    #[test]
    fn a_prefix_reaches_every_report_line() {
        let scratch = dx_test_scratch::tempdir("dx-adopt-wiring-prefix-");
        let root = scratch.path();
        let words = [
            "init",
            "--apply",
            "--agents=claude,codex,gemini,copilot",
            "demo",
        ];
        let (code, out, _err) = applied(root, "demo/", ErrorCode::InitFailed, &words);
        assert_eq!(code, 0i32);
        assert_eq!(
            out,
            "wrote demo/.bazelrc\nwrote demo/.gitignore\nwrote demo/.claude/settings.json\nwrote demo/.codex/hooks.json\nwrote demo/.gemini/settings.json\nwrote demo/.github/hooks/dx.json\nwrote demo/AGENTS.md\nwrote demo/CLAUDE.md\nwrote demo/.github/copilot-instructions.md\nwrote demo/biome.json\nwrote demo/.cache/dx/config/biome/base.json\nwrote demo/.cache/dx/config/biome/root.json\nwrote demo/.cache/dx/config/lychee/base.toml\nwrote demo/.cache/dx/config/typos/base.toml\nwrote demo/.dx/.gitattributes\nwrote demo/.dx/bazelrc\n"
        );
        fs::write(root.join(".claude/settings.json"), "{\"hooks\": {}}\n").expect("seed");
        let (rerun_code, rerun_out, rerun_err) =
            applied(root, "demo/", ErrorCode::InitFailed, &words);
        assert_eq!(rerun_code, 0i32);
        assert_eq!(rerun_out, "wrote demo/.claude/settings.json\n");
        assert!(rerun_err.is_empty(), "{rerun_err}");
    }

    #[test]
    fn failures_use_the_given_code() {
        let scratch = dx_test_scratch::tempdir("dx-adopt-wiring-code-");
        let root = scratch.path();
        fs::write(root.join("AGENTS.md"), "# Mine\n\n<!-- dx:begin -->\n").expect("seed");
        drop(init_files::preflight(root, "demo/", &plan(root)).expect_err("expected an error"));
        let words = [
            "init",
            "--apply",
            "--agents=claude,codex,gemini,copilot",
            "demo",
        ];
        let (code, _out, err) = applied(root, "demo/", ErrorCode::UpgradeFailed, &words);
        assert_eq!(code, 1i32);
        assert_eq!(
            error_codes(&err),
            [ErrorCode::UpgradeFailed.name()],
            "{err}"
        );
    }

    #[test]
    fn report_lists_written_files_before_the_error() {
        let inv = invocation(&["init", "--apply"]);
        let applied = Applied {
            refused: vec![".envrc".to_owned()],
            wrote: vec!["MODULE.bazel".to_owned(), "AGENTS.md".to_owned()],
        };
        let notes = vec!["a note".to_owned()];
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let code = super::report(
            &inv,
            &applied,
            &notes,
            Err(DxError::failure("disk full")),
            ErrorCode::InitFailed,
            &mut out,
            &mut err,
        );
        assert_eq!(code, 1i32);
        assert_eq!(
            String::from_utf8_lossy(&out),
            "wrote MODULE.bazel\nwrote AGENTS.md\n"
        );
        let err_text = String::from_utf8_lossy(&err);
        assert_eq!(
            dx_notes(&err_text),
            [
                ".envrc (absent-only, left untouched)",
                "a note",
                "init_failed: disk full"
            ],
            "{err_text}"
        );
    }

    #[test]
    fn report_exits_141_only_without_a_write_error() {
        let inv = invocation(&["init", "--apply"]);
        let applied = Applied {
            refused: Vec::new(),
            wrote: vec!["dx".to_owned(), "AGENTS.md".to_owned()],
        };
        let report = |result: Result<(), DxError>| {
            super::report(
                &inv,
                &applied,
                &[],
                result,
                ErrorCode::InitFailed,
                &mut Truncated::after_lines(1),
                &mut Vec::new(),
            )
        };
        assert_eq!(report(Ok(())), 141i32);
        assert_eq!(report(Err(DxError::failure("disk full"))), 1i32);
        assert_eq!(report(Err(DxError::infra("disk full"))), 36i32);
    }

    #[test]
    fn drift_names_each_wiring_gap() {
        let scratch = dx_test_scratch::tempdir("dx-adopt-wiring-drift-");
        let root = scratch.path();
        let fresh = test_support::drift_of(root);
        assert!(
            fresh.missing.contains(&"MODULE.bazel".to_owned()),
            "{fresh:?}"
        );
        for path in [".claude/settings.json", "AGENTS.md", "CLAUDE.md"] {
            assert!(
                !fresh.missing.iter().any(|module| module == path),
                "{path}: {fresh:?}"
            );
        }
        assert_eq!(full_init(root).0, 0i32);
        assert_eq!(test_support::drift_of(root), Drift::default());
        fs::write(root.join(".claude/settings.json"), "{}\n").expect("settings");
        fs::write(root.join("AGENTS.md"), "# Mine\n").expect("agents");
        fs::write(root.join("CLAUDE.md"), "# Mine\n").expect("claude");
        let lacks = setup::workspace_missing(root)
            .0
            .into_iter()
            .find(|entry| entry.0 == setup::SETTINGS)
            .map(|entry| entry.1.join("; "))
            .expect("settings lack hooks");
        let drift = test_support::drift_of(root);
        assert_eq!(
            drift.stale,
            [
                format!("{} (lacks hooks: {lacks})", setup::SETTINGS),
                agents::FILE.to_owned(),
                format!("CLAUDE.md (lacks @{})", agents::FILE),
            ],
            "{drift:?}"
        );
        fs::write(root.join(agents::FILE), "<!-- dx:begin -->\n").expect("orphan");
        let orphan = agents::planned(root, true).expect_err("orphan marker");
        assert_eq!(
            test_support::drift_of(root).other,
            [format!("{}: {orphan}", agents::FILE)]
        );
    }
}
