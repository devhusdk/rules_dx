use super::{
    ArtifactReader, BTreeMap, Candidate, Evidence, JunitCase, NoticeEvent, OutputMode, Path,
    ReportError, SOURCES_OUTPUT_GROUP, SourceManifest, Summaries, TestCase, TestEvents,
    TestOutcome, TestResultFile, TestResultRecord, Write, account_stream, attach_log,
    collect_output_account, emit_built, evidence_gap, final_coverage_attempts, is_coverage_file,
    is_coverage_output, notice_event, outcome_for, parse_cases, parse_source_manifest, read_lcov,
    read_or_record, result_where, stable_exec_path, tally_cases,
};
use alloc::collections::BTreeSet;
use core::num::NonZeroUsize;
use core::{mem, str};
use dx_error::code::ErrorCode;
use dx_error::notice::NoticeCode;
use dx_exec_core::failure::report_problems;
use dx_lcov::{LcovFiles, merge_lcov_files};
use dx_source_stamp::par_map;
use std::io;
use std::thread;

pub(super) const SOURCES_ASPECT_SUFFIX: &str = "coverage_sources.bzl%dx_coverage_sources_aspect";

#[derive(Default)]
pub(super) struct Sources {
    pub(super) candidate: Option<Candidate>,
    pub(super) collector: Option<String>,
    pub(super) invalid: Vec<String>,
    pub(super) manifests: Vec<SourceManifest>,
    pub(super) missing: Vec<String>,
    pub(super) tracked_unavailable: Option<String>,
}

struct TestXml {
    cases: Result<Vec<JunitCase>, ReportError>,
    lossy: bool,
}

#[derive(Default)]
pub(super) struct Collected {
    pub(super) empty_coverage: usize,
    pub(super) follow_on: bool,
    pub(super) gap: Option<String>,
    pub(super) lcov: LcovFiles,
    pub(super) no_collector: Vec<(String, String)>,
    pub(super) reported: Vec<TestOutcome>,
    pub(super) sources: Sources,
    pub(super) suites: Vec<(String, Vec<JunitCase>)>,
}

pub(super) fn collect_sources(bep: &Path, workspace: &Path, excluded: &[String]) -> Sources {
    let mut sources = Sources {
        collector: dx_bep::stream_build_tool_version(bep)
            .ok()
            .flatten()
            .map(|version| format!("bazel {version}")),
        ..Sources::default()
    };
    let account = match collect_output_account(bep, SOURCES_OUTPUT_GROUP, workspace) {
        Ok(account) => account,
        Err(error) => {
            sources
                .missing
                .push(format!("coverage source manifests are unreadable: {error}"));
            return sources;
        }
    };
    let excluded: BTreeSet<&str> = excluded.iter().map(String::as_str).collect();
    for target in &account.targets {
        let reports_sources = target
            .aspect
            .as_deref()
            .is_some_and(|aspect| aspect.ends_with(SOURCES_ASPECT_SUFFIX));
        if !reports_sources || excluded.contains(target.label.as_str()) {
            continue;
        }
        if !target.success || target.incomplete {
            sources.missing.push(format!(
                "{} did not report its coverage source manifest",
                target.label
            ));
            continue;
        }
        for artifact in &target.artifacts {
            match parse_source_manifest(&String::from_utf8_lossy(&artifact.bytes)) {
                Ok(manifest) => sources.manifests.push(manifest),
                Err(error) => sources.invalid.push(format!(
                    "invalid coverage source manifest {}: {error}",
                    stable_exec_path(&artifact.exec_path)
                )),
            }
        }
    }
    sources
}

fn test_xml_files(result: &TestResultRecord) -> impl Iterator<Item = &TestResultFile> {
    result.files.iter().filter(|file| file.name == "test.xml")
}

fn read_test_xml(
    result: &TestResultRecord,
    reader: &(dyn ArtifactReader + Sync),
) -> Vec<io::Result<TestXml>> {
    test_xml_files(result)
        .map(|file| {
            reader.read_artifact(&file.exec_path).map(|bytes| TestXml {
                cases: parse_cases(result, &bytes),
                lossy: str::from_utf8(&bytes).is_err(),
            })
        })
        .collect()
}

enum CoverageFile {
    Document,
    Empty,
    Invalid(ReportError),
}

fn required_coverage<'a>(
    result: &'a TestResultRecord,
    finals: &BTreeMap<(&str, u32, u32, &str), u32>,
) -> Vec<&'a TestResultFile> {
    result
        .files
        .iter()
        .filter(|file| {
            let key = (
                result.label.as_str(),
                result.run,
                result.shard,
                file.name.as_str(),
            );
            is_coverage_output(&file.name)
                && finals
                    .get(&key)
                    .is_some_and(|attempt| result.attempt >= *attempt)
        })
        .collect()
}

