use std::io::Write;

use dx_adopt::Applied;
use dx_exec_core::common::{check_stdout_write, report_dx_error};
use dx_output::write_stderr;
use dx_plan::args::Invocation;

use dx_error::DxError;

use super::summaries_suppressed;

pub(super) fn report(
    invocation: &Invocation,
    applied: &Applied,
    notes: &[String],
    result: Result<(), DxError>,
    code: &str,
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

#[cfg(test)]
mod tests {
    use crate::adopt::init_files::Drift;
    use crate::adopt::init_files::Mode;
    use crate::adopt::init_files::{self, InitFile, Kind};
    use crate::adopt::test_support;
    use dx_adopt::LauncherState;
    use std::fs;

    fn plan(root: &Path) -> Vec<InitFile> {
        init_files::plan(root, "my_project", true, &Agent::ALL).expect("plan")
    }

    use std::path::Path;

    use dx_plan::args::Agent;

    use dx_adopt::Applied;
    use dx_error::{DxError, ErrorKind};

    use crate::adopt::init::CODE_INIT_FAILED;
    use crate::adopt::test_support::{Truncated, invocation};

    fn applied(root: &Path, prefix: &str, code: &str, words: &[&str]) -> (i32, String, String) {
        let inv = invocation(words);
        let (mut applied, mut notes) = (Applied::default(), Vec::new());
        let mut files = plan(root);
        files.retain(|file| !matches!(file.kind, Kind::Scaffold(_)));
        let result =
            init_files::apply(root, prefix, &files, Mode::Create, &mut applied, &mut notes);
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
            CODE_INIT_FAILED,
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
        let scratch = dx_test_scratch::scratch("dx-adopt-init-gitlab-").unwrap();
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
    fn launcher_is_written_when_absent_or_stale() {
        let scratch = dx_test_scratch::scratch("dx-adopt-init-launcher-").unwrap();
        let root = scratch.path();
        let (first_code, first_out, _first_err) = init(root);
        assert_eq!(first_code, 0i32);
        assert!(
            first_out.starts_with("wrote tools/dx\nwrote tools/dx.cmd\n"),
            "{first_out}"
        );
        assert_eq!(
            dx_adopt::launcher_state(root, "tools/dx"),
            Some(LauncherState::Current)
        );
        let (second_code, second_out, second_err) = init(root);
        assert_eq!(second_code, 0i32);
        assert!(second_out.is_empty(), "{second_out}");
        assert!(second_err.contains("tools/dx (absent-only, left untouched)"));
        fs::write(
            root.join("tools/dx"),
            "#!/bin/sh\nset -eu\nDX_PINS=.dx/pins\n",
        )
        .expect("stale");
        fs::write(root.join("tools/dx.cmd"), "@echo off\r\nmine\r\n").expect("custom");
        fs::create_dir_all(root.join(".dx")).expect("dx");
        fs::write(root.join(".dx/pins"), "4.5.6\n").expect("pin");
        let (third_code, third_out, third_err) = init(root);
        assert_eq!(third_code, 0i32);
        assert_eq!(third_out, "wrote tools/dx\n");
        assert!(third_err.contains("tools/dx.cmd (absent-only, left untouched)"));
        assert_eq!(
            dx_adopt::launcher_state(root, "tools/dx"),
            Some(LauncherState::Current)
        );
        assert_eq!(
            fs::read_to_string(root.join("tools/dx.cmd")).expect("cmd"),
            "@echo off\r\nmine\r\n"
        );
    }

    #[test]
    fn a_non_semver_pin_is_an_init_failure() {
        let scratch = dx_test_scratch::scratch("dx-adopt-init-launcher-semver-").unwrap();
        let root = scratch.path();
        fs::create_dir_all(root.join(".dx")).expect("dx");
        fs::write(root.join(".dx/pins"), "1\"; x\n").expect("pin");
        drop(init_files::preflight(root, "", &plan(root)).expect_err("expected an error"));
        let (code, _out, err) = init(root);
        assert_eq!(code, 1i32);
        assert!(err.contains("init_failed"));
        assert!(!root.join("tools").exists());
    }

    #[test]
    fn a_file_parent_fails_preflight_without_writing() {
        let scratch = dx_test_scratch::scratch("dx-adopt-init-launcher-fail-").unwrap();
        let root = scratch.path();
        fs::write(root.join("tools"), "file").expect("blocker");
        let error = init_files::preflight(root, "demo/", &plan(root)).expect_err("blocked");
        assert_eq!(error.kind(), ErrorKind::Failure);
        assert_eq!(error.message(), "demo/tools is not a directory");
        let (code, _out, err) = init(root);
        assert_eq!(code, 3i32);
        assert!(err.contains("init_failed"));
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
        let scratch = dx_test_scratch::scratch("dx-adopt-wiring-preset-").unwrap();
        let root = scratch.path();
        let drift = test_support::drift_of(root);
        assert!(drift.missing.contains(&"tools/dx".to_owned()), "{drift:?}");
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
        let scratch = dx_test_scratch::scratch("dx-adopt-wiring-prefix-").unwrap();
        let root = scratch.path();
        let words = [
            "init",
            "--apply",
            "--agents=claude,codex,gemini,copilot",
            "demo",
        ];
        let (code, out, _err) = applied(root, "demo/", CODE_INIT_FAILED, &words);
        assert_eq!(code, 0i32);
        assert_eq!(
            out,
            "wrote demo/tools/dx\nwrote demo/tools/dx.cmd\nwrote demo/tools/bazel\nwrote demo/tools/bazel.bat\nwrote demo/.bazelrc\nwrote demo/.gitignore\nwrote demo/.claude/settings.json\nwrote demo/.codex/hooks.json\nwrote demo/.gemini/settings.json\nwrote demo/.github/hooks/dx.json\nwrote demo/AGENTS.md\nwrote demo/CLAUDE.md\nwrote demo/.github/copilot-instructions.md\nwrote demo/.dx/BUILD.bazel\nwrote demo/.dx/bazelrc\nwrote demo/.dx/config/gitleaks/base.toml\nwrote demo/.dx/config/lychee/base.toml\nwrote demo/.dx/config/typos/base.toml\n"
        );
        fs::write(root.join(".claude/settings.json"), "{\"hooks\": {}}\n").expect("seed");
        let (rerun_code, rerun_out, rerun_err) = applied(root, "demo/", CODE_INIT_FAILED, &words);
        assert_eq!(rerun_code, 0i32);
        assert_eq!(rerun_out, "wrote demo/.claude/settings.json\n");
        assert!(
            rerun_err.contains("dx: demo/tools/dx (absent-only, left untouched)"),
            "{rerun_err}"
        );
        assert!(!rerun_err.contains("add these hooks"), "{rerun_err}");
    }

    #[test]
    fn failures_use_the_given_code() {
        let scratch = dx_test_scratch::scratch("dx-adopt-wiring-code-").unwrap();
        let root = scratch.path();
        fs::write(root.join("AGENTS.md"), "# Mine\n\n<!-- dx:begin -->\n").expect("seed");
        drop(init_files::preflight(root, "demo/", &plan(root)).expect_err("expected an error"));
        let words = [
            "init",
            "--apply",
            "--agents=claude,codex,gemini,copilot",
            "demo",
        ];
        let (code, _out, err) = applied(root, "demo/", CODE_INIT_FAILED, &words);
        assert_eq!(code, 1i32);
        assert!(err.contains("init_failed"));
    }

    #[test]
    fn report_lists_written_files_before_the_error() {
        let inv = invocation(&["init", "--apply"]);
        let applied = Applied {
            refused: vec![".envrc".to_owned()],
            wrote: vec!["tools/dx".to_owned(), "AGENTS.md".to_owned()],
        };
        let notes = vec!["a note".to_owned()];
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let code = super::report(
            &inv,
            &applied,
            &notes,
            Err(DxError::failure("disk full")),
            CODE_INIT_FAILED,
            &mut out,
            &mut err,
        );
        assert_eq!(code, 1i32);
        assert_eq!(
            String::from_utf8_lossy(&out),
            "wrote tools/dx\nwrote AGENTS.md\n"
        );
        let err_text = String::from_utf8_lossy(&err);
        assert!(
            err_text.contains("dx: .envrc (absent-only, left untouched)"),
            "{err_text}"
        );
        assert!(err_text.contains("dx: a note"), "{err_text}");
        assert!(
            err_text.contains("init_failed") && err_text.contains("disk full"),
            "{err_text}"
        );
    }

    #[test]
    fn report_exits_141_only_without_a_write_error() {
        let inv = invocation(&["init", "--apply"]);
        let applied = Applied {
            refused: Vec::new(),
            wrote: vec!["tools/dx".to_owned(), "AGENTS.md".to_owned()],
        };
        let report = |result: Result<(), DxError>| {
            super::report(
                &inv,
                &applied,
                &[],
                result,
                CODE_INIT_FAILED,
                &mut Truncated::after_lines(1),
                &mut Vec::new(),
            )
        };
        assert_eq!(report(Ok(())), 141i32);
        assert_eq!(report(Err(DxError::failure("disk full"))), 1i32);
        assert_eq!(report(Err(DxError::infra("disk full"))), 3i32);
    }

    #[test]
    fn drift_names_each_wiring_gap() {
        let scratch = dx_test_scratch::scratch("dx-adopt-wiring-drift-").unwrap();
        let root = scratch.path();
        let fresh = test_support::drift_of(root);
        assert!(fresh.missing.contains(&"tools/dx".to_owned()), "{fresh:?}");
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
        let drift = test_support::drift_of(root);
        assert_eq!(drift.stale.len(), 3, "{drift:?}");
        assert!(drift.stale.contains(&"AGENTS.md".to_owned()), "{drift:?}");
        assert!(
            drift
                .stale
                .iter()
                .any(|other| other.starts_with(".claude/settings.json (lacks hooks: ")),
            "{drift:?}"
        );
        assert!(
            drift
                .stale
                .contains(&"CLAUDE.md (lacks @AGENTS.md)".to_owned()),
            "{drift:?}"
        );
        fs::write(root.join("AGENTS.md"), "<!-- dx:begin -->\n").expect("orphan");
        assert!(
            test_support::drift_of(root)
                .other
                .iter()
                .any(|other| other.starts_with("AGENTS.md: "))
        );
    }
}
