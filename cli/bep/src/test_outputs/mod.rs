use alloc::collections::{BTreeMap, BTreeSet};
use core::cell::LazyCell;
use core::fmt;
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

pub const NO_COVERAGE_COLLECTOR_TAG: &str = "dx-no-coverage-collector";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TestResultFile {
    pub exec_path: PathBuf,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TestResultRecord {
    pub attempt: u32,
    pub cached: Option<bool>,
    pub configuration: Option<String>,
    pub duration_millis: Option<u64>,
    pub files: Vec<TestResultFile>,
    pub label: String,
    pub run: u32,
    pub shard: u32,
    pub size: Option<String>,
    pub status: Option<String>,
    pub strategy: Option<String>,
    pub timeout_seconds: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TestSummaryRecord {
    pub attempt_count: Option<u64>,
    pub configuration: Option<String>,
    pub label: String,
    pub overall_status: Option<String>,
    pub run_count: Option<u64>,
    pub total_num_cached: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnbuiltTest {
    pub configuration: Option<String>,
    pub label: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TestEvents {
    pub ended: bool,
    pub filtered: Vec<UnbuiltTest>,
    pub gaps: Vec<EventGap>,
    pub no_coverage_collector: BTreeMap<String, String>,
    pub problem: Option<String>,
    pub results: Vec<TestResultRecord>,
    pub skipped: Vec<EventGap>,
    pub summaries: Vec<TestSummaryRecord>,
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
    cached: Option<bool>,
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
    sizes: HashMap<String, String>,
    summaries: Vec<PendingSummary>,
    test_labels: HashSet<String>,
    timeouts: HashMap<String, u64>,
}

fn non_zero(value: i32) -> Option<u64> {
    Some(count(i64::from(value))).filter(|counted| *counted > 0)
}

fn configuration_of(configuration: Option<&ConfigurationId>) -> Option<String> {
    configuration
        .map(|config| config.id.clone())
        .filter(|id| !id.is_empty())
}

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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Finished {
    Failed,
    Flaky,
    Passed,
}

#[must_use]
#[inline]
pub fn finished_test(event: &BuildEvent) -> Option<(&str, Finished)> {
    let Id::TestSummary(ref summary) = *event.id.as_ref()?.id.as_ref()? else {
        return None;
    };
    let status = event
        .payload
        .as_ref()
        .map_or(TestStatus::NoStatus, |payload| {
            if let Payload::TestSummary(ref body) = *payload {
                body.overall_status()
            } else {
                TestStatus::NoStatus
            }
        });
    let finished = match status {
        TestStatus::Passed => Finished::Passed,
        TestStatus::Flaky => Finished::Flaky,
        _ => Finished::Failed,
    };
    Some((summary.label.as_str(), finished))
}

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
        scan.ledger.observe(&event);
        scan_event(&mut scan, event, number)?;
    }
    let pending: Vec<&PendingResult> = scan.pending.iter().collect();
    let results = resolve_results(&scan, &pending, &lazy_locations)?;
    let summaries = summary_records(scan.summaries.iter());
    let events = finish_events(scan, results, summaries);
    Ok((events, stream.tail))
}

// Test events scanned one at a time while Bazel still writes the stream, so a
// live run decodes each event once instead of rereading the whole stream every
// time a test finishes.
#[derive(Default)]
pub struct TestEventScan(TestScan);

impl fmt::Debug for TestEventScan {
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TestEventScan")
            .field("results", &self.0.pending.len())
            .field("summaries", &self.0.summaries.len())
            .finish()
    }
}

impl TestEventScan {
    // `number` is the event's 1-based position in the stream, for errors.
    #[inline]
    pub fn observe(&mut self, event: BuildEvent, number: u64) -> Result<(), BepError> {
        scan_event(&mut self.0, event, number)
    }

    // Run, shard and attempt totals are per label, so resolving only `labels`
    // gives the same records a whole-stream scan gives for them.
    #[inline]
    pub fn events_for<L>(
        &self,
        labels: &BTreeSet<String>,
        locations: L,
    ) -> Result<TestEvents, BepError>
    where
        L: FnOnce() -> Option<OutputLocations>,
    {
        let pending: Vec<&PendingResult> = self
            .0
            .pending
            .iter()
            .filter(|result| labels.contains(&result.label))
            .collect();
        let results = resolve_results(&self.0, &pending, &LazyCell::new(locations))?;
        let summaries = summary_records(
            self.0
                .summaries
                .iter()
                .filter(|summary| labels.contains(&summary.label)),
        );
        Ok(TestEvents {
            results,
            summaries,
            ..TestEvents::default()
        })
    }
}

fn scan_event(scan: &mut TestScan, event: BuildEvent, number: u64) -> Result<(), BepError> {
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
            if let Some(Payload::Completed(ref done)) = completed {
                let seconds = duration_ms(done.test_timeout.as_ref()).div_euclid(1000);
                if seconds > 0 {
                    let _prev = scan.timeouts.insert(target.label.clone(), seconds);
                }
            }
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
    let _size = scan.sizes.insert(
        label.clone(),
        configured.test_size().as_str_name().to_ascii_lowercase(),
    );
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
    let cached_remotely = result
        .execution_info
        .as_ref()
        .is_some_and(|info| info.cached_remotely);
    let strategy = result
        .execution_info
        .map(|info| info.strategy)
        .filter(|strategy| !strategy.is_empty());
    scan.pending.push(PendingResult {
        attempt: index.attempt,
        cached: (result.cached_locally || cached_remotely).then_some(true),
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
    pending: &[&PendingResult],
    locations: &LazyCell<Option<OutputLocations>, L>,
) -> Result<Vec<TestResultRecord>, BepError>
where
    L: FnOnce() -> Option<OutputLocations>,
{
    let run_totals = run_totals(pending);
    let attempt_totals = attempt_totals(pending);
    let shard_maxima = shard_maxima(pending);
    let mut results = Vec::with_capacity(pending.len());
    for &result in pending {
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
            cached: result.cached,
            configuration: result.configuration.clone(),
            duration_millis: result.duration_millis,
            files,
            label: result.label.clone(),
            run: result.run,
            shard: result.shard,
            size: scan.sizes.get(&result.label).cloned(),
            status: result.status.clone(),
            strategy: result.strategy.clone(),
            timeout_seconds: scan.timeouts.get(&result.label).copied(),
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

fn summary_records<'scan>(
    summaries: impl Iterator<Item = &'scan PendingSummary>,
) -> Vec<TestSummaryRecord> {
    let mut records: Vec<TestSummaryRecord> = summaries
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
        sizes: _sizes,
        summaries: _summaries,
        timeouts: _timeouts,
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

fn run_totals<'scan>(pending: &[&'scan PendingResult]) -> HashMap<&'scan str, u32> {
    let mut totals: HashMap<&str, u32> = HashMap::new();
    for &result in pending {
        if result.files.is_empty() {
            continue;
        }
        let seen = totals.entry(result.label.as_str()).or_insert(0);
        *seen = (*seen).max(result.run);
    }
    totals
}

fn attempt_totals<'scan>(pending: &[&'scan PendingResult]) -> HashMap<(&'scan str, u32, u32), u32> {
    let mut totals: HashMap<(&str, u32, u32), u32> = HashMap::new();
    for &result in pending {
        if result.files.is_empty() {
            continue;
        }
        let key = (result.label.as_str(), result.run, result.shard);
        let seen = totals.entry(key).or_insert(0);
        *seen = (*seen).max(result.attempt);
    }
    totals
}

fn shard_maxima<'scan>(pending: &[&'scan PendingResult]) -> HashMap<&'scan str, u32> {
    let mut maxima: HashMap<&str, u32> = HashMap::new();
    for &result in pending {
        if result.files.is_empty() {
            continue;
        }
        let seen = maxima.entry(result.label.as_str()).or_insert(0);
        *seen = (*seen).max(result.shard);
    }
    maxima
}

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
mod tests;
