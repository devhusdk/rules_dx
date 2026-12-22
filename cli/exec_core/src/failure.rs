use crate::bazel_hint;
use crate::common::{CODE_INVALID_RESULT, emit_event, flush_out, stdout_output_code};
use crate::guidance;
use dx_adopt::dependency_sets::DependencySetsError;
use dx_error::code::{Cause, ErrorCode};
use dx_output::{
    Excerpt, FailureFacts, FinishedCounts, OutputMode, command_finished, failure_event,
};
use dx_plan::args::Command;
use dx_plan::args::help;
use dx_plan::resolve::{QueryFailure, ResolveError};
use dx_process::{interrupted_code, operational_code, pre_exec_code};
use dx_process_core::interrupted;
use std::io;
use std::io::Write;
use std::panic;
use std::panic::PanicHookInfo;
use std::sync::OnceLock;
use std::thread;

pub const CODE_INVALID_ARGUMENTS: &str = ErrorCode::InvalidArguments.name();
pub const CODE_INVALID_CONFIG: &str = ErrorCode::InvalidConfig.name();
pub const CODE_INVALID_SCOPE: &str = ErrorCode::InvalidScope.name();
pub const CODE_NO_OWNER: &str = ErrorCode::NoOwner.name();
pub const CODE_NO_TESTS: &str = ErrorCode::NoTests.name();
pub const CODE_NOT_DEPLOYABLE: &str = ErrorCode::NotDeployable.name();
pub const CODE_QUERY_LAUNCH_FAILED: &str = ErrorCode::QueryLaunchFailed.name();
pub const CODE_QUERY_FAILED: &str = ErrorCode::QueryFailed.name();
pub const CODE_BAZEL_FAILED: &str = ErrorCode::BazelFailed.name();
pub const CODE_TESTS_FAILED: &str = ErrorCode::TestsFailed.name();
pub const CODE_APPLICATION_FAILED: &str = ErrorCode::ApplicationFailed.name();
pub const CODE_ANALYSIS_FAILED: &str = ErrorCode::AnalysisFailed.name();
pub const CODE_DISK_FULL: &str = ErrorCode::DiskFull.name();
pub const CODE_SERVER_CRASHED: &str = ErrorCode::ServerCrashed.name();
pub const CODE_SERVER_OUT_OF_MEMORY: &str = ErrorCode::ServerOutOfMemory.name();
pub const CODE_LOCKFILE_DRIFT: &str = ErrorCode::LockfileDrift.name();
pub const CODE_STALE_GENERATED: &str = ErrorCode::StaleGenerated.name();
pub const CODE_FETCH_FAILED: &str = ErrorCode::FetchFailed.name();
pub const CODE_NO_TOOLCHAIN: &str = ErrorCode::NoToolchain.name();
pub const CODE_MODULE_NOT_FOUND: &str = ErrorCode::ModuleNotFound.name();
pub const CODE_PATH_TOO_LONG: &str = ErrorCode::PathTooLong.name();

static USAGE_COMMAND: OnceLock<Command> = OnceLock::new();

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Failure {
    pub code: String,
    pub excerpt: Option<Box<Excerpt>>,
    pub exit: i32,
    pub message: String,
    pub next: Option<String>,
    pub phase: Option<&'static str>,
    pub status: Option<i32>,
    pub usage: bool,
}

impl Failure {
    #[inline]
    #[must_use]
    pub fn cause(&self) -> Cause {
        Cause::of(&self.code)
    }

    #[inline]
    #[must_use]
    pub fn new(code: &str, message: &str, exit: i32) -> Self {
        Self {
            code: code.to_owned(),
            message: message.to_owned(),
            exit,
            status: None,
            excerpt: None,
            next: None,
            phase: None,
            usage: true,
        }
    }

