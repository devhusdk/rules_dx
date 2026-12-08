use alloc::collections::BTreeMap;
use core::cell::LazyCell;
use std::collections::{HashMap, HashSet};
use std::io::BufRead;
use std::path::PathBuf;

use super::proto::build_event::Payload;
use super::proto::build_event_id::{ConfigurationId, Id, TestResultId, TestSummaryId};
use super::proto::file::File as FileKind;
use super::proto::{
    BuildEvent, File, TargetConfigured, TestResult, TestSize, TestStatus, TestSummary,
};
use super::{
    BepError, EventGap, EventLedger, Events, OutputLocations, TestOutputIdentity, count,
    duration_ms, file_uri_to_path, is_bytestream_uri, malformed, missing_test_output,
    prefix_names_repo, testlog_path, testlog_path_under,
};

/// No coverage collector tag.
pub const NO_COVERAGE_COLLECTOR_TAG: &str = "dx-no-coverage-collector";

#[derive(Debug, Clone, PartialEq, Eq)]
/// Test result file.
pub struct TestResultFile {
    /// The exec path.
    pub exec_path: PathBuf,
    /// The name.
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
/// Test result record.
pub struct TestResultRecord {
    /// The attempt.
    pub attempt: u32,
    /// The cached locally.
    pub cached_locally: Option<bool>,
    /// The configuration.
    pub configuration: Option<String>,
    /// The duration millis.
    pub duration_millis: Option<u64>,
    /// The files.
    pub files: Vec<TestResultFile>,
    /// The label.
    pub label: String,
    /// The run.
    pub run: u32,
    /// The shard.
    pub shard: u32,
    /// The status.
    pub status: Option<String>,
    /// The strategy.
    pub strategy: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
/// Test summary record.
pub struct TestSummaryRecord {
    /// The attempt count.
    pub attempt_count: Option<u64>,
    /// The configuration.
    pub configuration: Option<String>,
    /// The label.
    pub label: String,
    /// The overall status.
    pub overall_status: Option<String>,
    /// The run count.
    pub run_count: Option<u64>,
    /// The total num cached.
    pub total_num_cached: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
/// Unbuilt test.
pub struct UnbuiltTest {
    /// The configuration.
    pub configuration: Option<String>,
    /// The label.
    pub label: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
/// Test events.
pub struct TestEvents {
    /// The ended.
    pub ended: bool,
    /// The filtered.
    pub filtered: Vec<UnbuiltTest>,
    /// The gaps.
    pub gaps: Vec<EventGap>,
    /// The no coverage collector.
    pub no_coverage_collector: BTreeMap<String, String>,
    /// The problem.
    pub problem: Option<String>,
    /// The results.
    pub results: Vec<TestResultRecord>,
    /// The skipped.
    pub skipped: Vec<EventGap>,
    /// The summaries.
    pub summaries: Vec<TestSummaryRecord>,
    /// The unbuilt.
    pub unbuilt: Vec<UnbuiltTest>,
}

struct TestIndex {
    attempt: u32,
    run: u32,
    shard: u32,
}

impl TestIndex {
    fn parse(id: &TestResultId, event: u64) -> Result<Self, BepError> {
        Ok(Self {
            attempt: test_index(id.attempt, "attempt", "id.testResult.attempt", event)?,
            run: test_index(id.run, "run", "id.testResult.run", event)?,
            shard: test_index(id.shard, "shard", "id.testResult.shard", event)?,
        })
    }
}

struct PendingFile {
    name: String,
    path_prefix: Vec<String>,
    uri: String,
}

struct PendingResult {
    attempt: u32,
    cached_locally: Option<bool>,
    configuration: Option<String>,
    duration_millis: Option<u64>,
    files: Vec<PendingFile>,
    label: String,
    run: u32,
    shard: u32,
    status: Option<String>,
    strategy: Option<String>,
}

struct PendingSummary {
    attempt_count: Option<u64>,
    configuration: Option<String>,
    label: String,
    overall_status: Option<String>,
    run_count: Option<u64>,
    total_num_cached: Option<u64>,
}

#[derive(Default)]
struct TestScan {
    failed_completions: Vec<UnbuiltTest>,
    ledger: EventLedger,
    mnemonics: HashMap<String, String>,
    no_coverage_collector: BTreeMap<String, String>,
    passed_completions: Vec<UnbuiltTest>,
    pending: Vec<PendingResult>,
    shard_counts: HashMap<String, u32>,
    summaries: Vec<PendingSummary>,
    test_labels: HashSet<String>,
}

fn non_zero(value: i32) -> Option<u64> {
    Some(count(i64::from(value))).filter(|counted| *counted > 0)
}

fn configuration_of(configuration: Option<&ConfigurationId>) -> Option<String> {
    configuration
        .map(|config| config.id.clone())
        .filter(|id| !id.is_empty())
}

/// The label of the test target an event configures, if it configures one.
#[must_use]
#[inline]
pub fn configured_test(event: &BuildEvent) -> Option<&str> {
    let Id::TargetConfigured(ref target) = *event.id.as_ref()?.id.as_ref()? else {
        return None;
    };
    let Payload::Configured(ref configured) = *event.payload.as_ref()? else {
        return None;
    };
    (target.aspect.is_empty() && configured.test_size() != TestSize::Unknown)
        .then_some(target.label.as_str())
}

/// The label of the test an event summarizes, and whether it passed; flaky counts as passed.
#[must_use]
#[inline]
pub fn finished_test(event: &BuildEvent) -> Option<(&str, bool)> {
    let Id::TestSummary(ref summary) = *event.id.as_ref()?.id.as_ref()? else {
        return None;
    };
    let passed = event.payload.as_ref().is_some_and(|payload| {
        matches!(*payload, Payload::TestSummary(ref body)
            if matches!(body.overall_status(), TestStatus::Passed | TestStatus::Flaky))
    });
    Some((summary.label.as_str(), passed))
}

/// Collect test events.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn collect_test_events<R, L>(reader: R, locations: L) -> Result<TestEvents, BepError>
where
    R: BufRead,
    L: FnOnce() -> Option<OutputLocations>,
{
    let (mut events, tail) = read_test_events(reader, locations)?;
    events.problem = tail.map(|(event, reason)| format!("event {event}: {reason}"));
    Ok(events)
}

fn read_test_events<R, L>(
    reader: R,
    locations: L,
) -> Result<(TestEvents, Option<(u64, String)>), BepError>
where
    R: BufRead,
    L: FnOnce() -> Option<OutputLocations>,
{
    let lazy_locations = LazyCell::new(locations);
    let mut scan = TestScan::default();
    let mut stream = Events::new(reader);
    while let Some((number, event)) = stream.next_event()? {
        scan_event(&mut scan, event, number)?;
    }
    let results = resolve_results(&scan, &lazy_locations)?;
    let summaries = summary_records(&scan.summaries);
    let events = finish_events(scan, results, summaries);
    Ok((events, stream.tail))
}

fn scan_event(scan: &mut TestScan, event: BuildEvent, number: u64) -> Result<(), BepError> {
    scan.ledger.observe(&event);
    let Some(id) = event.id.and_then(|wrapper| wrapper.id) else {
        return Err(BepError::MalformedEvent {
            event: number,
            reason: "event without id".to_owned(),
        });
    };
    match (id, event.payload) {
        (_, Some(Payload::Aborted(_))) => {}
        (Id::Configuration(config), Some(Payload::Configuration(configuration))) => {
            if !config.id.is_empty() && !configuration.mnemonic.is_empty() {
                let _prev = scan.mnemonics.insert(config.id, configuration.mnemonic);
            }
        }
        (Id::TargetConfigured(target), Some(Payload::Configured(configured))) => {
            scan_configured(scan, target.label, target.aspect.is_empty(), &configured);
        }
        (Id::TargetCompleted(target), completed) if target.aspect.is_empty() => {
            let success = matches!(completed, Some(Payload::Completed(ref done)) if done.success);
            let target = UnbuiltTest {
                configuration: configuration_of(target.configuration.as_ref()),
                label: target.label,
            };
            if success {
                scan.passed_completions.push(target);
            } else {
                scan.failed_completions.push(target);
            }
        }
        (Id::TestSummary(summary_id), summary) => {
            let summary = match summary {
                Some(Payload::TestSummary(summary)) => summary,
                _ => TestSummary::default(),
            };
            record_shard_count(&summary_id, &summary, number, &mut scan.shard_counts)?;
            scan.summaries.push(parse_summary(summary_id, &summary));
        }
        (Id::TestResult(result_id), result) => {
            let result = match result {
                Some(Payload::TestResult(result)) => result,
                _ => TestResult::default(),
            };
            scan_result(scan, result_id, result, number)?;
        }
        _ => {}
    }
    Ok(())
}

fn scan_configured(scan: &mut TestScan, label: String, plain: bool, configured: &TargetConfigured) {
    if !plain || configured.test_size() == TestSize::Unknown {
        return;
    }
    if configured
        .tag
        .iter()
        .any(|tag| tag == NO_COVERAGE_COLLECTOR_TAG)
    {
        let _prev = scan
            .no_coverage_collector
            .insert(label.clone(), rule_language(&configured.target_kind));
    }
    let _fresh = scan.test_labels.insert(label);
}

fn scan_result(
    scan: &mut TestScan,
    result_id: TestResultId,
    result: TestResult,
    number: u64,
) -> Result<(), BepError> {
    if result_id.label.is_empty() {
        return Err(malformed(
            number,
            "id.testResult.label",
            "test result without label",
        ));
    }
    let index = TestIndex::parse(&result_id, number)?;
    let files = pending_files(&result.test_action_output, number)?;
    let status =
        (result.status() != TestStatus::NoStatus).then(|| result.status().as_str_name().to_owned());
    let duration_millis = result
        .test_attempt_duration
        .as_ref()
        .map(|duration| duration_ms(Some(duration)))
        .filter(|millis| *millis > 0);
    let strategy = result
        .execution_info
        .map(|info| info.strategy)
        .filter(|strategy| !strategy.is_empty());
    scan.pending.push(PendingResult {
        attempt: index.attempt,
        cached_locally: result.cached_locally.then_some(true),
        configuration: configuration_of(result_id.configuration.as_ref()),
        duration_millis,
        files,
        label: result_id.label,
        run: index.run,
        shard: index.shard,
        status,
        strategy,
    });
    Ok(())
}

fn pending_files(reported: &[File], number: u64) -> Result<Vec<PendingFile>, BepError> {
    let mut pending = Vec::with_capacity(reported.len());
    for (index, file) in reported.iter().enumerate() {
        let base = format!("testResult.testActionOutput[{index}]");
        if file.name.is_empty() {
            return Err(malformed(
                number,
                &format!("{base}.name"),
                "test action output without name",
            ));
        }
        let Some(FileKind::Uri(ref uri)) = file.file else {
            return Err(malformed(
                number,
                &format!("{base}.uri"),
                "test action output without uri",
            ));
        };
        pending.push(PendingFile {
            name: file.name.clone(),
            path_prefix: file.path_prefix.clone(),
            uri: uri.clone(),
        });
    }
    Ok(pending)
}

fn resolve_results<L>(
    scan: &TestScan,
    locations: &LazyCell<Option<OutputLocations>, L>,
) -> Result<Vec<TestResultRecord>, BepError>
where
    L: FnOnce() -> Option<OutputLocations>,
{
    let run_totals = run_totals(&scan.pending);
    let attempt_totals = attempt_totals(&scan.pending);
    let shard_maxima = shard_maxima(&scan.pending);
    let mut results = Vec::new();
    for result in &scan.pending {
        let run_total = run_totals.get(result.label.as_str()).copied().unwrap_or(1);
        let shard_total = scan
            .shard_counts
            .get(&result.label)
            .copied()
            .unwrap_or(0)
            .max(
                shard_maxima
                    .get(result.label.as_str())
                    .copied()
                    .unwrap_or(0),
            )
            .max(1);
        let attempt_total = attempt_totals
            .get(&(result.label.as_str(), result.run, result.shard))
            .copied()
            .unwrap_or(1);
        let identity = TestOutputIdentity {
            run: result.run,
            shard: result.shard,
            attempt: result.attempt,
            run_total,
            shard_total,
            attempt_total,
        };
        let files = resolve_files(result, identity, &scan.mnemonics, locations)?;
        results.push(TestResultRecord {
            attempt: result.attempt,
            cached_locally: result.cached_locally,
            configuration: result.configuration.clone(),
            duration_millis: result.duration_millis,
            files,
            label: result.label.clone(),
            run: result.run,
            shard: result.shard,
            status: result.status.clone(),
            strategy: result.strategy.clone(),
        });
    }
    results.sort_by(|left, right| {
        left.label
            .as_bytes()
            .cmp(right.label.as_bytes())
            .then(left.run.cmp(&right.run))
            .then(left.shard.cmp(&right.shard))
            .then(left.attempt.cmp(&right.attempt))
    });
    Ok(results)
}

fn resolve_files<L>(
    result: &PendingResult,
    identity: TestOutputIdentity,
    mnemonics: &HashMap<String, String>,
    locations: &LazyCell<Option<OutputLocations>, L>,
) -> Result<Vec<TestResultFile>, BepError>
where
    L: FnOnce() -> Option<OutputLocations>,
{
    let mut files = Vec::with_capacity(result.files.len());
    for file in &result.files {
        let exec_path = if is_bytestream_uri(&file.uri) {
            let mnemonic = result
                .configuration
                .as_deref()
                .and_then(|id| mnemonics.get(id))
                .map(String::as_str);
            resolve_bytestream(
                LazyCell::force(locations).as_ref(),
                mnemonic,
                &result.label,
                file,
                identity,
            )?
        } else {
            file_uri_to_path(&file.uri)?
        };
        files.push(TestResultFile {
            exec_path,
            name: file.name.clone(),
        });
    }
    Ok(files)
}

fn summary_records(summaries: &[PendingSummary]) -> Vec<TestSummaryRecord> {
    let mut records: Vec<TestSummaryRecord> = summaries
        .iter()
        .map(|summary| TestSummaryRecord {
            attempt_count: summary.attempt_count,
            configuration: summary.configuration.clone(),
            label: summary.label.clone(),
            overall_status: summary.overall_status.clone(),
            run_count: summary.run_count,
            total_num_cached: summary.total_num_cached,
        })
        .collect();
    records.sort_by(|left, right| left.label.as_bytes().cmp(right.label.as_bytes()));
    records
}

fn finish_events(
    scan: TestScan,
    results: Vec<TestResultRecord>,
    summaries: Vec<TestSummaryRecord>,
) -> TestEvents {
    let TestScan {
        failed_completions,
        ledger,
        no_coverage_collector,
        passed_completions,
        test_labels,
        mnemonics: _mnemonics,
        pending: _pending,
        shard_counts: _shard_counts,
        summaries: _summaries,
    } = scan;
    let skipped: Vec<EventGap> = ledger
        .gaps(&["targetCompleted"])
        .into_iter()
        .filter(|gap| {
            gap.is_skipped()
                && gap.aspect.is_none()
                && gap
                    .label
                    .as_ref()
                    .is_some_and(|label| test_labels.contains(label))
        })
        .collect();
    let mut unbuilt: Vec<UnbuiltTest> = failed_completions
        .into_iter()
        .filter(|target| test_labels.contains(&target.label))
        .collect();
    unbuilt.sort_by(|left, right| left.label.as_bytes().cmp(right.label.as_bytes()));
    let gaps = ledger.gaps(&["testResult", "testSummary"]);
    let accounted: HashSet<&str> = results
        .iter()
        .map(|result| result.label.as_str())
        .chain(summaries.iter().map(|summary| summary.label.as_str()))
        .chain(gaps.iter().filter_map(|gap| gap.label.as_deref()))
        .chain(unbuilt.iter().map(|other| other.label.as_str()))
        .collect();
    let mut filtered: Vec<UnbuiltTest> = passed_completions
        .into_iter()
        .filter(|target| {
            test_labels.contains(&target.label) && !accounted.contains(target.label.as_str())
        })
        .collect();
    filtered.sort_by(|left, right| left.label.as_bytes().cmp(right.label.as_bytes()));
    filtered.dedup();
    TestEvents {
        ended: ledger.ended(),
        filtered,
        gaps,
        no_coverage_collector,
        problem: None,
        results,
        skipped,
        summaries,
        unbuilt,
    }
}

fn rule_language(kind: &str) -> String {
    let name = kind.trim_start_matches('_');
    let language = name.split('_').next().unwrap_or_default();
    if language.is_empty() {
        "other".to_owned()
    } else {
        language.to_owned()
    }
}

fn parse_summary(summary_id: TestSummaryId, summary: &TestSummary) -> PendingSummary {
    PendingSummary {
        configuration: configuration_of(summary_id.configuration.as_ref()),
        label: summary_id.label,
        overall_status: (summary.overall_status() != TestStatus::NoStatus)
            .then(|| summary.overall_status().as_str_name().to_owned()),
        total_num_cached: non_zero(summary.total_num_cached),
        run_count: non_zero(summary.run_count),
        attempt_count: non_zero(summary.attempt_count),
    }
}

fn resolve_bytestream(
    locations: Option<&OutputLocations>,
    mnemonic: Option<&str>,
    label: &str,
    file: &PendingFile,
    identity: TestOutputIdentity,
) -> Result<PathBuf, BepError> {
    let Some(locations) = locations else {
        return Err(missing_test_output(
            label,
            &file.name,
            identity,
            "no output roots for bytestream test outputs",
        ));
    };
    if let Some(root) = locations.prefix_testlogs_root(&file.path_prefix) {
        let root_names_repo = prefix_names_repo(&file.path_prefix, label);
        return testlog_path_under(root, label, &file.name, identity, root_names_repo);
    }
    testlog_path(locations, mnemonic, label, &file.name, identity)
}

fn record_shard_count(
    summary_id: &TestSummaryId,
    summary: &TestSummary,
    event: u64,
    shard_counts: &mut HashMap<String, u32>,
) -> Result<(), BepError> {
    if summary_id.label.is_empty() {
        return Err(malformed(
            event,
            "id.testSummary.label",
            "test summary without label",
        ));
    }
    let count = u32::try_from(summary.shard_count).map_err(|_error| {
        malformed(
            event,
            "testSummary.shardCount",
            "shard count must be a non-negative integer",
        )
    })?;
    if count > 0 {
        let seen = shard_counts.entry(summary_id.label.clone()).or_insert(0);
        *seen = (*seen).max(count);
    }
    Ok(())
}

fn run_totals(pending: &[PendingResult]) -> HashMap<&str, u32> {
    let mut totals: HashMap<&str, u32> = HashMap::new();
    for result in pending {
        if result.files.is_empty() {
            continue;
        }
        let seen = totals.entry(result.label.as_str()).or_insert(0);
        *seen = (*seen).max(result.run);
    }
    totals
}

fn attempt_totals(pending: &[PendingResult]) -> HashMap<(&str, u32, u32), u32> {
    let mut totals: HashMap<(&str, u32, u32), u32> = HashMap::new();
    for result in pending {
        if result.files.is_empty() {
            continue;
        }
        let key = (result.label.as_str(), result.run, result.shard);
        let seen = totals.entry(key).or_insert(0);
        *seen = (*seen).max(result.attempt);
    }
    totals
}

fn shard_maxima(pending: &[PendingResult]) -> HashMap<&str, u32> {
    let mut maxima: HashMap<&str, u32> = HashMap::new();
    for result in pending {
        if result.files.is_empty() {
            continue;
        }
        let seen = maxima.entry(result.label.as_str()).or_insert(0);
        *seen = (*seen).max(result.shard);
    }
    maxima
}

/// A run, shard or attempt number; Bazel leaves it unset for the first.
fn test_index(value: i32, field: &str, path: &str, event: u64) -> Result<u32, BepError> {
    match value {
        0 => Ok(1),
        raw => u32::try_from(raw).map_err(|_error| {
            malformed(
                event,
                path,
                &format!("test result {field} must be a positive integer"),
            )
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::cell::Cell;
    use std::io;
    use std::io::BufReader;
    use std::io::Cursor;
    use std::io::ErrorKind;
    use std::io::Read;
    use std::path::Path;

    use serde_json::Value;

    use crate::fixture;

    #[derive(Debug, PartialEq, Eq)]
    struct Output {
        attempt: u32,
        exec_path: PathBuf,
        label: String,
        name: String,
        run: u32,
        shard: u32,
    }

    fn bep(json: &str) -> Cursor<Vec<u8>> {
        fixture::stream(json)
    }

    fn after_undecodable(json: &str) -> Cursor<Vec<u8>> {
        let mut bytes = vec![0x02, 0xff, 0xfe];
        bytes.extend(bep(json).into_inner());
        Cursor::new(bytes)
    }

    fn outputs<R, L>(reader: R, locations: L) -> Result<Vec<Output>, BepError>
    where
        R: BufRead,
        L: FnOnce() -> Option<OutputLocations>,
    {
        let events = collect_test_events(reader, locations)?;
        assert_eq!(events.problem, None);
        Ok(events
            .results
            .iter()
            .flat_map(|result| {
                result.files.iter().map(|file| Output {
                    attempt: result.attempt,
                    exec_path: file.exec_path.clone(),
                    label: result.label.clone(),
                    name: file.name.clone(),
                    run: result.run,
                    shard: result.shard,
                })
            })
            .collect())
    }

    fn test_result(label: &str, outputs: &[(&str, &str)]) -> String {
        let entries = outputs
            .iter()
            .map(|&(name, uri)| format!(r#"{{"name":{name:?},"uri":{uri:?}}}"#))
            .collect::<Vec<_>>()
            .join(",");
        format!(
            r#"{{"id":{{"testResult":{{"label":{label:?},"run":1,"shard":1,"attempt":1}}}},"testResult":{{"status":"PASSED","testActionOutput":[{entries}]}}}}"#
        )
    }

    fn out_uri(rel: &str) -> String {
        let root = if cfg!(windows) { "C:/out" } else { "out" };
        format!("file:///{root}/{rel}")
    }

    fn want_path(root: &str, parts: &[&str]) -> PathBuf {
        let mut path = PathBuf::from(root);
        for part in parts {
            path.push(part);
        }
        path
    }

    fn out_path(rel: &str) -> PathBuf {
        let root = if cfg!(windows) { r"C:\out" } else { "/out" };
        want_path(root, &rel.split('/').collect::<Vec<_>>())
    }

    #[test]
    fn outputs_sort_results_and_keep_file_order() {
        let stream = [
            test_result(
                "//z:t",
                &[
                    ("test.xml", out_uri("z/test.xml").as_str()),
                    ("test.log", out_uri("z/test.log").as_str()),
                ],
            ),
            r#"{"id":{"targetCompleted":{"label":"//z:t"}},"completed":{"success":true}}"#
                .to_owned(),
            test_result("//a:t", &[("test.xml", out_uri("a/test.xml").as_str())]),
        ]
        .join("\n");
        let got = outputs(bep(&stream), || None).expect("collect");
        assert_eq!(
            got,
            vec![
                Output {
                    label: "//a:t".to_owned(),
                    name: "test.xml".to_owned(),
                    exec_path: out_path("a/test.xml"),
                    run: 1,
                    shard: 1,
                    attempt: 1,
                },
                Output {
                    label: "//z:t".to_owned(),
                    name: "test.xml".to_owned(),
                    exec_path: out_path("z/test.xml"),
                    run: 1,
                    shard: 1,
                    attempt: 1,
                },
                Output {
                    label: "//z:t".to_owned(),
                    name: "test.log".to_owned(),
                    exec_path: out_path("z/test.log"),
                    run: 1,
                    shard: 1,
                    attempt: 1,
                },
            ]
        );
    }

    fn test_result_with_identity(
        label: &str,
        run: u32,
        shard: u32,
        attempt: u32,
        outputs: &[(&str, &str)],
    ) -> String {
        let entries = outputs
            .iter()
            .map(|&(name, uri)| format!(r#"{{"name":{name:?},"uri":{uri:?}}}"#))
            .collect::<Vec<_>>()
            .join(",");
        format!(
            r#"{{"id":{{"testResult":{{"label":{label:?},"run":{run},"shard":{shard},"attempt":{attempt}}}}},"testResult":{{"status":"PASSED","testActionOutput":[{entries}]}}}}"#
        )
    }

    #[test]
    fn outputs_capture_run_shard_attempt() {
        let stream = [
            test_result_with_identity("//a:t", 2, 3, 4, &[("test.xml", out_uri("a.xml").as_str())]),
            test_result_with_identity("//a:t", 1, 1, 2, &[("test.xml", out_uri("b.xml").as_str())]),
            test_result_with_identity("//a:t", 1, 1, 1, &[("test.xml", out_uri("c.xml").as_str())]),
        ]
        .join("\n");
        let got = outputs(bep(&stream), || None).expect("collect");
        assert_eq!(
            got.iter()
                .map(|output| (output.run, output.shard, output.attempt))
                .collect::<Vec<_>>(),
            vec![(1, 1, 1), (1, 1, 2), (2, 3, 4)],
            "records sort by run, shard, then attempt"
        );
        assert_eq!(got[0].exec_path, out_path("c.xml"));
        assert_eq!(got[2].exec_path, out_path("a.xml"));
    }

    #[test]
    fn outputs_default_missing_identity_to_one() {
        let stream = format!(
            r#"{{"id":{{"testResult":{{"label":"//a:t"}}}},"testResult":{{"status":"PASSED","testActionOutput":[{{"name":"test.xml","uri":"{}"}}]}}}}"#,
            out_uri("a.xml")
        );
        let got = outputs(bep(&stream), || None).expect("collect");
        assert_eq!(got.len(), 1);
        assert_eq!((got[0].run, got[0].shard, got[0].attempt), (1, 1, 1));
    }

    #[test]
    fn outputs_reject_non_positive_identity() {
        for field in ["run", "shard", "attempt"] {
            let zero = format!(
                r#"{{"id":{{"testResult":{{"label":"//a:t","{field}":-1}}}},"testResult":{{"status":"PASSED","testActionOutput":[{{"name":"test.xml","uri":"{}"}}]}}}}"#,
                out_uri("a.xml")
            );
            assert!(
                outputs(bep(&zero), || None).is_err(),
                "{field}=-1 must fail"
            );
        }
    }

    #[test]
    fn outputs_without_entries_or_results_are_ignored() {
        let stream = [
            r#"{"id":{"progress":{}}}"#.to_owned(),
            test_result("//a:t", &[]),
        ]
        .join("\n");
        let got = outputs(bep(&stream), || None).expect("collect");
        assert_eq!(got, Vec::<Output>::new());
    }

    #[test]
    fn output_shape_failures_fail_collection() {
        let events = collect_test_events(after_undecodable(""), || None).expect("undecodable");
        assert_eq!(events.results, Vec::<TestResultRecord>::new());
        assert!(
            events
                .problem
                .is_some_and(|problem| problem.starts_with("event 1:"))
        );
        for stream in [
            r#"{"progress":{}}"#.to_owned(),
            r#"{"id":{"testResult":{}},"testResult":{"testActionOutput":[]}}"#.to_owned(),
            test_result("//a:t", &[("test.xml", "bytestream://remote/1")]),
            format!(
                r#"{{"id":{{"testResult":{{"label":"//a:t"}}}},"testResult":{{"testActionOutput":[{{"uri":"{}"}}]}}}}"#,
                out_uri("a.xml")
            )
                ,
            r#"{"id":{"testResult":{"label":"//a:t"}},"testResult":{"testActionOutput":[{"name":"test.xml"}]}}"#
                .to_owned(),
        ] {
            assert!(
                outputs(bep(&stream), || None).is_err(),
                "must fail closed"
            );
        }
    }

    #[test]
    fn output_malformed_reasons_carry_json_paths() {
        let cases = [
            (
                r#"{"id":{"testResult":{}},"testResult":{"testActionOutput":[]}}"#,
                "id.testResult.label",
                "test result without label",
            ),
            (
                r#"{"id":{"testResult":{"label":"//a:t","run":-1}},"testResult":{"testActionOutput":[]}}"#,
                "id.testResult.run",
                "must be a positive integer",
            ),
            (
                r#"{"id":{"testResult":{"label":"//a:t","shard":-2}},"testResult":{"testActionOutput":[]}}"#,
                "id.testResult.shard",
                "must be a positive integer",
            ),
            (
                r#"{"id":{"testResult":{"label":"//a:t","attempt":-2147483648}},"testResult":{"testActionOutput":[]}}"#,
                "id.testResult.attempt",
                "must be a positive integer",
            ),
            (
                &format!(
                    r#"{{"id":{{"testResult":{{"label":"//a:t"}}}},"testResult":{{"testActionOutput":[{{"uri":"{}"}}]}}}}"#,
                    out_uri("a.xml")
                ),
                "testResult.testActionOutput[0].name",
                "without name",
            ),
            (
                r#"{"id":{"testResult":{"label":"//a:t"}},"testResult":{"testActionOutput":[{"name":"test.xml"}]}}"#,
                "testResult.testActionOutput[0].uri",
                "without uri",
            ),
        ];
        for (stream, path, wording) in cases {
            let err = outputs(bep(stream), || None).expect_err("must fail closed");
            // LCOV_EXCL_START - reason: failure arm of a test assertion, issue: 8104
            let BepError::MalformedEvent { event, reason } = err else {
                panic!("want MalformedEvent, got {err:?}");
            };
            // LCOV_EXCL_STOP - reason: end failure arm of a test assertion, issue: 8104
            assert_eq!(event, 1);
            assert!(
                reason.contains(path),
                "reason {reason:?} must name JSON path {path}"
            );
            assert!(
                reason.contains(wording),
                "reason {reason:?} must keep wording {wording:?}"
            );
        }
    }

    #[test]
    fn outputs_unreadable_stream_fails() {
        struct FailRead;
        impl Read for FailRead {
            fn read(&mut self, _buf: &mut [u8]) -> io::Result<usize> {
                Err(io::Error::new(ErrorKind::BrokenPipe, "boom"))
            }
        }
        outputs(BufReader::new(FailRead), || None).unwrap_err();
    }

    fn test_summary(label: &str, shard_count: Option<u32>) -> String {
        let count = shard_count
            .map(|count| format!(r#","shardCount":{count}"#))
            .unwrap_or_default();
        format!(
            r#"{{"id":{{"testSummary":{{"label":{label:?}}}}},"testSummary":{{"overallStatus":"PASSED"{count}}}}}"#
        )
    }

    #[test]
    fn bytestream_test_outputs_resolve_through_the_workspace_fallback() {
        use std::path::Path;
        let ws = Path::new("/ws");
        let stream = [test_result(
            "//cli/bep:dx_bep_test",
            &[
                ("test.xml", "bytestream://remote.buildbuddy.io/blobs/abc/10"),
                (
                    "test.lcov",
                    "bytestream://remote.buildbuddy.io/blobs/def/20",
                ),
                (
                    "test.outputs__outputs.zip",
                    "bytestream://remote.buildbuddy.io/blobs/ghi/30",
                ),
            ],
        )]
        .join("\n");
        let locations = OutputLocations::new(ws);
        let got = outputs(bep(&stream), || Some(locations.clone())).expect("workspace root");
        assert_eq!(got.len(), 3);
        assert_eq!(
            got[2].exec_path,
            want_path(
                "/ws",
                &[
                    "bazel-testlogs",
                    "cli/bep",
                    "dx_bep_test",
                    "test.outputs",
                    "outputs.zip"
                ]
            )
        );
        assert_eq!(
            got[1].exec_path,
            want_path(
                "/ws",
                &["bazel-testlogs", "cli/bep", "dx_bep_test", "coverage.dat"]
            )
        );
        assert_eq!(got[1].name, "test.lcov");
        assert_eq!(
            got[0].exec_path,
            want_path(
                "/ws",
                &["bazel-testlogs", "cli/bep", "dx_bep_test", "test.xml"]
            )
        );
    }

    #[test]
    fn bytestream_retried_attempt_outputs_zip_resolves_under_test_attempts() {
        use std::path::Path;
        let zip = [(
            "test.outputs__outputs.zip",
            "bytestream://remote.buildbuddy.io/blobs/abc/10",
        )];
        let stream = [
            test_result_with_identity("//a:t", 1, 1, 1, &zip),
            test_result_with_identity("//a:t", 1, 1, 2, &zip),
        ]
        .join("\n");
        let locations = OutputLocations::new(Path::new("/ws"));
        let got = outputs(bep(&stream), || Some(locations.clone())).expect("collect");
        assert_eq!(got.len(), 2);
        assert_eq!(
            got[0].exec_path,
            want_path(
                "/ws",
                &[
                    "bazel-testlogs",
                    "a",
                    "t",
                    "test_attempts",
                    "attempt_1.outputs",
                    "outputs.zip"
                ]
            )
        );
        assert_eq!(
            got[1].exec_path,
            want_path(
                "/ws",
                &["bazel-testlogs", "a", "t", "test.outputs", "outputs.zip"]
            )
        );
    }

    #[test]
    fn bytestream_test_outputs_resolve_from_reported_roots() {
        use std::path::Path;
        let mut locations = OutputLocations::new(Path::new("/ws"));
        locations.apply_bazel_info(
            b"bazel-testlogs: /out/k8-fastbuild/testlogs\nexecution_root: /out/execroot\n",
        );
        let stream = [
            test_summary("//a:t", Some(3)),
            test_result_with_identity(
                "//a:t",
                2,
                3,
                2,
                &[("test.xml", "bytestream://remote.buildbuddy.io/blobs/abc/10")],
            ),
            test_result_with_identity(
                "//a:t",
                2,
                3,
                1,
                &[("test.xml", "bytestream://remote.buildbuddy.io/blobs/def/20")],
            ),
            test_result_with_identity(
                "@@dep+//pkg:t",
                1,
                1,
                1,
                &[("test.xml", "bytestream://remote.buildbuddy.io/blobs/ghi/30")],
            ),
        ]
        .join("\n");
        let got = outputs(bep(&stream), || Some(locations.clone())).expect("reported roots");
        assert_eq!(got.len(), 3);
        assert_eq!(
            got[0].exec_path,
            want_path(
                "/out/k8-fastbuild/testlogs",
                &[
                    "a",
                    "t",
                    "shard_3_of_3_run_2_of_2",
                    "test_attempts",
                    "attempt_1.xml"
                ]
            ),
            "a superseded attempt reads its own file"
        );
        assert_eq!(
            got[1].exec_path,
            want_path(
                "/out/k8-fastbuild/testlogs",
                &["a", "t", "shard_3_of_3_run_2_of_2", "test.xml"]
            ),
            "the final attempt reads the canonical file"
        );
        assert_eq!(
            got[2].exec_path,
            want_path(
                "/out/k8-fastbuild/testlogs",
                &["external", "dep+", "pkg", "t", "test.xml"]
            )
        );
        assert_ne!(got[0].exec_path, got[1].exec_path);
    }

    #[test]
    fn bytestream_path_prefix_is_the_testlogs_root_under_the_execution_root() {
        use std::path::Path;
        let mut locations = OutputLocations::new(Path::new("/ws"));
        locations.apply_bazel_info(
            b"bazel-testlogs: /out/k8-fastbuild/testlogs\nexecution_root: /out/execroot\n",
        );
        let stream = [r#"{"id":{"testResult":{"label":"//a:t","run":1,"shard":1,"attempt":1}},"testResult":{"status":"PASSED","testActionOutput":[{"name":"test.xml","uri":"bytestream://remote.buildbuddy.io/blobs/abc/10","pathPrefix":["bazel-out","k8-fastbuild","testlogs"]}]}}"#.to_owned()]
        .join("\n");
        let prefixed = outputs(bep(&stream), || Some(locations.clone())).expect("path prefix");
        assert_eq!(
            prefixed[0].exec_path,
            want_path(
                "/out/execroot",
                &[
                    "bazel-out",
                    "k8-fastbuild",
                    "testlogs",
                    "a",
                    "t",
                    "test.xml"
                ]
            ),
            "path prefixes are execution-root relative"
        );
        let mut workspace_only = OutputLocations::new(Path::new("/ws"));
        workspace_only.apply_bazel_info(b"bazel-testlogs: /out/k8-fastbuild/testlogs\n");
        let unprefixed_stream = [r#"{"id":{"testResult":{"label":"//a:t","run":1,"shard":1,"attempt":1}},"testResult":{"status":"PASSED","testActionOutput":[{"name":"test.xml","uri":"bytestream://remote.buildbuddy.io/blobs/abc/10","pathPrefix":["bazel-out","k8-fastbuild","testlogs","a","t"]}]}}"#.to_owned()]
        .join("\n");
        let unprefixed =
            outputs(bep(&unprefixed_stream), || Some(workspace_only.clone())).expect("no execroot");
        assert_eq!(
            unprefixed[0].exec_path,
            want_path("/out/k8-fastbuild/testlogs", &["a", "t", "test.xml"]),
            "without an execution root the testlogs root still resolves"
        );
    }

    fn configuration_event(id: &str, mnemonic: &str) -> String {
        serde_json::json!({
            "id": {"configuration": {"id": id}},
            "configuration": {"mnemonic": mnemonic, "platformName": "k8"},
        })
        .to_string()
    }

    fn configured_result(label: &str, config: &str, run: u32, output: &Value) -> String {
        serde_json::json!({
            "id": {"testResult": {
                "label": label,
                "run": run,
                "shard": 1,
                "attempt": 1,
                "configuration": {"id": config},
            }},
            "testResult": {"status": "PASSED", "testActionOutput": [output]},
        })
        .to_string()
    }

    fn bytestream_xml() -> Value {
        serde_json::json!({
            "name": "test.xml",
            "uri": "bytestream://remote.buildbuddy.io/blobs/abc/25",
        })
    }

    fn configuration_locations() -> OutputLocations {
        let mut locations = OutputLocations::new(Path::new("/ws"));
        locations.apply_bazel_info(
            b"bazel-testlogs: /out/k8-fastbuild/testlogs\nexecution_root: /out/execroot\noutput_path: /out\n",
        );
        locations
    }

    #[test]
    fn bytestream_test_outputs_resolve_under_the_configuration_mnemonic() {
        let locations = configuration_locations();
        let stream = [
            configuration_event("cfgST", "k8-fastbuild-ST-2c5af747e1f8"),
            configured_result("//a:t", "cfgST", 1, &bytestream_xml()),
            configured_result("//b:t", "cfgLate", 1, &bytestream_xml()),
            configured_result("//c:t", "cfgUnknown", 1, &bytestream_xml()),
            configured_result("//d:t", "cfgTop", 1, &bytestream_xml()),
            configuration_event("cfgLate", "k8-opt-ST-0123456789ab"),
            configuration_event("cfgTop", "k8-fastbuild"),
        ]
        .join("\n");
        let got = outputs(bep(&stream), || Some(locations.clone())).expect("configuration");
        let paths: Vec<_> = got.iter().map(|file| file.exec_path.clone()).collect();
        assert_eq!(
            paths,
            vec![
                want_path(
                    "/out",
                    &[
                        "k8-fastbuild-ST-2c5af747e1f8",
                        "testlogs",
                        "a",
                        "t",
                        "test.xml"
                    ]
                ),
                want_path(
                    "/out",
                    &["k8-opt-ST-0123456789ab", "testlogs", "b", "t", "test.xml"]
                ),
                want_path("/out/k8-fastbuild/testlogs", &["c", "t", "test.xml"]),
                want_path("/out", &["k8-fastbuild", "testlogs", "d", "t", "test.xml"]),
            ],
            "each result reads its own configuration's testlogs, and an unknown one falls back"
        );
    }

    #[test]
    fn bytestream_configuration_mnemonic_keeps_the_run_layout() {
        let locations = configuration_locations();
        let mut stream = vec![configuration_event("cfgST", "k8-fastbuild-ST-x")];
        for run in 1..=5 {
            stream.push(configured_result("//a:t", "cfgST", run, &bytestream_xml()));
        }
        let got = outputs(bep(&stream.join("\n")), || Some(locations.clone())).expect("runs");
        assert_eq!(got.len(), 5);
        for (index, file) in got.iter().enumerate() {
            let run_dir = format!("run_{}_of_5", index + 1);
            assert_eq!(
                file.exec_path,
                want_path(
                    "/out",
                    &[
                        "k8-fastbuild-ST-x",
                        "testlogs",
                        "a",
                        "t",
                        &run_dir,
                        "test.xml"
                    ]
                )
            );
        }
    }

    #[test]
    fn bytestream_path_prefix_wins_over_the_configuration_mnemonic() {
        let locations = configuration_locations();
        let output = serde_json::json!({
            "name": "test.xml",
            "uri": "bytestream://remote.buildbuddy.io/blobs/abc/25",
            "pathPrefix": ["bazel-out", "k8-fastbuild-ST-y", "testlogs"],
        });
        let stream = [
            configuration_event("cfgST", "k8-fastbuild-ST-x"),
            configured_result("//a:t", "cfgST", 1, &output),
        ]
        .join("\n");
        let got = outputs(bep(&stream), || Some(locations.clone())).expect("prefix");
        assert_eq!(
            got[0].exec_path,
            want_path(
                "/out/execroot",
                &[
                    "bazel-out",
                    "k8-fastbuild-ST-y",
                    "testlogs",
                    "a",
                    "t",
                    "test.xml"
                ]
            )
        );
    }

    fn prefixed_xml(prefix: &[&str]) -> Value {
        serde_json::json!({
            "name": "test.xml",
            "uri": "bytestream://remote.buildbuddy.io/blobs/abc/25",
            "pathPrefix": prefix,
        })
    }

    #[test]
    fn bytestream_path_prefix_keeps_the_shard_layout() {
        let locations = configuration_locations();
        let prefix = ["bazel-out", "k8-fastbuild-ST-y", "testlogs"];
        let stream = [
            test_summary("//a:t", Some(2)),
            configured_result("//a:t", "cfgST", 1, &prefixed_xml(&prefix)),
        ]
        .join("\n");
        let got = outputs(bep(&stream), || Some(locations.clone())).expect("shards");
        assert_eq!(
            got[0].exec_path,
            want_path(
                "/out/execroot",
                &[
                    "bazel-out",
                    "k8-fastbuild-ST-y",
                    "testlogs",
                    "a",
                    "t",
                    "shard_1_of_2",
                    "test.xml"
                ]
            )
        );
    }

    #[test]
    fn bytestream_path_prefix_keeps_the_external_repository_layout() {
        let locations = configuration_locations();
        let prefix = ["bazel-out", "k8-fastbuild", "testlogs"];
        let stream = configured_result("@@repo//p:t", "cfgTop", 1, &prefixed_xml(&prefix));
        let got = outputs(bep(&stream), || Some(locations.clone())).expect("external");
        assert_eq!(
            got[0].exec_path,
            want_path(
                "/out/execroot",
                &[
                    "bazel-out",
                    "k8-fastbuild",
                    "testlogs",
                    "external",
                    "repo",
                    "p",
                    "t",
                    "test.xml"
                ]
            )
        );
    }

    #[test]
    fn bytestream_path_prefix_naming_the_repository_skips_the_external_segments() {
        let locations = configuration_locations();
        let prefix = ["bazel-out", "k8-fastbuild", "testlogs", "repo"];
        let stream = configured_result("@@repo//p:t", "cfgTop", 1, &prefixed_xml(&prefix));
        let got = outputs(bep(&stream), || Some(locations.clone())).expect("sibling");
        assert_eq!(
            got[0].exec_path,
            want_path(
                "/out/execroot",
                &[
                    "bazel-out",
                    "k8-fastbuild",
                    "testlogs",
                    "repo",
                    "p",
                    "t",
                    "test.xml"
                ]
            )
        );
    }

    #[test]
    fn bytestream_path_prefix_with_a_parent_segment_falls_back_to_the_configuration() {
        let locations = configuration_locations();
        let prefix = ["bazel-out", "..", "testlogs"];
        let stream = [
            configuration_event("cfgST", "k8-fastbuild-ST-x"),
            configured_result("//a:t", "cfgST", 1, &prefixed_xml(&prefix)),
        ]
        .join("\n");
        let got = outputs(bep(&stream), || Some(locations.clone())).expect("fallback");
        assert_eq!(
            got[0].exec_path,
            want_path(
                "/out",
                &["k8-fastbuild-ST-x", "testlogs", "a", "t", "test.xml"]
            )
        );
    }

    #[test]
    fn outputs_skip_the_roots_lookup_for_file_uris() {
        let calls = Cell::new(0u32);
        let stream = [test_result(
            "//a:t",
            &[("test.xml", out_uri("testlogs/a/t/test.xml").as_str())],
        )]
        .join("\n");
        let got = outputs(bep(&stream), || {
            // LCOV_EXCL_START - reason: must never run for file URIs, issue: 8104
            calls.set(calls.get() + 1);
            None
        })
        // LCOV_EXCL_STOP - reason: end never-run closure, issue: 8104
        .expect("file outputs");
        assert_eq!(got.len(), 1);
        assert_eq!(calls.get(), 0);
    }

    #[test]
    fn bytestream_test_outputs_look_up_roots_once() {
        use std::path::Path;
        let calls = Cell::new(0u32);
        let uri = "bytestream://remote.buildbuddy.io/blobs/abc/10";
        let stream = [
            test_result_with_identity("//a:t", 1, 1, 1, &[("test.xml", uri)]),
            test_result_with_identity("//a:t", 1, 2, 1, &[("test.xml", uri)]),
        ]
        .join("\n");
        let got = outputs(bep(&stream), || {
            calls.set(calls.get() + 1);
            Some(OutputLocations::new(Path::new("/ws")))
        })
        .expect("bytestream outputs");
        assert_eq!(got.len(), 2);
        assert_eq!(calls.get(), 1);
    }

    #[test]
    fn bytestream_test_outputs_without_roots_name_label_and_identity() {
        let stream = [test_result_with_identity(
            "//a:t",
            2,
            3,
            1,
            &[("test.xml", "bytestream://remote.buildbuddy.io/blobs/abc/10")],
        )]
        .join("\n");
        let err = outputs(bep(&stream), || None).expect_err("no roots must fail");
        let message = err.to_string();
        assert!(message.contains("//a:t"), "{message}");
        assert!(message.contains("run 2"), "{message}");
        assert!(message.contains("shard 3"), "{message}");
        assert!(message.contains("attempt 1"), "{message}");
        assert!(message.contains("test.xml"), "{message}");
    }

    #[test]
    fn shard_counts_shape_paths_even_when_one_shard_reports() {
        use std::path::Path;
        let mut locations = OutputLocations::new(Path::new("/ws"));
        locations.apply_bazel_info(b"bazel-testlogs: /out/testlogs\n");
        let stream = [
            test_summary("//a:t", Some(3)),
            test_result_with_identity(
                "//a:t",
                1,
                2,
                1,
                &[("test.xml", "bytestream://remote.buildbuddy.io/blobs/abc/10")],
            ),
        ]
        .join("\n");
        let summary_got = outputs(bep(&stream), || Some(locations.clone())).expect("summary");
        assert_eq!(
            summary_got[0].exec_path,
            want_path("/out/testlogs", &["a", "t", "shard_2_of_3", "test.xml"]),
            "testSummary.shardCount supplies the shard total"
        );
        let run_stream = [
            test_result_with_identity(
                "//a:t",
                1,
                1,
                1,
                &[("test.xml", "bytestream://remote.buildbuddy.io/blobs/abc/10")],
            ),
            test_result_with_identity(
                "//a:t",
                3,
                1,
                1,
                &[("test.xml", "bytestream://remote.buildbuddy.io/blobs/def/20")],
            ),
        ]
        .join("\n");
        let run_got = outputs(bep(&run_stream), || Some(locations.clone())).expect("runs");
        assert_eq!(
            run_got[1].exec_path,
            want_path("/out/testlogs", &["a", "t", "run_3_of_3", "test.xml"]),
            "the highest reported run is the run total"
        );
    }

    #[test]
    fn events_capture_result_metadata() {
        let stream = format!(
            r#"{{"id":{{"testResult":{{"label":"//a:t","run":1,"shard":1,"attempt":2,"configuration":{{"id":"cfg1"}}}}}},"testResult":{{"status":"FAILED","cachedLocally":true,"testAttemptDuration":"0.029s","executionInfo":{{"strategy":"remote"}},"testActionOutput":[{{"name":"test.xml","uri":"{}"}}]}}}}"#,
            out_uri("a.xml")
        );
        let events = collect_test_events(bep(&stream), || None).expect("events");
        assert_eq!(events.results.len(), 1);
        let result = &events.results[0];
        assert_eq!(result.label, "//a:t");
        assert_eq!(result.configuration.as_deref(), Some("cfg1"));
        assert_eq!((result.run, result.shard, result.attempt), (1, 1, 2));
        assert_eq!(result.status.as_deref(), Some("FAILED"));
        assert_eq!(result.cached_locally, Some(true));
        assert_eq!(result.duration_millis, Some(29));
        assert_eq!(result.strategy.as_deref(), Some("remote"));
        assert_eq!(events.summaries, Vec::<TestSummaryRecord>::new());
    }

    #[test]
    fn events_keep_results_before_a_cut_off_last_event() {
        let stream = format!(
            "{}\n{}",
            test_result("//a:t", &[("test.xml", &out_uri("a.xml"))]),
            r#"{"id":{"buildFinished":{}},"lastMessage":true}"#
        );
        let mut bytes = bep(&stream).into_inner();
        let _last = bytes.pop();
        let events = collect_test_events(bytes.as_slice(), || None).expect("events");
        assert_eq!(events.results.len(), 1);
        assert_eq!(events.results[0].label, "//a:t");
        let problem = events.problem.expect("problem");
        assert!(problem.starts_with("event 2: cut off"), "{problem}");
        assert!(!events.ended);
    }

    #[test]
    fn events_skip_an_undecodable_event_mid_stream_and_report_it() {
        let stream = test_result("//a:t", &[("test.xml", &out_uri("a.xml"))]);
        let events = collect_test_events(after_undecodable(&stream), || None).expect("events");
        assert_eq!(events.results.len(), 1);
        let problem = events.problem.expect("problem");
        assert!(problem.starts_with("event 1: undecodable"), "{problem}");
    }

    #[test]
    fn events_leave_default_leaf_metadata_unknown() {
        let stream = format!(
            r#"{{"id":{{"testResult":{{"label":"//a:t"}}}},"testResult":{{"status":"NO_STATUS","cachedLocally":false,"testAttemptDuration":"0s","executionInfo":{{"strategy":""}},"testActionOutput":[{{"name":"test.xml","uri":"{}"}}]}}}}"#,
            out_uri("a.xml")
        );
        let events = collect_test_events(bep(&stream), || None).expect("events");
        assert_eq!(events.results.len(), 1);
        let result = &events.results[0];
        assert_eq!(result.status, None);
        assert_eq!(result.cached_locally, None);
        assert_eq!(result.duration_millis, None);
        assert_eq!(result.strategy, None);
    }

    #[test]
    fn events_without_problem_on_clean_stream() {
        let stream = format!(
            "{}\n\n",
            test_result("//a:t", &[("test.xml", &out_uri("a.xml"))])
        );
        let events = collect_test_events(bep(&stream), || None).expect("events");
        assert_eq!(events.results.len(), 1);
        assert_eq!(events.problem, None);
    }

    #[test]
    fn events_capture_executed_result_without_cache_facts() {
        let stream = format!(
            r#"{{"id":{{"testResult":{{"label":"//a:t"}}}},"testResult":{{"status":"PASSED","testAttemptDuration":"0.023s","executionInfo":{{"strategy":"linux-sandbox"}},"testActionOutput":[{{"name":"test.xml","uri":"{}"}}]}}}}"#,
            out_uri("a.xml")
        );
        let events = collect_test_events(bep(&stream), || None).expect("events");
        assert_eq!(events.results.len(), 1);
        let result = &events.results[0];
        assert_eq!(result.status.as_deref(), Some("PASSED"));
        assert_eq!(
            result.cached_locally, None,
            "an executed run without cachedLocally stays unknown, not false"
        );
        assert_eq!(result.duration_millis, Some(23));
        assert_eq!(result.strategy.as_deref(), Some("linux-sandbox"));
        assert_eq!(result.configuration, None);
    }

    #[test]
    fn events_capture_summary_metadata() {
        let stream = [
            test_summary("//a:t", Some(2)),
            r#"{"id":{"testSummary":{"label":"//a:t"}},"testSummary":{"overallStatus":"FLAKY","totalNumCached":1,"runCount":2,"attemptCount":3}}"#.to_owned(),
        ]
        .join("\n");
        let events = collect_test_events(bep(&stream), || None).expect("events");
        assert_eq!(events.summaries.len(), 2);
        let summary = &events.summaries[1];
        assert_eq!(summary.label, "//a:t");
        assert_eq!(summary.overall_status.as_deref(), Some("FLAKY"));
        assert_eq!(summary.total_num_cached, Some(1));
        assert_eq!(summary.run_count, Some(2));
        assert_eq!(summary.attempt_count, Some(3));
    }

    fn configured_test(label: &str) -> String {
        format!(
            r#"{{"id":{{"targetConfigured":{{"label":"{label}"}}}},"configured":{{"testSize":"SMALL"}}}}"#
        )
    }

    fn configured_tagged_test(label: &str, tags: &str) -> String {
        format!(
            r#"{{"id":{{"targetConfigured":{{"label":"{label}"}}}},"configured":{{"testSize":"SMALL","tag":[{tags}]}}}}"#
        )
    }

    #[test]
    fn a_tagged_configured_test_has_no_coverage_collector() {
        let stream = [
            configured_tagged_test("//a:zig", r#""manual","dx-no-coverage-collector""#),
            configured_tagged_test("//a:rust", r#""manual""#),
            configured_test("//a:plain"),
            r#"{"id":{"targetConfigured":{"label":"//a:aspect","aspect":"//x:a.bzl%a"}},"configured":{"testSize":"SMALL","tag":["dx-no-coverage-collector"]}}"#.to_owned(),
        ]
        .join("\n");
        let events = collect_test_events(bep(&stream), || None).expect("events");
        let labels: Vec<&str> = events
            .no_coverage_collector
            .keys()
            .map(String::as_str)
            .collect();
        assert_eq!(labels, ["//a:zig"]);
    }

    fn completed(label: &str, success: bool) -> String {
        format!(
            r#"{{"id":{{"targetCompleted":{{"label":"{label}"}}}},"completed":{{"success":{success}}}}}"#
        )
    }

    #[test]
    fn a_completed_test_without_summary_is_filtered() {
        let stream = [
            configured_test("//a:gone"),
            completed("//a:gone", true),
            configured_test("//a:ran"),
            completed("//a:ran", true),
            test_summary("//a:ran", Some(1)),
        ]
        .join("\n");
        let events = collect_test_events(bep(&stream), || None).expect("events");
        let labels: Vec<&str> = events
            .filtered
            .iter()
            .map(|item| item.label.as_str())
            .collect();
        assert_eq!(labels, ["//a:gone"]);
    }

    fn many_results_stream(count: usize) -> String {
        let uri = out_uri("a.xml");
        let mut lines = Vec::with_capacity(3 * count + 2);
        lines.push(configured_test("//a:t"));
        lines.push(completed("//a:t", true));
        for shard in 1..=count {
            lines.push(test_result_with_identity(
                "//a:t",
                1,
                u32::try_from(shard).expect("shard fits"),
                1,
                &[("test.xml", uri.as_str())],
            ));
        }
        for index in 0..count {
            let label = format!("//f:t{index}");
            lines.push(configured_test(&label));
            lines.push(completed(&label, true));
        }
        lines.join("\n")
    }

    #[test]
    fn a_stream_with_many_results_collects_every_result() {
        const COUNT: usize = 5_000;
        let stream = many_results_stream(COUNT);
        let events = collect_test_events(bep(&stream), || None).expect("events");
        assert_eq!(events.results.len(), COUNT);
        assert_eq!(events.filtered.len(), COUNT);
    }

    #[test]
    fn failed_and_non_test_completions_are_not_filtered() {
        let stream = [
            configured_test("//a:broken"),
            completed("//a:broken", false),
            completed("//a:lib", true),
        ]
        .join("\n");
        let events = collect_test_events(bep(&stream), || None).expect("events");
        assert!(events.filtered.is_empty(), "{:?}", events.filtered);
        assert_eq!(events.unbuilt.len(), 1);
    }

    #[test]
    fn shard_counts_must_not_be_negative() {
        let stream = r#"{"id":{"testSummary":{"label":"//a:t"}},"testSummary":{"shardCount":-1}}"#;
        let err = collect_test_events(bep(stream), || None).expect_err("must fail");
        let reason = err.to_string();
        assert!(reason.contains("testSummary.shardCount"), "{reason}");
        assert!(reason.contains("non-negative"), "{reason}");
    }

    #[test]
    fn aborted_and_aspect_completions_do_not_make_unbuilt_tests() {
        let skipped =
            r#"{"id":{"targetCompleted":{"label":"//a:s"}},"aborted":{"reason":"SKIPPED"}}"#;
        let aspect = r#"{"id":{"targetCompleted":{"label":"//a:t","aspect":"//x:a.bzl%a"}},"completed":{"success":false}}"#;
        let stream = [
            configured_test("//a:s"),
            configured_test("//a:t"),
            skipped.to_owned(),
            aspect.to_owned(),
        ]
        .join("\n");
        let events = collect_test_events(bep(&stream), || None).expect("events");
        assert!(events.unbuilt.is_empty(), "{:?}", events.unbuilt);
        assert_eq!(events.skipped.len(), 1);
    }

    #[test]
    fn rule_language_comes_from_the_rule_kind() {
        assert_eq!(rule_language("rust_test rule"), "rust");
        assert_eq!(rule_language("_zig_forward_test rule"), "zig");
        assert_eq!(rule_language(""), "other");
    }

    #[test]
    fn a_test_result_without_outputs_still_counts() {
        let stream = r#"{"id":{"testResult":{"label":"//a:t"}},"testResult":{"status":"PASSED"}}"#;
        let events = collect_test_events(bep(stream), || None).expect("events");
        assert_eq!(events.results.len(), 1);
        assert_eq!(events.results[0].files, Vec::<TestResultFile>::new());
    }
}
