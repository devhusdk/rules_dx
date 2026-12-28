use crate::compiler_stderr;
use crate::rustc_stderr::{self, ActionDiagnostic};
use crate::skipped_targets::unsupported_reason;
use alloc::collections::BTreeSet;
use core::fmt;
use dx_bep::Foreign;
use dx_bep::{BuildFailure, BuildFailures, FailureStage, StderrRef, collect_build_failures};
use dx_error::notice::NoticeCode;
use dx_exec_core::common::emit_built;
use dx_output::{
    BuildFailureEvent, FailureDiagnostic, FailureRelated, NoticeEvent, OutputMode,
    build_failure_event, notice_event,
};
use dx_plan::plan::host_platform_key;
use std::collections::HashMap;
use std::fs::File;
use std::io::{BufReader, Read as _, Write};
use std::path::Path;

const DIAGNOSTIC_LIMIT: usize = 50;
const STDERR_LIMIT: u64 = 8 * 1024 * 1024;
const LINK_PREFIX: &str = "linking with";
const NOT_BUILT: &str = "target_not_built";
const UPSTREAM_SUFFIX: &str = "_upstream";

const TARGETS_LISTED: usize = 20;
const BUILD_SCRIPT_ACTION: &str = "CargoBuildScriptRun";
const FILE_ERRORS: [&str; 6] = [
    "NotFound",
    "PermissionDenied",
    "ReadOnlyFilesystem",
    "No such file or directory",
    "Permission denied",
    "Read-only file system",
];
const BUILD_SCRIPT_HINT: &str = "A build script runs in a sandbox: it can write only under OUT_DIR and read only the files its target declares.";

struct Diagnostics {
    items: Vec<ActionDiagnostic>,
    status: &'static str,
    total: u64,
}

struct Described<'input>(&'input BuildFailureEvent);