    #[inline]
    #[must_use]
    pub fn dependency_sets(error: &DependencySetsError) -> Self {
        let code = match *error {
            DependencySetsError::InvalidPackage { .. }
            | DependencySetsError::NoOwningSet { .. }
            | DependencySetsError::UnknownSelector { .. } => CODE_INVALID_ARGUMENTS,
            DependencySetsError::ConflictingOwnership { .. }
            | DependencySetsError::DuplicateName { .. }
            | DependencySetsError::EscapingPath { .. }
            | DependencySetsError::Hubs { .. }
            | DependencySetsError::InvalidManifest { .. }
            | DependencySetsError::InvalidName { .. }
            | DependencySetsError::InvalidRepository { .. }
            | DependencySetsError::InvalidToml { .. }
            | DependencySetsError::MissingFile { .. }
            | DependencySetsError::MissingPinnedLock { .. }
            | DependencySetsError::Module { .. }
            | DependencySetsError::NotUtf8 { .. }
            | DependencySetsError::OutsideWorkspace { .. }
            | DependencySetsError::Read { .. }
            | DependencySetsError::StaleLock { .. }
            | DependencySetsError::UnsupportedCargoHub { .. }
            | DependencySetsError::UnsupportedGoLayout { .. }
            | DependencySetsError::UnsupportedMavenHub { .. }
            | DependencySetsError::UnsupportedNpmLayout { .. }
            | DependencySetsError::UnsupportedSettings { .. } => CODE_INVALID_CONFIG,
        };
        Self::new(code, &error.to_string(), pre_exec_code())
    }

    #[inline]
    #[must_use]
    pub fn invalid_arguments(message: &str) -> Self {
        Self::new(CODE_INVALID_ARGUMENTS, message, pre_exec_code())
    }

    #[inline]
    #[must_use]
    pub fn resolve(error: &ResolveError) -> Self {
        let (code, exit) = match error {
            ResolveError::QueryFailed {
                failure: QueryFailure::Launch { .. },
                ..
            } => (CODE_QUERY_LAUNCH_FAILED, operational_code()),
            ResolveError::QueryFailed {
                failure: QueryFailure::Prepare { .. },
                ..
            }
            | ResolveError::EmptyScope
            | ResolveError::RelativeLabel { .. }
            | ResolveError::ExternalScope { .. }
            | ResolveError::OutsideWorkspace { .. }
            | ResolveError::PathNotFound { .. }
            | ResolveError::NoTargets { .. }
            | ResolveError::NotFileOrDir { .. }
            | ResolveError::NotAPackage { .. }
            | ResolveError::UnsupportedName { .. }
            | ResolveError::ChooseRunnable { .. }
            | ResolveError::DeployCount { .. }
            | ResolveError::DeployScope { .. }
            | ResolveError::AllExcluded { .. } => (CODE_INVALID_SCOPE, pre_exec_code()),
            ResolveError::QueryFailed {
                failure: QueryFailure::DiskFull { status, .. },
                ..
            } => (CODE_DISK_FULL, *status),
            ResolveError::QueryFailed { .. } => (CODE_QUERY_FAILED, pre_exec_code()),
            ResolveError::NoOwner { .. } => (CODE_NO_OWNER, pre_exec_code()),
            ResolveError::NoTests { .. } => (CODE_NO_TESTS, operational_code()),
            ResolveError::NoRunnable { .. } => (ErrorCode::NoRunnable.name(), operational_code()),
            ResolveError::AmbiguousRunnable { .. } => {
                (ErrorCode::AmbiguousRunnable.name(), operational_code())
            }
            ResolveError::NotDeployable { .. } => (CODE_NOT_DEPLOYABLE, pre_exec_code()),
            ResolveError::Config { .. } => (CODE_INVALID_CONFIG, pre_exec_code()),
        };
        let mut failure = Self::new(code, &error.to_string(), exit);
        failure.phase = Some("resolve");
        match error {
            ResolveError::QueryFailed {
                failure: QueryFailure::Exit { status, excerpt },
                ..
            } => {
                failure.status = *status;
                failure.excerpt = excerpt.clone().map(Box::new);
                if let Some(hint) = excerpt
                    .as_ref()
                    .and_then(|kept| bazel_hint::starlark_fail(&kept.text))
                {
                    hint.code.clone_into(&mut failure.code);
                    failure.next = Some(plain_step(&hint.next).to_owned());
                }
            }
            ResolveError::QueryFailed {
                failure:
                    QueryFailure::DiskFull {
                        status, excerpt, ..
                    },
                ..
            } => {
                failure.status = Some(*status);
                failure.excerpt = excerpt.clone().map(Box::new);
            }
            ResolveError::EmptyScope
            | ResolveError::RelativeLabel { .. }
            | ResolveError::ExternalScope { .. }
            | ResolveError::OutsideWorkspace { .. }
            | ResolveError::PathNotFound { .. }
            | ResolveError::NoTargets { .. }
            | ResolveError::NotFileOrDir { .. }
            | ResolveError::NotAPackage { .. }
            | ResolveError::UnsupportedName { .. }
            | ResolveError::NoOwner { .. }
            | ResolveError::NoTests { .. }
            | ResolveError::NoRunnable { .. }
            | ResolveError::AmbiguousRunnable { .. }
            | ResolveError::ChooseRunnable { .. }
            | ResolveError::DeployCount { .. }
            | ResolveError::DeployScope { .. }
            | ResolveError::NotDeployable { .. }
            | ResolveError::Config { .. }
            | ResolveError::AllExcluded { .. }
            | ResolveError::QueryFailed { .. } => {}
        }
        failure
    }

