use super::{
    ActionCounts, ArtifactReader, BTreeMap, Foreign, Invocation, JunitCase, JunitMessage,
    NoticeEvent, OutputLocations, OutputMode, Path, PlannedReport, QueryRunner, ReportError,
    TestCase, TestEvents, TestOutcome, TestResultFile, TestResultRecord, WorkflowVerb, Write,
    emit_built, notice_event, parse_test_xml, test_result_record,
};
use core::fmt::Write as _;
use dx_error::notice::NoticeCode;
use dx_source_stamp::par_map;
use std::fs::File;
use std::io;
use std::io::{Read as _, Seek as _, SeekFrom};

pub(super) const BAZEL_TESTS_FAILED: i32 = 3;

pub const CASE_EVENT_LIMIT: usize = 1000;

pub const CASE_MESSAGE_LIMIT: usize = 4096;

pub(super) const LOG_TAIL_LINES: usize = 40;

pub(super) const LOG_TAIL_BYTES: usize = 8192;

pub(super) const FILTERED_LABELS_SHOWN: usize = 3;

#[derive(Debug, Clone, Copy)]
pub(super) struct CappedArtifacts {
    pub(super) limit: u64,
}

pub(super) const REPORT_ARTIFACTS: CappedArtifacts = CappedArtifacts { limit: 256 << 20 };

impl ArtifactReader for CappedArtifacts {
    #[inline]
    fn read_artifact(&self, path: &Path) -> io::Result<Vec<u8>> {
        let file = File::open(path)?;
        let over = |size: u64| {
            io::Error::other(format!(
                "{size} bytes is over the {} byte limit for a test report artifact",
                self.limit
            ))
        };
        let size = file.metadata()?.len();
        if size > self.limit {
            return Err(over(size));
        }
        let mut bytes = Vec::new();
        let count = file
            .take(self.limit.saturating_add(1))
            .read_to_end(&mut bytes)?;
        let read = u64::try_from(count).unwrap_or(u64::MAX);
        if read > self.limit {
            return Err(over(read));
        }
        Ok(bytes)
    }
}

pub struct TestReportsRequest<'input> {
    pub actions: Option<ActionCounts>,
    pub bazel_code: i32,
    pub bep: &'input Path,
    pub err: &'input mut dyn Write,
    pub excluded: &'input [String],
    pub failure_reports: &'input [PlannedReport],
    pub invocation: &'input Invocation,
    pub joined: Option<&'input Foreign>,
    pub out: &'input mut dyn Write,
    pub planned_reports: &'input [PlannedReport],
    pub query_runner: &'input dyn QueryRunner,
    pub results_complete: &'input mut bool,
    pub results_reports: &'input [PlannedReport],
    pub run_id: &'input str,
    pub stdout_report: bool,
    pub streamed: &'input super::Streamed,
    pub targets: &'input [String],
    pub verb: WorkflowVerb,
    pub whole_repo: bool,
    pub workspace: &'input Path,
}

impl std::fmt::Debug for TestReportsRequest<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TestReportsRequest")
            .field("actions", &self.actions)
            .field("bazel_code", &self.bazel_code)
            .field("bep", &self.bep)
            .field("excluded", &self.excluded)
            .field("failure_reports", &self.failure_reports)
            .field("invocation", &self.invocation)
            .field("joined", &self.joined)
            .field("planned_reports", &self.planned_reports)
            .field("results_complete", &self.results_complete)
            .field("results_reports", &self.results_reports)
            .field("run_id", &self.run_id)
            .field("stdout_report", &self.stdout_report)
            .field("streamed", &self.streamed)
            .field("targets", &self.targets)
            .field("verb", &self.verb)
            .field("whole_repo", &self.whole_repo)
            .field("workspace", &self.workspace)
            .finish_non_exhaustive()
    }
}

#[derive(Default)]
pub(super) struct Evidence {
    pub(super) count: usize,
    pub(super) first: String,
    pub(super) follow_on: usize,
}

impl Evidence {
    pub(super) const fn all_follow_on(&self) -> bool {
        self.count == self.follow_on
    }

    pub(super) fn record_follow_on(&mut self, problem: String) {
        self.follow_on += 1;
        self.record(problem);
    }

    pub(super) fn record(&mut self, problem: String) {
        self.count += 1;
        if self.first.is_empty() {
            self.first = problem;
        }
    }
}

pub(super) type Summaries<'input> = BTreeMap<(&'input str, Option<&'input str>), &'input str>;

