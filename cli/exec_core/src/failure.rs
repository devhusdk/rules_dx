use crate::bazel_hint;
use crate::common::{
    BAZEL_NO_TESTS, bazel_failure_code, emit_built, emit_event, flush_out, stdout_output_code,
};
use crate::lock_files::LockFilesError;
use crate::lock_scope::LockScopeError;
use dx_adopt::dependency_sets::DependencySetsError;
use dx_error::code::{Cause, ErrorCode};
use dx_error::{EXIT_INFRA, Location};
use dx_output::{
    Excerpt, FailureFacts, FinishedCounts, OutputMode, command_finished, failure_event,
    with_correlation,
};
use dx_plan::args::Command;
use dx_plan::args::help;
use dx_plan::resolve::{QueryFailure, ResolveError, UsedRepositoriesError};
use dx_process::{interrupted_code, operational_code, pre_exec_code};
use dx_process_core::interrupted;
use std::io;
use std::io::Write;
use std::panic;
use std::panic::PanicHookInfo;
use std::sync::OnceLock;
use std::thread;

const BAZEL_QUERY_FAILED: i32 = 7;

static USAGE_COMMAND: OnceLock<Command> = OnceLock::new();

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Failure {
    pub code: ErrorCode,
    pub excerpt: Option<Box<Excerpt>>,
    pub exit: i32,
    pub location: Option<Location>,
    pub message: String,
    pub next: Option<String>,
    pub phase: Option<&'static str>,
    pub status: Option<i32>,
    pub usage: bool,
}

impl Failure {
    #[inline]
    #[must_use]
    pub const fn cause(&self) -> Cause {
        self.code.cause()
    }

    #[inline]
    #[must_use]
    pub fn new(code: ErrorCode, message: &str, exit: i32) -> Self {
        Self {
            code,
            message: message.to_owned(),
            exit,
            status: None,
            excerpt: None,
            location: None,
            next: None,
            phase: None,
            usage: true,
        }
    }

    #[inline]
    #[must_use]
    pub fn dependency_sets(error: &DependencySetsError) -> Self {
        let (code, exit) = match *error {
            DependencySetsError::Read { .. } => (ErrorCode::IoFailed, EXIT_INFRA),
            DependencySetsError::InvalidPackage { .. } => {
                (ErrorCode::InvalidArguments, pre_exec_code())
            }
            DependencySetsError::ConflictingOwnership { .. }
            | DependencySetsError::DuplicateName { .. }
            | DependencySetsError::EscapingPath { .. }
            | DependencySetsError::Hubs { .. }
            | DependencySetsError::InvalidLock { .. }
            | DependencySetsError::InvalidManifest { .. }
            | DependencySetsError::InvalidName { .. }
            | DependencySetsError::InvalidRepository { .. }
            | DependencySetsError::InvalidToml { .. }
            | DependencySetsError::InvalidYaml { .. }
            | DependencySetsError::MissingFile { .. }
            | DependencySetsError::MissingPinnedLock { .. }
            | DependencySetsError::Module { .. }
            | DependencySetsError::NotUtf8 { .. }
            | DependencySetsError::OutsideWorkspace { .. }
            | DependencySetsError::StaleLock { .. }
            | DependencySetsError::UnsupportedCargoHub { .. }
            | DependencySetsError::UnsupportedGoLayout { .. }
            | DependencySetsError::UnsupportedMavenHub { .. }
            | DependencySetsError::UnsupportedNpmLayout { .. }
            | DependencySetsError::UnsupportedSettings { .. } => {
                (ErrorCode::InvalidConfig, pre_exec_code())
            }
        };
        Self::new(code, &error.to_string(), exit).with_location(error.location())
    }