fn read_coverage(
    file: &TestResultFile,
    reader: &(dyn ArtifactReader + Sync),
    lcov: &mut LcovFiles,
) -> io::Result<CoverageFile> {
    reader
        .read_artifact(&file.exec_path)
        .map(|bytes| match read_lcov(&bytes) {
            Ok(files) => {
                merge_lcov_files(lcov, files);
                CoverageFile::Document
            }
            Err(_) if bytes.iter().all(u8::is_ascii_whitespace) => CoverageFile::Empty,
            Err(error) => CoverageFile::Invalid(error),
        })
}

type ReadResult = (Vec<io::Result<TestXml>>, Vec<io::Result<CoverageFile>>);

fn read_chunk(
    chunk: &[TestResultRecord],
    finals: &BTreeMap<(&str, u32, u32, &str), u32>,
    reader: &(dyn ArtifactReader + Sync),
) -> (LcovFiles, Vec<ReadResult>) {
    let mut lcov = LcovFiles::new();
    let read = chunk
        .iter()
        .map(|result| {
            let coverage = required_coverage(result, finals)
                .into_iter()
                .map(|file| read_coverage(file, reader, &mut lcov))
                .collect();
            (read_test_xml(result, reader), coverage)
        })
        .collect();
    (lcov, read)
}

fn tally_test_xml(
    result: &TestResultRecord,
    xmls: Vec<io::Result<TestXml>>,
    outcome: &mut TestOutcome,
    evidence: &mut Evidence,
    err: &mut dyn Write,
) -> Vec<JunitCase> {
    let mut suite: Vec<JunitCase> = Vec::new();
    for (file, read) in test_xml_files(result).zip(xmls) {
        let where_ = result_where(
            &result.label,
            &file.name,
            result.run,
            result.shard,
            result.attempt,
        );
        let Some(xml) = read_or_record(read, file, &where_, outcome, evidence) else {
            continue;
        };
        match xml.cases {
            Ok(cases) => {
                if xml.lossy {
                    dx_output::write_stderr(
                        err,
                        format_args!(
                            "dx: warning: {where_} has invalid UTF-8; replaced invalid bytes\n"
                        ),
                    );
                }
                outcome.artifacts_collected += 1;
                let mut cases_seen: Vec<TestCase> = mem::take(&mut outcome.cases);
                tally_cases(outcome, &cases, &mut cases_seen);
                outcome.cases = cases_seen;
                suite.extend(cases);
            }
            Err(error) => {
                outcome.artifacts_invalid += 1;
                evidence.record(format!(
                    "invalid {where_} at {}: {error}",
                    stable_exec_path(&file.exec_path)
                ));
            }
        }
    }
    suite
}

fn close_outcome(outcome: &mut TestOutcome, result: &TestResultRecord) {
    if outcome.evidence_complete && outcome.outcome == "passed" && outcome.cases_total == Some(0) {
        "no_cases".clone_into(&mut outcome.outcome);
    }
    attach_log(outcome, result);
}

pub(super) fn collect_test_xml(
    events: &TestEvents,
    summaries: &Summaries<'_>,
    reader: &(dyn ArtifactReader + Sync),
    mut evidence: Evidence,
    all_filtered: bool,
    err: &mut dyn Write,
) -> Collected {
    let mut grouped: BTreeMap<String, Vec<JunitCase>> = BTreeMap::new();
    let mut reported: Vec<TestOutcome> = Vec::new();
    let read = par_map(&events.results, |result| read_test_xml(result, reader));
    for (result, xmls) in events.results.iter().zip(read) {
        let mut outcome = outcome_for(result, summaries);
        let reports = xmls.len();
        let suite = tally_test_xml(result, xmls, &mut outcome, &mut evidence, err);
        if outcome.artifacts_collected > 0 {
            grouped
                .entry(result.label.clone())
                .or_default()
                .extend(suite);
        }
        if reports == 0 {
            outcome.artifacts_missing += 1;
            evidence.record(format!(
                "{} was not reported",
                result_where(
                    &result.label,
                    "test.xml",
                    result.run,
                    result.shard,
                    result.attempt
                )
            ));
        }
        outcome.evidence_complete = outcome.artifacts_collected > 0
            && outcome.artifacts_missing == 0
            && outcome.artifacts_invalid == 0;
        close_outcome(&mut outcome, result);
        reported.push(outcome);
    }
    account_stream(events, &mut evidence, &mut reported);
    let exempt = all_filtered
        || events.results.is_empty() && (!events.skipped.is_empty() || !events.filtered.is_empty());
    let gap = evidence_gap(
        grouped.is_empty() && !exempt,
        &evidence,
        "no test.xml artifacts were reported",
    );
    Collected {
        suites: grouped.into_iter().collect(),
        reported,
        follow_on: evidence.all_follow_on(),
        gap,
        ..Collected::default()
    }
}