pub(super) fn stable_exec_path(exec_path: &Path) -> String {
    let text = dx_path::posix(exec_path);
    if let Some((_, rest)) = text.split_once("/bazel-testlogs/") {
        return rest.to_owned();
    }
    if let Some((_, rest)) = text.split_once("/testlogs/") {
        return rest.to_owned();
    }
    if let Some((_, rest)) = text.split_once("/bazel-out/") {
        return match rest.split_once("/bin/") {
            Some((_, path)) => path.to_owned(),
            None => rest.to_owned(),
        };
    }
    if let Some((_, rest)) = text.split_once("/bin/") {
        return rest.to_owned();
    }
    exec_path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or(text)
}

pub(super) fn is_failed(outcome: &str) -> bool {
    matches!(outcome, "failed" | "timeout")
}

pub(super) fn unusable_detail(count: usize, first: &str) -> String {
    if count > 1 {
        format!("{count} missing or invalid results: {first}")
    } else {
        first.to_owned()
    }
}

pub(super) fn is_coverage_output(name: &str) -> bool {
    name == "coverage.dat" || name == "test.lcov"
}

pub(super) fn is_coverage_file(file: &TestResultFile) -> bool {
    is_coverage_output(&file.name)
}

pub(super) type CoverageKey<'input> = (&'input str, Option<&'input str>, u32, u32, &'input str);

pub(super) fn coverage_key<'input>(
    result: &'input TestResultRecord,
    file: &'input TestResultFile,
) -> CoverageKey<'input> {
    (
        result.label.as_str(),
        result.configuration.as_deref(),
        result.run,
        result.shard,
        file.name.as_str(),
    )
}

pub(super) fn final_coverage_attempts(
    results: &[TestResultRecord],
) -> BTreeMap<CoverageKey<'_>, u32> {
    let mut finals = BTreeMap::new();
    for result in results {
        for file in &result.files {
            if !is_coverage_output(&file.name) {
                continue;
            }
            let seen = finals.entry(coverage_key(result, file)).or_insert(0);
            *seen = (*seen).max(result.attempt);
        }
    }
    finals
}

pub(super) fn mark_superseded_attempts(reported: &mut [TestOutcome]) {
    let mut latest: BTreeMap<(String, Option<String>, u32, u32), u32> = BTreeMap::new();
    for outcome in reported.iter() {
        if let (Some(run), Some(shard), Some(attempt)) =
            (outcome.run, outcome.shard, outcome.attempt)
        {
            let key = (
                outcome.target.clone(),
                outcome.configuration.clone(),
                run,
                shard,
            );
            let seen = latest.entry(key).or_insert(attempt);
            *seen = (*seen).max(attempt);
        }
    }
    for outcome in reported.iter_mut() {
        if let (Some(run), Some(shard), Some(attempt)) =
            (outcome.run, outcome.shard, outcome.attempt)
        {
            let key = (
                outcome.target.clone(),
                outcome.configuration.clone(),
                run,
                shard,
            );
            outcome.superseded = latest.get(&key).is_some_and(|last| attempt < *last);
        }
    }
}

#[inline]
pub fn output_locations(
    invocation: &Invocation,
    workspace: &Path,
    verb: WorkflowVerb,
    query_runner: &dyn QueryRunner,
) -> OutputLocations {
    let mut locations = OutputLocations::new(workspace);
    let mut argv = dx_process::settingless_argv(
        dx_process::SettinglessVerb::Info,
        &invocation.bazel_startup_options,
    );
    if verb != WorkflowVerb::Coverage {
        argv.push(invocation.build_mode().config_flag());
    }
    argv.extend(invocation.raw_bazel_options().iter().cloned());
    argv.push("bazel-testlogs".to_owned());
    argv.push("execution_root".to_owned());
    argv.push("output_path".to_owned());
    if let Ok(result) = query_runner.run_info(&argv, workspace)
        && result.code == Some(0i32)
    {
        locations.apply_bazel_info(&result.stdout);
    }
    locations
}

pub(super) fn status_outcome(status: Option<&str>) -> String {
    match status {
        None => "unknown".to_owned(),
        Some("PASSED") => "passed".to_owned(),
        Some("FLAKY") => "passed_after_retry".to_owned(),
        Some(other) => other.to_lowercase(),
    }
}

pub(super) fn result_outcome(status: Option<&str>, summary: Option<&str>) -> String {
    if status == Some("PASSED") && summary == Some("FLAKY") {
        return "passed_after_retry".to_owned();
    }
    status_outcome(status)
}