    #[inline]
    #[must_use]
    pub fn lock_scope(error: &LockScopeError) -> Self {
        let cause = match error {
            LockScopeError::Locks { error, scopes } => match error.as_ref() {
                LockFilesError::Graph(UsedRepositoriesError::DownloadNeeded { .. }) => {
                    let mut failure = Self::new(ErrorCode::QueryFailed, "", pre_exec_code());
                    let scope = scopes.join(" ");
                    failure.next = Some(format!("run `dx fetch {scope}`, then try again"));
                    failure
                }
                LockFilesError::Graph(UsedRepositoriesError::NotLoaded { failure, .. }) => {
                    Self::resolve(failure)
                }
                LockFilesError::Graph(UsedRepositoriesError::Query(failure))
                | LockFilesError::Mapping(failure) => Self::resolve(failure),
                LockFilesError::Sets(sets) => Self::dependency_sets(sets),
            },
            LockScopeError::NoTarget { .. } => {
                Self::new(ErrorCode::InvalidScope, "", pre_exec_code())
            }
            LockScopeError::Scope { error, .. } => Self::resolve(error),
        };
        Self {
            message: error.to_string(),
            ..cause
        }
    }

    #[inline]
    #[must_use]
    pub fn invalid_arguments(message: &str) -> Self {
        Self::new(ErrorCode::InvalidArguments, message, pre_exec_code())
    }