impl fmt::Display for Described<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let event = self.0;
        let unknown = "unknown";
        let mut listed = vec![event.target.as_deref().unwrap_or(unknown)];
        listed.extend(event.targets.iter().map(String::as_str));
        write!(
            f,
            "dx: build failure: {} ({}/{}",
            listed.join(", "),
            event.stage,
            event.category
        )?;
        if let Some(mnemonic) = event.mnemonic.as_ref() {
            write!(f, ", {mnemonic}")?;
        }
        f.write_str(")")?;
        if event.count > 1 {
            write!(f, " x{}", event.count)?;
        }
        if let Some(message) = event.message.as_ref() {
            write!(f, ": {message}")?;
        }
        for diagnostic in &event.diagnostics {
            write!(f, "\n  {}", diagnostic.severity)?;
            if let Some(code) = diagnostic.code.as_ref() {
                write!(f, "[{code}]")?;
            }
            write!(f, ": {}", diagnostic.message)?;
            if let Some(path) = diagnostic.path.as_ref() {
                write!(f, " ({path}")?;
                if let Some(line) = diagnostic.line {
                    write!(f, ":{line}")?;
                    if let Some(column) = diagnostic.column {
                        write!(f, ":{column}")?;
                    }
                }
                f.write_str(")")?;
            }
            for related in &diagnostic.related {
                write!(f, "\n    {}: {}", related.role, related.message)?;
                if let Some(path) = related.path.as_ref() {
                    write!(f, " ({path}")?;
                    if let Some(line) = related.line {
                        write!(f, ":{line}")?;
                        if let Some(column) = related.column {
                            write!(f, ":{column}")?;
                        }
                    }
                    f.write_str(")")?;
                }
                if let Some(replacement) = related.replacement.as_ref() {
                    write!(f, " suggests `{replacement}`")?;
                    if let Some(applicability) = related.applicability.as_ref() {
                        write!(f, " [{applicability}]")?;
                    }
                }
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ReportedFailures {
    pub broken_files: BTreeSet<String>,
    pub build_stage: bool,
    pub compile_only: bool,
    pub count: usize,
}

fn read_stderr(path: &Path) -> Option<Vec<u8>> {
    let file = File::open(path).ok()?;
    let mut bytes = Vec::new();
    let _unused = file.take(STDERR_LIMIT + 1).read_to_end(&mut bytes).ok()?;
    if bytes.len() as u64 > STDERR_LIMIT {
        return None;
    }
    Some(bytes)
}

fn stderr_diagnostics(
    failure: &BuildFailure,
    parse: fn(&[u8]) -> Vec<ActionDiagnostic>,
) -> Diagnostics {
    let StderrRef::Local(path) = &failure.stderr else {
        return Diagnostics {
            status: "unavailable",
            total: 0,
            items: Vec::new(),
        };
    };
    let parsed = read_stderr(path).map(|bytes| parse(&bytes));
    match parsed {
        None => Diagnostics {
            status: "unavailable",
            total: 0,
            items: Vec::new(),
        },
        Some(items) if items.is_empty() => Diagnostics {
            status: "none",
            total: 0,
            items,
        },
        Some(items) => Diagnostics {
            status: "parsed",
            total: items.len() as u64,
            items,
        },
    }
}

fn build_script_message(failure: &BuildFailure) -> Option<String> {
    let message = failure.message.clone();
    if failure.mnemonic.as_deref() != Some(BUILD_SCRIPT_ACTION) {
        return message;
    }
    let StderrRef::Local(path) = &failure.stderr else {
        return message;
    };
    let Some(stderr) = read_stderr(path) else {
        return message;
    };
    let text = String::from_utf8_lossy(&stderr);
    if !FILE_ERRORS.iter().any(|error| text.contains(error)) {
        return message;
    }
    Some(match message {
        Some(message) => format!("{message}\n{BUILD_SCRIPT_HINT}"),
        None => BUILD_SCRIPT_HINT.to_owned(),
    })
}

fn compiler_tool(mnemonic: &str) -> Option<&'static str> {
    let tools = [
        ("CppCompile", "cc"),
        ("Javac", "javac"),
        ("GoCompile", "go"),
        ("Kotlin", "kotlinc"),
        ("Scala", "scalac"),
        ("TypeScript", "tsc"),
        ("CSharp", "csc"),
        ("Swift", "swiftc"),
    ];
    tools
        .iter()
        .find(|entry| {
            let prefix = &entry.0;
            mnemonic.starts_with(prefix)
        })
        .map(|entry| {
            let tool = &entry.1;
            *tool
        })
}

pub(crate) fn to_event(failure: &BuildFailure) -> BuildFailureEvent {
    let mnemonic = failure.mnemonic.as_deref();
    let is_rustc = match mnemonic {
        Some(name) => name == "Clippy" || name.starts_with("Rustc"),
        None => false,
    };
    let tool = if is_rustc {
        Some(if mnemonic == Some("Clippy") {
            "clippy"
        } else {
            "rustc"
        })
    } else {
        mnemonic.and_then(compiler_tool)
    };
    let diagnostics = if is_rustc {
        stderr_diagnostics(failure, rustc_stderr::parse)
    } else if failure.stage == FailureStage::Compilation {
        stderr_diagnostics(failure, compiler_stderr::parse)
    } else {
        Diagnostics {
            status: "unknown",
            total: 0,
            items: Vec::new(),
        }
    };
    let (mut stage, mut category) = (failure.stage, failure.category);
    if is_rustc
        && stage == FailureStage::Compilation
        && diagnostics
            .items
            .iter()
            .any(|item| item.message.starts_with(LINK_PREFIX))
    {
        stage = FailureStage::Linking;
        category = "link_failed";
    }
    BuildFailureEvent {
        target: failure.target.clone(),
        configuration: failure.configuration.clone(),
        target_kind: failure.target_kind.name().to_owned(),
        stage: stage.name().to_owned(),
        category: category.to_owned(),
        mnemonic: failure.mnemonic.clone(),
        primary_output: failure.primary_output.clone(),
        exit_code: failure.exit_code,
        tool: tool.map(str::to_owned),
        message: build_script_message(failure),
        diagnostics_status: diagnostics.status.to_owned(),
        diagnostics_total: diagnostics.total,
        diagnostics: diagnostics
            .items
            .into_iter()
            .take(DIAGNOSTIC_LIMIT)
            .map(|item| FailureDiagnostic {
                severity: item.severity.to_owned(),
                code: item.code,
                message: item.message,
                path: item.file,
                line: item.line,
                column: item.column,
                related: item
                    .related
                    .into_iter()
                    .map(|related| FailureRelated {
                        role: related.role.to_owned(),
                        message: related.message,
                        path: related.file,
                        line: related.line,
                        column: related.column,
                        replacement: related.replacement,
                        applicability: related.applicability,
                    })
                    .collect(),
            })
            .collect(),
        count: 1,
        targets: Vec::new(),
    }
}

fn identity(event: &BuildFailureEvent) -> String {
    let items: Vec<String> = event
        .diagnostics
        .iter()
        .map(|digit| {
            format!(
                "{}|{:?}|{}|{:?}|{:?}|{:?}",
                digit.severity, digit.code, digit.message, digit.path, digit.line, digit.column
            )
        })
        .collect();
    let analysis_with_message =
        event.stage == FailureStage::Analysis.name() && event.message.is_some();
    let owner = if event.diagnostics.is_empty() && !analysis_with_message {
        event.target.clone()
    } else {
        None
    };
    format!(
        "{}|{}|{}|{:?}|{:?}|{:?}|{:?}|{}|{owner:?}|{items:?}",
        event.target_kind,
        event.stage,
        event.category,
        event.mnemonic,
        event.tool,
        event.message,
        event.exit_code,
        event.diagnostics_status,
    )
}

fn dedupe(events: Vec<BuildFailureEvent>) -> Vec<BuildFailureEvent> {
    let mut merged: Vec<BuildFailureEvent> = Vec::new();
    let mut seen: HashMap<String, usize> = HashMap::new();
    for event in events {
        let key = identity(&event);
        let Some(first) = seen.get(&key).and_then(|&at| merged.get_mut(at)) else {
            let _unused = seen.insert(key, merged.len());
            merged.push(event);
            continue;
        };
        first.count += 1;
        if let Some(target) = event.target {
            let known =
                first.target.as_deref() == Some(target.as_str()) || first.targets.contains(&target);
            if !known && first.targets.len() < TARGETS_LISTED {
                first.targets.push(target);
            }
        }
    }
    merged
}

fn add_skip_reason(event: &mut BuildFailureEvent) {
    let Some(message) = event.message.as_mut() else {
        return;
    };
    let host = host_platform_key().unwrap_or_default();
    if let Some(reason) = unsupported_reason(message, &host) {
        message.push('\n');
        message.push_str(&reason);
    }
}

fn unavailable(
    output: OutputMode,
    out: &mut dyn Write,
    err: &mut dyn Write,
    detail: &str,
) -> Result<(), i32> {
    match output {
        OutputMode::Json => {
            let notice = NoticeEvent::warning(NoticeCode::BuildEventsIncomplete, detail.to_owned());
            emit_built(out, notice_event(&notice))
        }
        OutputMode::Text { quiet: _quiet } => {
            dx_output::write_stderr(err, format_args!("dx: build_events_incomplete: {detail}\n"));
            Ok(())
        }
        OutputMode::Diff => Ok(()),
    }
}

#[inline]
pub fn report_build_failures(
    bep: &Path,
    output: OutputMode,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> Result<ReportedFailures, i32> {
    report_own_build_failures(bep, &Foreign::default(), output, out, err)
}

#[inline]
pub fn report_own_build_failures(
    bep: &Path,
    foreign: &Foreign,
    output: OutputMode,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> Result<ReportedFailures, i32> {
    report_unseen(bep, foreign, output, (out, err), &mut BTreeSet::new())
}

#[inline]
pub fn report_unseen(
    bep: &Path,
    foreign: &Foreign,
    output: OutputMode,
    (out, err): (&mut dyn Write, &mut dyn Write),
    printed: &mut BTreeSet<String>,
) -> Result<ReportedFailures, i32> {
    let file = match File::open(bep) {
        Ok(file) => file,
        Err(error) => {
            unavailable(
                output,
                out,
                err,
                &format!("build failures are unknown: {error}"),
            )?;
            return Ok(ReportedFailures::default());
        }
    };
    let collected = collect_build_failures(BufReader::new(file));
    report_collected(&collected, foreign, output, (out, err), printed)
}

#[must_use]
#[inline]
pub fn read_build_failures(bep: &Path) -> Option<BuildFailures> {
    let file = File::open(bep).ok()?;
    Some(collect_build_failures(BufReader::new(file)))
}

fn follows_checked_target(
    failure: &BuildFailure,
    foreign: &Foreign,
    explained: &BTreeSet<&str>,
) -> bool {
    failure.category == NOT_BUILT
        && failure.target.as_deref().is_some_and(|check| {
            let owner = foreign.owner_of(check);
            owner != check
                && (explained.contains(owner)
                    || explained.contains(format!("{owner}{UPSTREAM_SUFFIX}").as_str()))
        })
}

#[inline]
pub fn report_collected(
    collected: &BuildFailures,
    foreign: &Foreign,
    output: OutputMode,
    (out, err): (&mut dyn Write, &mut dyn Write),
    printed: &mut BTreeSet<String>,
) -> Result<ReportedFailures, i32> {
    let explained: BTreeSet<&str> = collected
        .failures
        .iter()
        .filter(|failure| failure.category != NOT_BUILT)
        .filter_map(|failure| failure.target.as_deref())
        .collect();
    let mut events: Vec<BuildFailureEvent> = collected
        .failures
        .iter()
        .filter(|failure| !foreign.covers_target(failure.target.as_deref()))
        .filter(|failure| !follows_checked_target(failure, foreign, &explained))
        .map(to_event)
        .collect();
    for event in &mut events {
        if let Some(target) = &mut event.target {
            *target = foreign.owner_of(target).to_owned();
        }
        add_skip_reason(event);
    }
    let deduped = dedupe(events);
    for event in &deduped {
        if !printed.insert(format!("{event:?}")) {
            continue;
        }
        match output {
            OutputMode::Json => {
                emit_built(out, build_failure_event(event))?;
            }
            OutputMode::Text { quiet: _quiet } => {
                dx_output::write_stderr(err, format_args!("{}\n", Described(event)));
            }
            OutputMode::Diff => {}
        }
    }
    if let Some(problem) = collected.problem.as_ref() {
        unavailable(
            output,
            out,
            err,
            &format!("build events end early, so later failures may be missing: {problem}"),
        )?;
    }
    let compiling = |event: &BuildFailureEvent| event.stage == FailureStage::Compilation.name();
    Ok(ReportedFailures {
        broken_files: deduped
            .iter()
            .flat_map(|event| &event.diagnostics)
            .filter(|diagnostic| diagnostic.severity == "error")
            .filter_map(|diagnostic| diagnostic.path.clone())
            .collect(),
        count: deduped.len(),
        build_stage: deduped.iter().any(|event| {
            event.stage != FailureStage::Analysis.name() && event.category != NOT_BUILT
        }) && !deduped
            .iter()
            .any(|event| event.stage == FailureStage::Analysis.name()),
        compile_only: collected.problem.is_none()
            && deduped.iter().any(compiling)
            && deduped
                .iter()
                .all(|event| compiling(event) || event.category == NOT_BUILT),
    })
}

#[cfg(test)]
mod tests {
    use super::{BuildFailureEvent, FailureDiagnostic, FailureRelated, dedupe};
    use dx_bep::{BuildFailure, FailedTargetKind, FailureStage, StderrRef};
    use serde_json::Value;
    use std::io::ErrorKind;

    #[test]
    fn events_that_differ_only_in_related_still_dedupe() {
        let mut first = to_failure_event_for_test();
        let mut second = first.clone();
        first.diagnostics[0].related = Vec::new();
        second.diagnostics[0].related = vec![FailureRelated {
            role: "note".to_owned(),
            message: "n".to_owned(),
            path: None,
            line: None,
            column: None,
            replacement: None,
            applicability: None,
        }];
        let merged = dedupe(vec![first, second]);
        assert_eq!(merged.len(), 1);
        assert_eq!(merged[0].count, 2);
        assert!(
            merged[0].diagnostics[0].related.is_empty(),
            "{:?}",
            merged[0].diagnostics[0].related
        );
    }

    #[test]
    fn an_explicit_incompatible_target_gets_the_language_reason() {
        let mut event = to_failure_event_for_test();
        event.message = Some(
            "Target //a:x is incompatible and cannot be built, but was explicitly requested.\n  @@rules_dx+//core/platforms:haskell_unsupported"
                .to_owned(),
        );
        super::add_skip_reason(&mut event);
        let message = event.message.unwrap();
        assert!(
            message.contains("\nHaskell is not supported on "),
            "{message}"
        );
        let mut plain = to_failure_event_for_test();
        plain.message = Some("boom".to_owned());
        super::add_skip_reason(&mut plain);
        assert_eq!(plain.message.as_deref(), Some("boom"));
    }

    #[test]
    fn a_build_script_that_cannot_reach_a_file_gets_the_sandbox_hint() {
        let scratch = dx_test_scratch::scratch("build-script-hint").unwrap();
        let stderr = scratch.path().join("stderr");
        for (mnemonic, output, hinted) in [
            ("CargoBuildScriptRun", "Error: Os { kind: NotFound }", true),
            ("CargoBuildScriptRun", "Read-only file system", true),
            ("CargoBuildScriptRun", "panicked: bad input", false),
            ("Rustc", "No such file or directory", false),
        ] {
            std::fs::write(&stderr, output).unwrap();
            let message = super::build_script_message(&BuildFailure {
                category: "action_failed",
                configuration: None,
                exit_code: Some(1),
                message: Some("failed".to_owned()),
                mnemonic: Some(mnemonic.to_owned()),
                primary_output: None,
                stage: FailureStage::Compilation,
                stderr: StderrRef::Local(stderr.clone()),
                target: None,
                target_kind: FailedTargetKind::Other,
            })
            .unwrap();
            assert_eq!(
                message.contains(super::BUILD_SCRIPT_HINT),
                hinted,
                "{mnemonic} {output}: {message}"
            );
        }
    }

    #[test]
    fn analysis_failures_with_the_same_message_merge_across_targets() {
        let mut first = to_failure_event_for_test();
        first.stage = "analysis".to_owned();
        first.category = "analysis_failed".to_owned();
        first.diagnostics = Vec::new();
        first.message = Some("Ruff needs a config.".to_owned());
        let mut second = first.clone();
        second.target = Some("//b:lib".to_owned());
        let merged = dedupe(vec![first, second]);
        assert_eq!(merged.len(), 1);
        assert_eq!(merged[0].count, 2);
        assert_eq!(merged[0].targets, vec!["//b:lib".to_owned()]);
    }

    fn to_failure_event_for_test() -> BuildFailureEvent {
        BuildFailureEvent {
            target: Some("//a:lib".to_owned()),
            configuration: None,
            target_kind: "other".to_owned(),
            stage: "compilation".to_owned(),
            category: "compile_failed".to_owned(),
            mnemonic: Some("Rustc".to_owned()),
            primary_output: None,
            exit_code: Some(1),
            tool: Some("rustc".to_owned()),
            message: None,
            diagnostics_status: "parsed".to_owned(),
            diagnostics_total: 1,
            diagnostics: vec![FailureDiagnostic {
                severity: "error".to_owned(),
                code: None,
                message: "m".to_owned(),
                path: None,
                line: None,
                column: None,
                related: Vec::new(),
            }],
            count: 1,
            targets: Vec::new(),
        }
    }

    #[test]
    fn unavailable_returns_the_stdout_code_when_its_notice_cannot_land() {
        let mut err = Vec::new();
        assert_eq!(
            super::unavailable(
                dx_output::OutputMode::Json,
                &mut dx_test_scratch::FailingWriter(ErrorKind::BrokenPipe),
                &mut err,
                "gone",
            ),
            Err(128i32 + 13i32)
        );
        assert!(err.is_empty(), "{err:?}");
    }

    #[test]
    fn a_notice_that_fails_to_build_ends_the_stream_with_invalid_result() {
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let exit = super::unavailable(dx_output::OutputMode::Json, &mut out, &mut err, "");
        assert_eq!(exit, Err(dx_process::operational_code()));
        let lines: Vec<Value> = String::from_utf8(out)
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        assert_eq!(lines.len(), 2, "{lines:?}");
        assert_eq!(lines[0]["event"], "error");
        assert_eq!(lines[0]["code"], "invalid_result");
        assert_eq!(lines[1]["event"], "command_finished");
        assert_eq!(lines[1]["exit_code"], dx_process::operational_code());
    }
}