pub(super) fn collect_lcov(
    events: &TestEvents,
    summaries: &Summaries<'_>,
    reader: &(dyn ArtifactReader + Sync),
    mut evidence: Evidence,
    sources: Sources,
    err: &mut dyn Write,
) -> Collected {
    let finals = final_coverage_attempts(&events.results);
    let mut lcov = LcovFiles::new();
    let mut reported: Vec<TestOutcome> = Vec::new();
    let mut empty_reports = 0usize;
    let workers = thread::available_parallelism().map_or(1, NonZeroUsize::get);
    let size = events.results.len().div_ceil(workers).max(1);
    let chunks: Vec<&[TestResultRecord]> = events.results.chunks(size).collect();
    let mut parsed = Vec::with_capacity(events.results.len());
    for (files, read) in par_map(&chunks, |chunk| read_chunk(chunk, &finals, reader)) {
        merge_lcov_files(&mut lcov, files);
        parsed.extend(read);
    }
    for (result, (xmls, coverage)) in events.results.iter().zip(parsed) {
        let required = required_coverage(result, &finals);
        if result.files.iter().any(is_coverage_file) && required.is_empty() {
            continue;
        }
        let mut outcome = outcome_for(result, summaries);
        for (file, read) in required.into_iter().zip(coverage) {
            let where_ = result_where(
                &result.label,
                &file.name,
                result.run,
                result.shard,
                result.attempt,
            );
            match read_or_record(read, file, &where_, &mut outcome, &mut evidence) {
                Some(CoverageFile::Document) => outcome.artifacts_collected += 1,
                Some(CoverageFile::Empty) => {
                    outcome.artifacts_collected += 1;
                    empty_reports += 1;
                }
                Some(CoverageFile::Invalid(error)) => {
                    outcome.artifacts_invalid += 1;
                    evidence.record(format!(
                        "invalid {where_} at {}: {error}",
                        stable_exec_path(&file.exec_path)
                    ));
                }
                None => {}
            }
        }
        let _suite = tally_test_xml(result, xmls, &mut outcome, &mut evidence, err);
        outcome.evidence_complete =
            outcome.artifacts_missing == 0 && outcome.artifacts_invalid == 0;
        close_outcome(&mut outcome, result);
        reported.push(outcome);
    }
    account_stream(events, &mut evidence, &mut reported);
    for problem in &sources.missing {
        evidence.record(problem.clone());
    }
    let no_collector = no_collector_labels(events);
    let empty_coverage = if lcov.is_empty()
        && empty_reports > 0
        && reported.iter().all(|outcome| {
            matches!(
                outcome.outcome.as_str(),
                "passed" | "passed_after_retry" | "no_cases"
            )
        }) {
        reported.len()
    } else {
        0
    };
    let gap = evidence_gap(
        lcov.is_empty() && no_collector.is_empty() && empty_coverage == 0,
        &evidence,
        "no coverage.dat artifacts were reported",
    );
    Collected {
        empty_coverage,
        follow_on: evidence.all_follow_on(),
        gap,
        lcov,
        no_collector,
        reported,
        sources,
        ..Collected::default()
    }
}

pub(super) fn announce_empty_coverage(
    output: OutputMode,
    out: &mut dyn Write,
    err: &mut dyn Write,
    tests: usize,
) -> Result<(), i32> {
    if tests == 0 {
        return Ok(());
    }
    let noun = if tests == 1 { "test" } else { "tests" };
    let message = format!("{tests} {noun} passed and wrote only empty coverage reports");
    if output == OutputMode::Json {
        emit_built(
            out,
            notice_event(&NoticeEvent::info(NoticeCode::CoverageEmpty, message)),
        )
    } else {
        dx_output::write_stderr(
            err,
            format_args!("dx: {}: {message}\n", NoticeCode::CoverageEmpty.name()),
        );
        Ok(())
    }
}

pub(super) fn no_collector_labels(events: &TestEvents) -> Vec<(String, String)> {
    let mut tests: Vec<(String, String)> = events
        .results
        .iter()
        .filter_map(|result| {
            let language = events.no_coverage_collector.get(&result.label)?;
            Some((result.label.clone(), language.clone()))
        })
        .collect();
    tests.sort();
    tests.dedup();
    tests
}

pub(super) fn announce_no_collector(
    output: OutputMode,
    out: &mut dyn Write,
    err: &mut dyn Write,
    tests: &[(String, String)],
    strict: bool,
) -> Result<bool, i32> {
    if !strict {
        let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
        for entry in tests {
            let language = &entry.1;
            *counts.entry(language.as_str()).or_default() += 1;
        }
        for (language, count) in counts {
            let noun = if count == 1 { "test" } else { "tests" };
            let message =
                format!("{count} {language} {noun} ran without coverage: no coverage collector");
            if output == OutputMode::Json {
                emit_built(
                    out,
                    notice_event(&NoticeEvent::info(ErrorCode::NoCoverageCollector, message)),
                )?;
            } else {
                dx_output::write_stderr(err, format_args!("dx: {message}\n"));
            }
        }
        return Ok(true);
    }
    let messages: Vec<String> = tests
        .iter()
        .map(|entry| format!("no coverage collector for {}", entry.0))
        .collect();
    if output == OutputMode::Json {
        for message in &messages {
            emit_built(
                out,
                dx_output::error_event(ErrorCode::NoCoverageCollector, message, None, None, None),
            )?;
        }
    } else {
        report_problems(err, ErrorCode::NoCoverageCollector, &messages);
    }
    Ok(tests.is_empty())
}