    #[inline]
    #[must_use]
    pub fn resolve(error: &ResolveError) -> Self {
        let (code, exit) = match error {
            ResolveError::QueryFailed { failure, .. } => query_outcome(failure),
            ResolveError::EmptyScope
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
            | ResolveError::AllExcluded { .. } => (ErrorCode::InvalidScope, pre_exec_code()),
            ResolveError::NoOwner { .. } => (ErrorCode::NoOwner, pre_exec_code()),
            ResolveError::NoTests { .. } => (ErrorCode::NoTests, BAZEL_NO_TESTS),
            ResolveError::NoRunnable { .. } => (ErrorCode::NoRunnable, pre_exec_code()),
            ResolveError::AmbiguousRunnable { .. } => {
                (ErrorCode::AmbiguousRunnable, pre_exec_code())
            }
            ResolveError::NotDeployable { .. } | ResolveError::Incompatible { .. } => {
                (ErrorCode::NotDeployable, pre_exec_code())
            }
            ResolveError::MissingCheck { .. } | ResolveError::Config(_) => {
                (ErrorCode::InvalidConfig, pre_exec_code())
            }
        };
        let mut failure = Self::new(code, &error.to_string(), exit);
        failure.location = error.location().cloned();
        failure.phase = Some("resolve");
        match error {
            ResolveError::QueryFailed {
                failure:
                    QueryFailure::Exit {
                        status, excerpt, ..
                    },
                ..
            } => {
                failure.status = *status;
                failure.excerpt = excerpt.clone().map(Box::new);
                if let Some(hint) = excerpt
                    .as_ref()
                    .and_then(|kept| bazel_hint::starlark_fail(&kept.text))
                {
                    failure.code = ErrorCode::StarlarkFail;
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
            | ResolveError::Incompatible { .. }
            | ResolveError::MissingCheck { .. }
            | ResolveError::Config(_)
            | ResolveError::AllExcluded { .. }
            | ResolveError::QueryFailed { .. } => {}
        }
        failure
    }

    fn shows_usage(&self) -> bool {
        self.usage && self.code == ErrorCode::InvalidArguments && self.exit == pre_exec_code()
    }

    #[inline]
    #[must_use]
    pub fn with_location(mut self, location: Option<Location>) -> Self {
        self.location = location;
        self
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

const fn query_outcome(failure: &QueryFailure) -> (ErrorCode, i32) {
    match *failure {
        QueryFailure::DiskFull { status, .. } => (ErrorCode::DiskFull, status),
        QueryFailure::Exit {
            status: Some(status),
            ..
        } if status > BAZEL_QUERY_FAILED => (ErrorCode::QueryFailed, status),
        QueryFailure::Exit {
            status: Some(_), ..
        } => (ErrorCode::QueryFailed, pre_exec_code()),
        QueryFailure::Exit { status: None, .. } | QueryFailure::Output { .. } => {
            (ErrorCode::QueryFailed, operational_code())
        }
        QueryFailure::Launch { .. } => (ErrorCode::QueryLaunchFailed, operational_code()),
        QueryFailure::Options { .. } => (ErrorCode::InvalidScope, pre_exec_code()),
        QueryFailure::Prepare { .. } => (ErrorCode::QueryFailed, EXIT_INFRA),
    }
}

fn code_hint(code: ErrorCode) -> String {
    bazel_hint::recorded()
        .filter(|hint| hint.code == code)
        .map_or_else(|| code.next().to_owned(), |hint| hint.next)
}

pub(crate) fn code_step(code: ErrorCode) -> String {
    plain_step(&code_hint(code)).to_owned()
}

pub(crate) fn plain_step(hint: &str) -> &str {
    hint.strip_prefix("next: ").unwrap_or(hint)
}

fn next_hint(failure: &Failure) -> Option<String> {
    if failure.code == ErrorCode::InvalidArguments {
        return None;
    }
    Some(
        failure
            .next
            .as_ref()
            .map_or_else(|| code_hint(failure.code), |next| format!("next: {next}")),
    )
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
        location: failure.location.as_ref(),
        next: next.as_deref(),
    };
    failure_event(failure.code, &failure.message, failure.phase, &facts)
        .or_else(|error| {
            failure_event(
                ErrorCode::InvalidResult,
                &error.to_string(),
                failure.phase,
                &FailureFacts {
                    cause: ErrorCode::InvalidResult.cause().name(),
                    status: failure.status,
                    excerpt: None,
                    location: None,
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

fn cancellation(signo: i32) -> Failure {
    Failure::new(
        ErrorCode::Cancelled,
        &format!("stopped by signal {signo}"),
        interrupted_code(signo),
    )
    .without_usage()
}

#[inline]
#[must_use]
pub fn stopped_bazel() -> Failure {
    interrupted().map_or_else(
        || {
            Failure::new(
                ErrorCode::BazelSignalled,
                "Bazel terminated by signal",
                operational_code(),
            )
        },
        cancellation,
    )
}

#[inline]
pub fn cancel(output: OutputMode, out: &mut dyn Write, err: &mut dyn Write, signo: i32) -> i32 {
    let failure = cancellation(signo);
    dx_output::write_stderr(
        err,
        format_args!("dx: {}: {}\n", failure.code.name(), failure.message),
    );
    if output == OutputMode::Json
        && let Err(code) = emit_failure_events(out, &failure)
    {
        return code;
    }
    failure.exit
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
    let failure = Failure::new(ErrorCode::InternalError, message, 101).without_usage();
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

fn write_explanation(err: &mut dyn Write, code: ErrorCode) {
    dx_output::write_stderr(err, format_args!("{}\n", code.explanation()));
}

fn print_failure(err: &mut dyn Write, failure: &Failure) {
    if failure.code == ErrorCode::InvalidArguments {
        dx_output::write_stderr(err, format_args!("dx: {}\n", failure.message));
    } else {
        dx_output::write_stderr(
            err,
            format_args!("dx: {}: {}\n", failure.code.name(), failure.message),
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
        write_explanation(err, failure.code);
        dx_output::write_stderr(err, format_args!("{next}\n"));
    }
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
    print_failure(err, failure);
    if output == OutputMode::Json
        && let Err(exit) = emit_failure_events(out, failure)
    {
        return exit;
    }
    failure.exit
}

#[inline]
pub fn report_target_failure(
    output: OutputMode,
    out: &mut dyn Write,
    err: &mut dyn Write,
    failure: &Failure,
    correlation: &str,
) -> Result<i32, i32> {
    if let Some(signo) = interrupted() {
        return Err(cancel(output, out, err, signo));
    }
    print_failure(err, failure);
    if output == OutputMode::Json {
        emit_built(
            out,
            error_event_of(failure).map(|event| with_correlation(event, correlation))?,
        )?;
    }
    Ok(failure.exit)
}

#[inline]
pub fn report_next(err: &mut dyn Write, code: ErrorCode) {
    write_explanation(err, code);
    dx_output::write_stderr(err, format_args!("{}\n", code.next()));
}

#[inline]
pub fn report_bazel_next(err: &mut dyn Write, bazel_code: i32) {
    let hint = code_hint(bazel_failure_code(bazel_code));
    dx_output::write_stderr(err, format_args!("{hint}\n"));
}

#[inline]
pub fn report_problem(err: &mut dyn Write, code: ErrorCode, problem: &str) {
    dx_output::write_stderr(err, format_args!("dx: {}: {problem}\n", code.name()));
}

#[inline]
pub fn report_problems(err: &mut dyn Write, code: ErrorCode, problems: &[String]) {
    for problem in problems {
        report_problem(err, code, problem);
    }
    if !problems.is_empty() {
        report_next(err, code);
    }
}

#[cfg(test)]
mod tests {
    use crate::common;
    use core::str;
    use std::path::PathBuf;

    use super::*;
    use dx_adopt::SourceTree;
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
        assert!(text.contains("dx --version"));
    }

    #[test]
    fn a_reported_code_carries_its_cause_and_next_step_in_text_and_json() {
        for &code in ErrorCode::ALL {
            let failure = Failure::new(code, "x", 1);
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
            assert_eq!(
                text,
                format!(
                    "dx: {}: x\n{}\n{}\n",
                    code.name(),
                    code.explanation(),
                    code.next()
                )
            );
            assert_eq!(event["explanation"], code.explanation());
            assert_eq!(
                event["next"].as_str().map(|next| format!("next: {next}")),
                Some(code.next().to_owned())
            );
        }
    }

    #[test]
    fn a_dependency_set_file_dx_cannot_read_is_not_a_config_error() {
        let (detail, rel) = ("d".to_owned(), "MODULE.bazel".to_owned());
        for (error, code, exit) in [
            (
                DependencySetsError::Read {
                    detail: detail.clone(),
                    rel: rel.clone(),
                },
                ErrorCode::IoFailed,
                36i32,
            ),
            (
                DependencySetsError::InvalidToml {
                    detail,
                    line: Some(3),
                    rel,
                },
                ErrorCode::InvalidConfig,
                2i32,
            ),
        ] {
            let failure = Failure::dependency_sets(&error);
            assert_eq!((failure.code, failure.exit), (code, exit), "{error}");
        }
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
        let failure = Failure::new(ErrorCode::InvalidScope, "bad scope", pre_exec_code());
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
        let failure = Failure::new(ErrorCode::InvalidScope, "", pre_exec_code());
        assert_eq!(emit_failure_events(&mut out, &failure), Ok(()));
        let written = events(&out);
        assert_eq!(written.len(), 2, "{written:?}");
        assert_eq!(written[0]["event"], "error");
        assert_eq!(written[0]["code"], ErrorCode::InvalidResult.name());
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
        assert_eq!(failure.code, ErrorCode::DiskFull);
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
            location: None,
        }));
        assert_eq!(failure.code.name(), "query_failed");
        assert_eq!(failure.status, Some(7i32));
        assert_eq!(failure.excerpt.as_deref(), Some(&excerpt));
        assert_eq!(failure.exit, pre_exec_code());
        let launch = Failure::resolve(&query_error(QueryFailure::Launch {
            detail: "not found".to_owned(),
        }));
        assert_eq!(launch.code.name(), "query_launch_failed");
        assert_eq!(launch.status, None);
        assert_eq!(launch.exit, operational_code());
        let scope = Failure::resolve(&ResolveError::PathNotFound {
            scope: "x.py".to_owned(),
        });
        assert_eq!(scope.code.name(), "invalid_scope");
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
            location: Some(Location::new("a/BUILD.bazel").with_line(Some(7))),
        }));
        assert_eq!(failure.code.name(), "starlark_fail");
        assert_eq!(failure.excerpt.as_deref(), Some(&excerpt));
        assert_eq!(failure.exit, pre_exec_code());
        let event = error_event_of(&failure).expect("event");
        let next = event["next"].as_str().expect("next");
        assert!(next.contains("/w/a/BUILD.bazel:7:8"), "{next}");
        assert!(!next.starts_with("next: "), "{next}");
        assert_eq!(event["path"], "a/BUILD.bazel");
        assert_eq!(event["line"], 7u64);
    }

    #[test]
    fn an_unknown_mark_is_named_with_its_line() {
        let scratch = dx_test_scratch::tempdir("dx-failure-place-");
        dx_test_scratch::write(
            scratch.path(),
            "pkg/BUILD.bazel",
            "x()\n\n\n# dx:excluded\n",
        )
        .expect("write");
        let error = dx_plan::resolve::exclude::load(&SourceTree::changing(scratch.path()))
            .expect_err("broken");
        let event = error_event_of(&Failure::resolve(&error)).expect("event");
        assert_eq!(event["code"], "invalid_config");
        assert_eq!(event["path"], "pkg/BUILD.bazel");
        assert_eq!(event["line"], 4u64);
        let unplaced = error_event_of(&Failure::resolve(&ResolveError::EmptyScope)).expect("event");
        assert_eq!((unplaced.get("path"), unplaced.get("line")), (None, None));
    }

    #[test]
    fn resolve_failures_exit_by_who_has_to_act() {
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
                4i32,
            ),
            (
                ResolveError::NoRunnable {
                    scopes: vec!["a".to_owned()],
                },
                "no_runnable",
                usage,
            ),
            (
                ResolveError::AmbiguousRunnable {
                    candidates: vec!["//a:one".to_owned(), "//a:two".to_owned()],
                },
                "ambiguous_runnable",
                usage,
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
                    location: None,
                }),
                "query_failed",
                usage,
            ),
            (
                query_error(QueryFailure::Exit {
                    status: Some(7i32),
                    excerpt: None,
                    location: None,
                }),
                "query_failed",
                usage,
            ),
            (
                query_error(QueryFailure::Exit {
                    status: Some(37i32),
                    excerpt: None,
                    location: None,
                }),
                "query_failed",
                37,
            ),
            (
                query_error(QueryFailure::Exit {
                    status: None,
                    excerpt: None,
                    location: None,
                }),
                "query_failed",
                operational,
            ),
            (
                query_error(QueryFailure::Output {
                    detail: "query output is not UTF-8".to_owned(),
                }),
                "query_failed",
                operational,
            ),
            (
                query_error(QueryFailure::Options {
                    detail: "x".to_owned(),
                }),
                "invalid_scope",
                usage,
            ),
            (
                query_error(QueryFailure::Prepare {
                    detail: "cannot write the query file".to_owned(),
                }),
                "query_failed",
                EXIT_INFRA,
            ),
        ] {
            let failure = Failure::resolve(&error);
            assert_eq!((failure.code.name(), failure.exit), (code, exit), "{error}");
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
            location: None,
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
        assert_eq!(events[0]["exit_code"], 7u64);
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
        let failure = Failure::new(ErrorCode::InvalidScope, "unknown path", pre_exec_code());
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
        let mut failure = Failure::new(ErrorCode::QueryFailed, "query failed", pre_exec_code());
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
        assert!(String::from_utf8(err).expect("utf8").ends_with(&format!(
            "  ERROR: tail\n  (excerpt truncated)\n{}\nnext: check the scope in the query error above and run the command again.\n",
            ErrorCode::QueryFailed.explanation()
        )));
    }

    #[test]
    fn a_closed_stdout_ends_the_failure_with_the_broken_pipe_exit() {
        let failure = Failure::new(ErrorCode::CollectionFailed, "boom", operational_code());
        let code = report_failure(OutputMode::Json, &mut BrokenPipe, &mut Vec::new(), &failure);
        assert_eq!(code, broken_pipe_code());
    }
}