pub(super) fn summary_statuses(events: &TestEvents) -> BTreeMap<(&str, Option<&str>), &str> {
    let mut statuses = BTreeMap::new();
    for summary in &events.summaries {
        if let Some(status) = summary.overall_status.as_deref() {
            let _unused = statuses.insert(
                (summary.label.as_str(), summary.configuration.as_deref()),
                status,
            );
        }
    }
    statuses
}

pub(super) fn result_where(label: &str, name: &str, run: u32, shard: u32, attempt: u32) -> String {
    format!("{name} for {label} (run {run}, shard {shard}, attempt {attempt})")
}

pub(super) fn log_tail(bytes: &[u8]) -> Option<String> {
    dx_bep::log_tail(bytes, LOG_TAIL_LINES, LOG_TAIL_BYTES)
}

pub(super) fn tally_cases(
    outcome: &mut TestOutcome,
    cases: &[JunitCase],
    cases_seen: &mut Vec<TestCase>,
) {
    outcome.cases_total = Some(outcome.cases_total.unwrap_or(0) + cases.len() as u64);
    for case in cases {
        if case.failure.is_some() {
            outcome.cases_failed = Some(outcome.cases_failed.unwrap_or(0) + 1);
        }
        if case.error.is_some() {
            outcome.cases_error = Some(outcome.cases_error.unwrap_or(0) + 1);
        }
        if case.skipped.is_some() {
            outcome.cases_skipped = Some(outcome.cases_skipped.unwrap_or(0) + 1);
        }
        if cases_seen.len() < CASE_EVENT_LIMIT || case.failure.is_some() || case.error.is_some() {
            cases_seen.push(test_case(case));
        } else {
            outcome.cases_omitted += 1;
        }
    }
}

pub(super) fn read_log_tail(path: &Path) -> Option<String> {
    let mut file = File::open(path).ok()?;
    let window = u64::try_from(LOG_TAIL_BYTES).ok()?.saturating_mul(2);
    let size = file.metadata().ok()?.len();
    let _start = file
        .seek(SeekFrom::Start(size.saturating_sub(window)))
        .ok()?;
    let mut bytes = Vec::new();
    let _read = file.take(window).read_to_end(&mut bytes).ok()?;
    log_tail(&bytes)
}

pub(super) fn attach_log(outcome: &mut TestOutcome, result: &TestResultRecord) {
    if outcome.outcome == "passed" {
        return;
    }
    if let Some(log) = result.files.iter().find(|file| file.name == "test.log") {
        outcome.log_path = Some(log.exec_path.to_string_lossy().into_owned());
        outcome.log_tail = read_log_tail(&log.exec_path);
    }
    if let Some(zip) = result
        .files
        .iter()
        .find(|file| file.name.ends_with("outputs.zip"))
    {
        outcome.outputs_path = Some(zip.exec_path.to_string_lossy().into_owned());
    }
}

pub(super) const fn case_outcome(case: &JunitCase) -> &'static str {
    if case.error.is_some() {
        "error"
    } else if case.failure.is_some() {
        "failed"
    } else if case.skipped.is_some() {
        "skipped"
    } else {
        "passed"
    }
}

pub(super) fn bounded(text: &str, limit: usize) -> (String, bool) {
    if text.len() <= limit {
        return (text.to_owned(), false);
    }
    let end = (0..=limit)
        .rev()
        .find(|end| text.is_char_boundary(*end))
        .unwrap_or_default();
    let (head, _) = text.split_at_checked(end).unwrap_or_default();
    (head.to_owned(), true)
}

pub(super) fn case_message(case: &JunitCase) -> Option<&str> {
    let note: &JunitMessage = case
        .error
        .as_ref()
        .or(case.failure.as_ref())
        .or(case.skipped.as_ref())?;
    let text = note
        .message
        .as_deref()
        .filter(|message| !message.is_empty())
        .unwrap_or(&note.text);
    (!text.is_empty()).then_some(text)
}

pub(super) fn text_location(text: &str) -> Option<(String, u64)> {
    text.split(|ch: char| {
        ch.is_whitespace() || matches!(ch, '(' | ')' | '"' | '\'' | ',' | '<' | '>')
    })
    .find_map(|token| {
        let mut parts = token.split(':');
        let path = parts.next()?;
        let line: u64 = parts.next()?.parse().ok()?;
        let relative = !path.starts_with('/') && !path.starts_with('\\');
        let named = path
            .rsplit('/')
            .next()
            .is_some_and(|name| name.contains('.'));
        (relative && named && line > 0).then(|| (path.to_owned(), line))
    })
}