    fn shows_usage(&self) -> bool {
        self.usage && self.code == CODE_INVALID_ARGUMENTS && self.exit == pre_exec_code()
    }

    #[inline]
    #[must_use]
    pub fn with_next(mut self, next: String) -> Self {
        self.next = Some(next);
        self
    }

    #[inline]
    #[must_use]
    pub const fn without_usage(mut self) -> Self {
        self.usage = false;
        self
    }
}

fn code_hint(code: &str) -> Option<String> {
    bazel_hint::recorded()
        .filter(|hint| hint.code == code)
        .map(|hint| hint.next)
        .or_else(|| guidance::next_action(code).map(str::to_owned))
}

pub(crate) fn code_step(code: &str) -> Option<String> {
    code_hint(code).map(|hint| plain_step(&hint).to_owned())
}

pub(crate) fn plain_step(hint: &str) -> &str {
    hint.strip_prefix("next: ").unwrap_or(hint)
}

fn next_hint(failure: &Failure) -> Option<String> {
    if failure.code == CODE_INVALID_ARGUMENTS {
        return None;
    }
    failure
        .next
        .as_ref()
        .map(|next| format!("next: {next}"))
        .or_else(|| code_hint(&failure.code))
}

fn next_step(failure: &Failure) -> Option<String> {
    next_hint(failure).map(|hint| plain_step(&hint).to_owned())
}

#[inline]
pub fn error_event_of(failure: &Failure) -> Result<serde_json::Value, i32> {
    let cause = failure.cause();
    let next = next_step(failure);
    let facts = FailureFacts {
        cause: cause.name(),
        status: failure.status,
        excerpt: failure.excerpt.as_deref(),
        next: next.as_deref(),
    };
    failure_event(&failure.code, &failure.message, failure.phase, &facts)
        .or_else(|error| {
            failure_event(
                CODE_INVALID_RESULT,
                &error.to_string(),
                failure.phase,
                &FailureFacts {
                    cause: Cause::of(CODE_INVALID_RESULT).name(),
                    status: failure.status,
                    excerpt: None,
                    next: None,
                },
            )
        })
        .map_err(|error| stdout_output_code(&error))
}

#[inline]
pub fn emit_failure_events(out: &mut dyn Write, failure: &Failure) -> Result<(), i32> {
    emit_event(out, &error_event_of(failure)?)?;
    emit_event(
        out,
        &command_finished(
            failure.exit,
            &FinishedCounts {
                results_complete: Some(false),
                ..FinishedCounts::default()
            },
        ),
    )?;
    flush_out(out)
}

#[inline]
pub fn set_usage_command(command: Command) {
    USAGE_COMMAND.set(command).unwrap_or(());
}

fn usage_text() -> String {
    match USAGE_COMMAND.get() {
        Some(command) => command.usage().to_owned(),
        None => help::usage_banner(),
    }
}