pub(super) fn case_location(case: &JunitCase) -> (Option<String>, Option<u64>) {
    if case.file.is_some() {
        return (case.file.clone(), case.line);
    }
    let note = case.error.as_ref().or(case.failure.as_ref());
    let found = note.and_then(|note| {
        note.message
            .as_deref()
            .and_then(text_location)
            .or_else(|| text_location(&note.text))
    });
    match found {
        Some((file, line)) => (Some(file), Some(line)),
        None => (None, None),
    }
}

pub(super) fn test_case(case: &JunitCase) -> TestCase {
    let message = case_message(case).map(|text| bounded(text, CASE_MESSAGE_LIMIT).0);
    let (file, line) = case_location(case);
    TestCase {
        classname: case.classname.clone(),
        name: case.name.clone(),
        outcome: case_outcome(case).to_owned(),
        message,
        file,
        line,
    }
}

pub(super) fn summary_outcome(status: Option<&str>) -> String {
    match status {
        Some("FAILED_TO_BUILD") => "failed_to_build".to_owned(),
        other => status_outcome(other),
    }
}

pub(super) fn account_stream(
    events: &TestEvents,
    evidence: &mut Evidence,
    reported: &mut Vec<TestOutcome>,
) {
    for gap in &events.gaps {
        if gap.is_follow_on() {
            evidence.record_follow_on(gap.describe());
        } else {
            evidence.record(gap.describe());
        }
        if gap.kind != "testResult" {
            continue;
        }
        let Some(label) = gap.label.clone() else {
            continue;
        };
        reported.push(TestOutcome {
            target: label,
            configuration: gap.configuration.clone(),
            outcome: gap.outcome().to_owned(),
            run: gap.run,
            shard: gap.shard,
            attempt: gap.attempt,
            artifacts_missing: 1,
            ..TestOutcome::default()
        });
    }
    for summary in &events.summaries {
        let has_result = events.results.iter().any(|result| {
            result.label == summary.label && result.configuration == summary.configuration
        });
        let has_gap = events.gaps.iter().any(|gap| {
            gap.kind == "testResult" && gap.label.as_deref() == Some(summary.label.as_str())
        });
        if has_result || has_gap {
            continue;
        }
        let status = summary.overall_status.as_deref();
        let problem = format!(
            "no test result was reported for {} (summary {})",
            summary.label,
            status.unwrap_or("unknown")
        );
        if status == Some("FAILED_TO_BUILD") {
            evidence.record_follow_on(problem);
        } else {
            evidence.record(problem);
        }
        reported.push(TestOutcome {
            target: summary.label.clone(),
            configuration: summary.configuration.clone(),
            outcome: summary_outcome(status),
            bazel_status: summary.overall_status.clone(),
            ..TestOutcome::default()
        });
    }
    for target in &events.unbuilt {
        let summarized = events
            .summaries
            .iter()
            .any(|summary| summary.label == target.label);
        let has_result = events
            .results
            .iter()
            .any(|result| result.label == target.label);
        if summarized || has_result {
            continue;
        }
        evidence.record_follow_on(format!("{} failed to build", target.label));
        reported.push(TestOutcome {
            target: target.label.clone(),
            configuration: target.configuration.clone(),
            outcome: "failed_to_build".to_owned(),
            ..TestOutcome::default()
        });
    }
    for gap in &events.skipped {
        let Some(label) = gap.label.clone() else {
            continue;
        };
        reported.push(TestOutcome {
            target: label,
            configuration: gap.configuration.clone(),
            outcome: gap.outcome().to_owned(),
            evidence_complete: true,
            ..TestOutcome::default()
        });
    }
    for target in &events.filtered {
        reported.push(TestOutcome {
            target: target.label.clone(),
            configuration: target.configuration.clone(),
            outcome: "filtered".to_owned(),
            evidence_complete: true,
            ..TestOutcome::default()
        });
    }
    if !events.ended {
        evidence.record("build events ended before Bazel's last event".to_owned());
    }
}

pub(super) fn filtered_notice(
    output: OutputMode,
    out: &mut dyn Write,
    err: &mut dyn Write,
    filtered: &[dx_bep::UnbuiltTest],
) -> Result<(), i32> {
    if filtered.is_empty() {
        return Ok(());
    }
    let labels: Vec<&str> = filtered
        .iter()
        .take(FILTERED_LABELS_SHOWN)
        .map(|target| target.label.as_str())
        .collect();
    let more = filtered.len().saturating_sub(labels.len());
    let mut message = format!(
        "{} {} did not run: a test filter removed {}",
        filtered.len(),
        if filtered.len() == 1 { "test" } else { "tests" },
        labels.join(", ")
    );
    if more > 0 {
        write!(message, " and {more} more").unwrap_or_default();
    }
    match output {
        OutputMode::Json => {
            emit_built(
                out,
                notice_event(&NoticeEvent::info(NoticeCode::TestsFiltered, message)),
            )?;
        }
        OutputMode::Text { quiet: _quiet } => {
            dx_output::write_stderr(err, format_args!("dx: tests_filtered: {message}\n"));
        }
        OutputMode::Diff => {}
    }
    Ok(())
}

pub(super) fn results_document(
    reported: &[TestOutcome],
    complete: bool,
    bazel_code: i32,
    run_id: &str,
) -> Result<String, dx_output::OutputError> {
    let results = par_map(reported, test_result_record)
        .into_iter()
        .collect::<Result<Vec<_>, _>>()?;
    let document = serde_json::json!({
        "record_version": 2i32,
        "run_id": run_id,
        "exit_code": bazel_code,
        "complete": complete,
        "results": results,
    });
    Ok(serde_json::to_string_pretty(&document).unwrap_or_default())
}

pub(super) fn outcome_for(result: &TestResultRecord, summaries: &Summaries<'_>) -> TestOutcome {
    let summary = summaries
        .get(&(result.label.as_str(), result.configuration.as_deref()))
        .copied();
    TestOutcome {
        target: result.label.clone(),
        configuration: result.configuration.clone(),
        outcome: result_outcome(result.status.as_deref(), summary),
        bazel_status: result.status.clone(),
        cached: result.cached,
        run: Some(result.run),
        shard: Some(result.shard),
        attempt: Some(result.attempt),
        duration_millis: result.duration_millis,
        size: result.size.clone(),
        timeout_seconds: result.timeout_seconds,
        ..TestOutcome::default()
    }
}

pub(super) fn read_or_record<T>(
    read: io::Result<T>,
    file: &TestResultFile,
    where_: &str,
    outcome: &mut TestOutcome,
    evidence: &mut Evidence,
) -> Option<T> {
    match read {
        Ok(read) => Some(read),
        Err(error) => {
            outcome.artifacts_missing += 1;
            evidence.record(format!(
                "unreadable {where_} at {}: {error}",
                stable_exec_path(&file.exec_path)
            ));
            None
        }
    }
}

fn cut_short(result: &TestResultRecord, bytes: &[u8]) -> Option<JunitCase> {
    let status = result.status.as_deref()?;
    if !matches!(status, "FAILED" | "TIMEOUT") || !bytes.iter().all(u8::is_ascii_whitespace) {
        return None;
    }
    Some(JunitCase {
        attempt: result.attempt.saturating_sub(1),
        classname: Some(result.label.clone()),
        configuration: None,
        error: Some(JunitMessage {
            message: Some(status.to_lowercase()),
            text: format!("the test ended with {status} before it wrote test.xml"),
        }),
        failure: None,
        file: None,
        line: None,
        name: result.label.clone(),
        run: 0,
        shard: result.shard.saturating_sub(1),
        skipped: None,
        system_err: None,
        system_out: None,
        time: 0.0,
    })
}

pub(super) fn parse_cases(
    result: &TestResultRecord,
    bytes: &[u8],
) -> Result<Vec<JunitCase>, ReportError> {
    let shard = result.shard.saturating_sub(1);
    let attempt = result.attempt.saturating_sub(1);
    let mut cases = match cut_short(result, bytes) {
        Some(case) => vec![case],
        None => parse_test_xml(bytes, shard, attempt)?,
    };
    for case in &mut cases {
        case.run = result.run.saturating_sub(1);
        case.configuration.clone_from(&result.configuration);
    }
    Ok(cases)
}

pub(super) fn evidence_gap(empty: bool, evidence: &Evidence, missing_text: &str) -> Option<String> {
    if empty {
        Some(if evidence.first.is_empty() {
            missing_text.to_owned()
        } else {
            evidence.first.clone()
        })
    } else if evidence.count > 0 {
        Some(unusable_detail(evidence.count, &evidence.first))
    } else {
        None
    }
}