#[inline]
pub fn cancel(output: OutputMode, out: &mut dyn Write, err: &mut dyn Write, signo: i32) -> i32 {
    dx_output::write_stderr(
        err,
        format_args!("dx: cancelled: stopped by signal {signo}\n"),
    );
    let exit = interrupted_code(signo);
    if output == OutputMode::Json {
        let failure = Failure::new(
            ErrorCode::Cancelled.name(),
            &format!("stopped by signal {signo}"),
            exit,
        )
        .without_usage();
        if let Err(code) = emit_failure_events(out, &failure) {
            return code;
        }
    }
    exit
}

fn panic_message(info: &PanicHookInfo<'_>) -> String {
    let payload = info.payload();
    let text = payload
        .downcast_ref::<&str>()
        .map(|text| (*text).to_owned())
        .or_else(|| payload.downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "unknown panic".to_owned());
    match info.location() {
        Some(at) => format!("dx panicked at {}:{}: {text}", at.file(), at.line()),
        None => format!("dx panicked: {text}"),
    }
}

fn write_panic_events(out: &mut dyn Write, message: &str) {
    let failure = Failure::new(ErrorCode::InternalError.name(), message, 101).without_usage();
    emit_failure_events(out, &failure).unwrap_or(());
}

#[inline]
pub fn install_panic_events() {
    let previous = panic::take_hook();
    panic::set_hook(Box::new(move |info| {
        if thread::current().name() == Some("main") {
            write_panic_events(&mut io::stdout().lock(), &panic_message(info));
        }
        previous(info);
    }));
}

fn write_panic_hint(err: &mut dyn Write) {
    dx_output::write_stderr(err, format_args!("dx: {}\n", dx_process::BUG_REPORT_HINT));
}

#[inline]
pub fn install_panic_hint() {
    let previous = panic::take_hook();
    panic::set_hook(Box::new(move |info| {
        previous(info);
        write_panic_hint(&mut io::stderr().lock());
    }));
}

#[inline]
pub fn report_failure(
    output: OutputMode,
    out: &mut dyn Write,
    err: &mut dyn Write,
    failure: &Failure,
) -> i32 {
    if let Some(signo) = interrupted() {
        return cancel(output, out, err, signo);
    }
    if failure.code == CODE_INVALID_ARGUMENTS {
        dx_output::write_stderr(err, format_args!("dx: {}\n", failure.message));
    } else {
        dx_output::write_stderr(
            err,
            format_args!("dx: {}: {}\n", failure.code, failure.message),
        );
    }
    if let Some(excerpt) = failure.excerpt.as_ref() {
        for line in excerpt.text.lines() {
            dx_output::write_stderr(err, format_args!("  {line}\n"));
        }
        if excerpt.truncated {
            dx_output::write_stderr(err, format_args!("  (excerpt truncated)\n"));
        }
    }
    if failure.shows_usage() {
        dx_output::write_stderr(err, format_args!("{}\n", usage_text()));
    } else if let Some(next) = next_hint(failure) {
        dx_output::write_stderr(err, format_args!("{next}\n"));
    }
    if output == OutputMode::Json
        && let Err(exit) = emit_failure_events(out, failure)
    {
        return exit;
    }
    failure.exit
}

#[inline]
pub fn report_next(err: &mut dyn Write, code: &str) {
    if let Some(next) = guidance::next_action(code) {
        dx_output::write_stderr(err, format_args!("{next}\n"));
    }
}

#[inline]
pub fn report_problems(err: &mut dyn Write, code: ErrorCode, problems: &[String]) {
    for problem in problems {
        dx_output::write_stderr(err, format_args!("dx: {}: {problem}\n", code.name()));
    }
    if !problems.is_empty() {
        report_next(err, code.name());
    }
}

#[cfg(test)]
mod tests {
    use crate::common;
    use core::str;
    use std::path::PathBuf;

    use super::*;
    use dx_process::broken_pipe_code;

    struct BrokenPipe;

    impl Write for BrokenPipe {
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }

        fn write(&mut self, _buf: &[u8]) -> io::Result<usize> {
            Err(io::Error::from(io::ErrorKind::BrokenPipe))
        }
    }

    #[test]
    fn the_panic_hint_names_the_bug_template_and_dx_version() {
        let mut err = Vec::new();
        write_panic_hint(&mut err);
        let text = String::from_utf8(err).unwrap();
        assert!(text.contains("issues/new?template=bug_report.md"));
        assert!(text.contains("dx version"));
    }

    #[test]
    fn a_reported_code_carries_its_cause_and_next_step_in_text_and_json() {
        for &code in ErrorCode::ALL {
            let failure = Failure::new(code.name(), "x", 1);
            let event = error_event_of(&failure).unwrap();
            assert_eq!(event["code"], code.name());
            assert_eq!(event["cause"], code.cause().name());
            let (mut out, mut err) = (Vec::new(), Vec::new());
            assert_eq!(
                report_failure(
                    OutputMode::Text { quiet: false },
                    &mut out,
                    &mut err,
                    &failure
                ),
                1i32
            );
            let text = String::from_utf8(err).unwrap();
            if code == ErrorCode::InvalidArguments {
                assert_eq!(text, "dx: x\n");
                assert!(event.get("next").is_none(), "{event}");
                continue;
            }
            assert_eq!(text, format!("dx: {}: x\n{}\n", code.name(), code.next()));
            assert_eq!(
                event["next"].as_str().map(|next| format!("next: {next}")),
                Some(code.next().to_owned())
            );
        }
        let plain = Failure::new("no_such_code", "x", 1);
        assert!(error_event_of(&plain).unwrap().get("next").is_none());
    }

    #[test]
    fn cancel_names_the_signal_and_closes_the_json_stream() {
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let code = cancel(OutputMode::Json, &mut out, &mut err, 15);
        assert_eq!(
            String::from_utf8(err).unwrap(),
            "dx: cancelled: stopped by signal 15\n"
        );
        assert_eq!(code, 128i32 + 15i32);
        let events = String::from_utf8(out).unwrap();
        let kinds: Vec<_> = events
            .lines()
            .map(|line| serde_json::from_str::<serde_json::Value>(line).unwrap())
            .collect();
        assert_eq!(kinds[0]["event"], "error");
        assert_eq!(kinds[0]["code"], "cancelled");
        assert_eq!(kinds[1]["event"], "command_finished");
        assert_eq!(kinds[1]["exit_code"], 143i32);
    }

    #[test]
    fn cancel_in_text_mode_writes_nothing_to_stdout() {
        let (mut out, mut err) = (Vec::new(), Vec::new());
        assert_eq!(
            cancel(OutputMode::Text { quiet: false }, &mut out, &mut err, 2),
            130i32
        );
        assert!(out.is_empty(), "{out:?}");
    }

    #[test]
    fn a_panic_writes_internal_error_and_exit_101() {
        let mut out = Vec::new();
        write_panic_events(&mut out, "dx panicked at x.rs:1: boom");
        let lines: Vec<serde_json::Value> = String::from_utf8(out)
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        assert_eq!(lines[0]["event"], "error");
        assert_eq!(lines[0]["code"], "internal_error");
        assert_eq!(lines[1]["event"], "command_finished");
        assert_eq!(lines[1]["exit_code"], 101i32);
    }

    #[test]
    fn a_refusal_prints_one_line_and_no_usage() {
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let exit = common::refusal(
            OutputMode::Text { quiet: false },
            &mut out,
            &mut err,
            "leased",
        );
        assert_eq!(exit, pre_exec_code());
        assert_eq!(String::from_utf8(err).expect("utf8"), "dx: leased\n");
    }

    #[test]
    fn a_scope_failure_prints_no_usage() {
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let failure = Failure::new(CODE_INVALID_SCOPE, "bad scope", pre_exec_code());
        let _unused1 = report_failure(
            OutputMode::Text { quiet: false },
            &mut out,
            &mut err,
            &failure,
        );
        let text = String::from_utf8(err).expect("utf8");
        assert!(!text.contains("usage:"), "{text}");
        assert!(text.contains("invalid_scope"), "{text}");
    }

    fn events(out: &[u8]) -> Vec<serde_json::Value> {
        str::from_utf8(out)
            .expect("utf8")
            .lines()
            .map(|line| serde_json::from_str(line).expect("NDJSON"))
            .collect()
    }

    #[test]
    fn an_unbuildable_failure_writes_one_invalid_result_and_one_finished() {
        let mut out = Vec::new();
        let failure = Failure::new(CODE_INVALID_SCOPE, "", pre_exec_code());
        assert_eq!(emit_failure_events(&mut out, &failure), Ok(()));
        let written = events(&out);
        assert_eq!(written.len(), 2, "{written:?}");
        assert_eq!(written[0]["event"], "error");
        assert_eq!(written[0]["code"], CODE_INVALID_RESULT);
        assert_eq!(written[1]["event"], "command_finished");
        assert_eq!(written[1]["exit_code"], pre_exec_code());
    }

    fn query_error(failure: QueryFailure) -> ResolveError {
        ResolveError::QueryFailed {
            label: "owners".to_owned(),
            failure,
        }
    }

    #[test]
    fn disk_full_from_a_query_has_host_cause_and_exit_36() {
        let error = query_error(QueryFailure::DiskFull {
            status: 36i32,
            path: PathBuf::from("/ob"),
            free: 1 << 20i32,
            excerpt: None,
        });
        let failure = Failure::resolve(&error);
        assert_eq!(failure.code, CODE_DISK_FULL);
        assert_eq!(failure.exit, 36i32);
        assert_eq!(failure.status, Some(36i32));
        assert_eq!(failure.phase, Some("resolve"));
        assert_eq!(failure.cause().name(), "host");
    }

    #[test]
    fn resolve_failures_keep_the_query_cause_status_and_excerpt() {
        let excerpt = Excerpt {
            text: "ERROR: no such package".to_owned(),
            truncated: true,
        };
        let failure = Failure::resolve(&query_error(QueryFailure::Exit {
            status: Some(7i32),
            excerpt: Some(excerpt.clone()),
        }));
        assert_eq!(failure.code, "query_failed");
        assert_eq!(failure.status, Some(7i32));
        assert_eq!(failure.excerpt.as_deref(), Some(&excerpt));
        assert_eq!(failure.exit, pre_exec_code());
        let launch = Failure::resolve(&query_error(QueryFailure::Launch {
            detail: "not found".to_owned(),
        }));
        assert_eq!(launch.code, "query_launch_failed");
        assert_eq!(launch.status, None);
        assert_eq!(launch.exit, operational_code());
        let scope = Failure::resolve(&ResolveError::PathNotFound {
            scope: "x.py".to_owned(),
        });
        assert_eq!(scope.code, "invalid_scope");
        assert_eq!(scope.cause(), Cause::Input);
        assert_eq!(scope.exit, pre_exec_code());
    }

    #[test]
    fn a_query_that_a_macro_stops_names_the_macro_call() {
        let excerpt = Excerpt {
            text: "ERROR: Traceback (most recent call last):\n\tFile \"/w/a/BUILD.bazel\", line 7, column 8, in <toplevel>\n\t\tdx_app(name = \"app\")\n\tFile \"/w/defs.bzl\", line 5, column 13, in dx_app\n\t\tfail(\"set `main`\")\nError: set `main`".to_owned(),
            truncated: false,
        };
        let failure = Failure::resolve(&query_error(QueryFailure::Exit {
            status: Some(7i32),
            excerpt: Some(excerpt.clone()),
        }));
        assert_eq!(failure.code, "starlark_fail");
        assert_eq!(failure.excerpt.as_deref(), Some(&excerpt));
        assert_eq!(failure.exit, pre_exec_code());
        let event = error_event_of(&failure).expect("event");
        let next = event["next"].as_str().expect("next");
        assert!(next.contains("/w/a/BUILD.bazel:7:8"), "{next}");
        assert!(!next.starts_with("next: "), "{next}");
    }

    #[test]
    fn resolve_failures_split_operational_from_scope_exits() {
        let operational = operational_code();
        let usage = pre_exec_code();
        assert_ne!(operational, usage);
        for (error, code, exit) in [
            (ResolveError::EmptyScope, "invalid_scope", usage),
            (
                ResolveError::PathNotFound {
                    scope: "x".to_owned(),
                },
                "invalid_scope",
                usage,
            ),
            (
                ResolveError::NoOwner {
                    files: vec!["a".to_owned()],
                    labels: vec![],
                },
                "no_owner",
                usage,
            ),
            (
                ResolveError::NoTests {
                    owners: vec!["//a:lib".to_owned()],
                },
                "no_tests",
                operational,
            ),
            (
                ResolveError::NoRunnable {
                    scopes: vec!["a".to_owned()],
                },
                "no_runnable",
                operational,
            ),
            (
                ResolveError::AmbiguousRunnable {
                    candidates: vec!["//a:one".to_owned(), "//a:two".to_owned()],
                },
                "ambiguous_runnable",
                operational,
            ),
            (
                query_error(QueryFailure::Launch {
                    detail: "x".to_owned(),
                }),
                "query_launch_failed",
                operational,
            ),
            (
                query_error(QueryFailure::Exit {
                    status: Some(1i32),
                    excerpt: None,
                }),
                "query_failed",
                usage,
            ),
        ] {
            let failure = Failure::resolve(&error);
            assert_eq!(
                (failure.code.as_str(), failure.exit),
                (code, exit),
                "{error}"
            );
        }
    }

    #[test]
    fn json_failures_emit_the_error_then_the_terminal_event() {
        let failure = Failure::resolve(&query_error(QueryFailure::Exit {
            status: Some(7i32),
            excerpt: Some(Excerpt {
                text: "Loading: 1 package\nERROR: boom".to_owned(),
                truncated: false,
            }),
        }));
        let mut out = Vec::new();
        let mut err = Vec::new();
        let code = report_failure(OutputMode::Json, &mut out, &mut err, &failure);
        assert_eq!(code, 2i32);
        let events = events(&out);
        assert_eq!(events.len(), 2);
        assert_eq!(events[0]["event"], "error");
        assert_eq!(events[0]["code"], "query_failed");
        assert_eq!(events[0]["cause"], "query");
        assert_eq!(events[0]["status"], 7u64);
        assert_eq!(events[0]["phase"], "resolve");
        assert_eq!(events[0]["excerpt"], "Loading: 1 package\nERROR: boom");
        assert_eq!(events[0]["truncated"], false);
        assert_eq!(events[1]["event"], "command_finished");
        assert_eq!(events[1]["exit_code"], 2i32);
        assert_eq!(events[1]["results_complete"], false);
        let err = String::from_utf8(err).expect("utf8");
        assert!(
            err.starts_with("dx: query_failed: query owners failed: Bazel exited 7\n  Loading: 1 package\n  ERROR: boom\n"),
            "{err}"
        );
        assert!(!err.contains("usage:"), "{err}");
    }

    #[test]
    fn scope_failures_show_one_line_and_text_mode_keeps_stdout_empty() {
        let mut out = Vec::new();
        let mut err = Vec::new();
        let failure = Failure::new("invalid_scope", "unknown path", pre_exec_code());
        let code = report_failure(
            OutputMode::Text { quiet: false },
            &mut out,
            &mut err,
            &failure,
        );
        assert_eq!(code, 2i32);
        assert!(out.is_empty(), "{out:?}");
        let err = String::from_utf8(err).expect("utf8");
        assert!(
            err.starts_with("dx: invalid_scope: unknown path\n"),
            "{err}"
        );
        assert!(err.contains("\nnext: "), "{err}");
    }

    #[test]
    fn a_truncated_excerpt_is_marked_on_stderr() {
        let mut failure = Failure::new("query_failed", "query failed", pre_exec_code());
        failure.excerpt = Some(Box::new(Excerpt {
            text: "ERROR: tail".to_owned(),
            truncated: true,
        }));
        let mut err = Vec::new();
        let _unused2 = report_failure(
            OutputMode::Text { quiet: true },
            &mut Vec::new(),
            &mut err,
            &failure,
        );
        assert!(String::from_utf8(err)
            .expect("utf8")
            .ends_with(
            "  ERROR: tail\n  (excerpt truncated)\nnext: check the scope in the query error above and run the command again.\n"
        ));
    }

    #[test]
    fn a_closed_stdout_ends_the_failure_with_the_broken_pipe_exit() {
        let failure = Failure::new("collection_failed", "boom", operational_code());
        let code = report_failure(OutputMode::Json, &mut BrokenPipe, &mut Vec::new(), &failure);
        assert_eq!(code, broken_pipe_code());
    }
}
