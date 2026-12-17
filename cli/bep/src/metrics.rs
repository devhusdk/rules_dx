use alloc::collections::BTreeMap;
use std::io::BufRead;
use std::path::PathBuf;

use super::proto::build_event::Payload;
use super::proto::build_event_id::{
    BuildMetricsId, BuildStartedId, Id, OptionsParsedId, UnstructuredCommandLineId,
};
use super::proto::build_metrics::ActionSummary as RawSummary;
use super::proto::{BuildEvent, BuildMetrics};
use super::rc_sources::loaded_rc_files;
use super::{count, duration_ms, visit_kinds};

const DISK_RUNNER: &str = "disk cache hit";

const REMOTE_RUNNER: &str = "remote cache hit";
const TOTAL_RUNNER: &str = "total";
const INTERNAL_RUNNER: &str = "internal";
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ActionSummary {
    pub created: u64,
    pub disk_cache_hits: u64,
    pub executed: u64,
    pub local_cache_hits: u64,
    pub process_kinds: BTreeMap<String, u64>,
    pub process_total: u64,
    pub remote_cache_hits: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MnemonicTime {
    pub cpu_ms: u64,
    pub executed: u64,
    pub mnemonic: String,
}

/// One BEP file's BES results link plus its last `BuildMetrics` event, read
/// both as action counts and as build totals.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RunMetrics {
    pub actions: Option<ActionSummary>,
    pub bes_url: Option<String>,
    pub rc_sources: Option<Vec<PathBuf>>,
    pub totals: Option<BuildTotals>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BuildTotals {
    pub bytes_received: Option<u64>,
    pub critical_path_ms: Option<u64>,
    pub mnemonics: Vec<MnemonicTime>,
    pub peak_heap_bytes: Option<u64>,
    pub wall_ms: Option<u64>,
}

fn last_metrics<R>(reader: R) -> Option<BuildMetrics>
where
    R: BufRead,
{
    let mut found = None;
    let _complete = visit_kinds(reader, &[Id::BuildMetrics(BuildMetricsId {})], |event| {
        if let Some(Payload::BuildMetrics(metrics)) = event.payload {
            found = Some(metrics);
        }
        false
    });
    found
}

#[must_use]
#[inline]
pub fn collect_action_summary<R>(reader: R) -> Option<ActionSummary>
where
    R: BufRead,
{
    last_metrics(reader)?
        .action_summary
        .as_ref()
        .map(parse_summary)
}

#[must_use]
#[inline]
pub fn collect_bes_url<R>(reader: R) -> Option<String>
where
    R: BufRead,
{
    let mut link = BesLink::default();
    let kinds = [
        Id::Started(BuildStartedId {}),
        Id::OptionsParsed(OptionsParsedId {}),
    ];
    let _complete = visit_kinds(reader, &kinds, |event: BuildEvent| {
        if let Some(payload) = event.payload {
            link.visit(payload);
        }
        link.settled
    });
    link.url()
}

/// Reads the BES link and the last `BuildMetrics` event in one pass, so a
/// finished build's file is scanned once for its action counts, results link
/// and build totals instead of once per field.
#[must_use]
#[inline]
pub fn collect_run_metrics<R>(reader: R) -> RunMetrics
where
    R: BufRead,
{
    let mut link = BesLink::default();
    let mut last = None;
    let mut rc_sources = None;
    let kinds = [
        Id::Started(BuildStartedId {}),
        Id::OptionsParsed(OptionsParsedId {}),
        Id::UnstructuredCommandLine(UnstructuredCommandLineId {}),
        Id::BuildMetrics(BuildMetricsId {}),
    ];
    let _complete = visit_kinds(reader, &kinds, |event: BuildEvent| {
        match event.payload {
            Some(Payload::BuildMetrics(metrics)) => last = Some(metrics),
            Some(Payload::UnstructuredCommandLine(command)) => {
                rc_sources = Some(loaded_rc_files(&command.args));
            }
            Some(payload) => link.visit(payload),
            None => {}
        }
        false
    });
    RunMetrics {
        actions: last
            .as_ref()
            .and_then(|metrics| metrics.action_summary.as_ref())
            .map(parse_summary),
        bes_url: link.url(),
        rc_sources,
        totals: last.as_ref().map(parse_totals),
    }
}

#[derive(Default)]
struct BesLink {
    backend: bool,
    results_url: Option<String>,
    settled: bool,
    uuid: Option<String>,
}

impl BesLink {
    /// Takes one `Started` or `OptionsParsed` payload. The first options event
    /// after the invocation id settles the link; later options events must not
    /// rewrite it.
    fn visit(&mut self, payload: Payload) {
        if self.settled {
            return;
        }
        match payload {
            Payload::Started(started) => {
                self.uuid = Some(started.uuid).filter(|id| !id.is_empty());
            }
            Payload::OptionsParsed(options) => {
                for flag in &options.cmd_line {
                    if let Some(value) = flag.strip_prefix("--bes_backend=") {
                        self.backend = !value.is_empty();
                    }
                    if let Some(value) = flag.strip_prefix("--bes_results_url=") {
                        self.results_url = Some(value.to_owned());
                    }
                }
                self.settled = self.uuid.is_some();
            }
            _ => {}
        }
    }

    fn url(self) -> Option<String> {
        let backend = self.backend;
        let base = self
            .results_url
            .filter(|url| backend && is_plain_url(url))?;
        Some(format!("{}/{}", base.trim_end_matches('/'), self.uuid?))
    }
}

fn is_plain_url(url: &str) -> bool {
    (url.starts_with("https://") || url.starts_with("http://"))
        && !url.contains(['@', '?', '#'])
        && !url.contains(char::is_whitespace)
}

#[must_use]
#[inline]
pub fn collect_bytes_received<R>(reader: R) -> Option<u64>
where
    R: BufRead,
{
    collect_build_totals(reader)?.bytes_received
}

#[must_use]
#[inline]
pub fn collect_build_totals<R>(reader: R) -> Option<BuildTotals>
where
    R: BufRead,
{
    last_metrics(reader).map(|metrics| parse_totals(&metrics))
}

fn parse_totals(metrics: &BuildMetrics) -> BuildTotals {
    let mut mnemonics: Vec<MnemonicTime> = metrics
        .action_summary
        .iter()
        .flat_map(|summary| &summary.action_data)
        .map(|row| MnemonicTime {
            cpu_ms: duration_ms(row.user_time.as_ref())
                .saturating_add(duration_ms(row.system_time.as_ref())),
            executed: count(row.actions_executed),
            mnemonic: row.mnemonic.clone(),
        })
        .collect();
    mnemonics.sort_by(|left, right| {
        right
            .cpu_ms
            .cmp(&left.cpu_ms)
            .then_with(|| left.mnemonic.cmp(&right.mnemonic))
    });
    let timing = metrics.timing_metrics.as_ref();
    BuildTotals {
        bytes_received: metrics
            .network_metrics
            .as_ref()
            .and_then(|network| network.system_network_stats.as_ref())
            .map(|stats| stats.bytes_recv),
        critical_path_ms: timing
            .and_then(|times| times.critical_path_time.as_ref())
            .map(|time| duration_ms(Some(time))),
        mnemonics,
        peak_heap_bytes: metrics
            .memory_metrics
            .as_ref()
            .map(|memory| count(memory.peak_post_gc_heap_size))
            .filter(|bytes| *bytes > 0),
        wall_ms: timing
            .map(|times| count(times.wall_time_in_ms))
            .filter(|millis| *millis > 0),
    }
}

fn parse_summary(summary: &RawSummary) -> ActionSummary {
    let mut disk = 0u64;
    let mut remote = 0u64;
    let mut spawned = 0u64;
    let mut kinds = BTreeMap::new();
    let mut total = None;
    for runner in &summary.runner_count {
        let count = count(i64::from(runner.count));
        let name = Some(runner.name.as_str()).filter(|name| !name.is_empty());
        match name {
            Some(TOTAL_RUNNER) => total = Some(count),
            Some(kind) => {
                let seen = kinds.entry(kind.to_owned()).or_insert(0u64);
                *seen = seen.saturating_add(count);
            }
            None => {}
        }
        match name {
            Some(DISK_RUNNER) => disk = disk.saturating_add(count),
            Some(REMOTE_RUNNER) => remote = remote.saturating_add(count),
            Some(TOTAL_RUNNER | INTERNAL_RUNNER) | None => {}
            Some(_) => spawned = spawned.saturating_add(count),
        }
    }
    let process_total = total.unwrap_or_else(|| {
        kinds
            .values()
            .fold(0u64, |sum, count| sum.saturating_add(*count))
    });
    ActionSummary {
        created: count(summary.actions_created),
        disk_cache_hits: disk,
        executed: spawned,
        local_cache_hits: summary
            .action_cache_statistics
            .as_ref()
            .map_or(0, |statistics| count(i64::from(statistics.hits))),
        process_kinds: kinds,
        process_total,
        remote_cache_hits: remote,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture::stream;
    use build_event_stream_proto::duration_proto::google::protobuf::Duration;
    use std::io::Cursor;

    const FULL: &str = r#"{"id":{"buildMetrics":{}},"buildMetrics":{"actionSummary":{"actionsCreated":"12","actionsExecuted":"13","runnerCount":[{"name":"total","count":13},{"name":"internal","count":4},{"name":"disk cache hit","count":2,"execKind":"Remote"},{"name":"remote cache hit","count":3,"execKind":"Remote"},{"name":"linux-sandbox","count":4}],"actionCacheStatistics":{"hits":5,"misses":9}}},"lastMessage":true}"#;

    const STARTED: &str = r#"{"id":{"started":{}},"started":{"uuid":"abc-123"}}"#;

    fn collect(lines: &[&str]) -> Option<ActionSummary> {
        collect_action_summary(stream(&lines.join("\n")))
    }

    #[test]
    fn metrics_reads_action_counts_from_string_int64() {
        let summary = collect(&[r#"{"id":{"started":{}}}"#, FULL]);
        assert_eq!(
            summary,
            Some(ActionSummary {
                created: 12,
                disk_cache_hits: 2,
                executed: 4,
                local_cache_hits: 5,
                process_kinds: [
                    ("disk cache hit", 2),
                    ("internal", 4),
                    ("linux-sandbox", 4),
                    ("remote cache hit", 3),
                ]
                .map(|(kind, count)| (kind.to_owned(), count))
                .into(),
                process_total: 13,
                remote_cache_hits: 3,
            })
        );
    }

    fn options(flags: &[&str]) -> String {
        serde_json::json!({"id": {"optionsParsed": {}}, "optionsParsed": {"cmdLine": flags}})
            .to_string()
    }

    fn bes_url(flags: &[&str]) -> Option<String> {
        collect_bes_url(stream(&[STARTED, &options(flags)].join("\n")))
    }

    #[test]
    fn bes_url_joins_the_results_url_and_invocation_id() {
        let flags = [
            "--bes_backend=grpcs://bes.example.com",
            "--bes_header=x-api-key=hunter2",
            "--bes_results_url=https://app.example.com/invocation/",
        ];
        assert_eq!(
            bes_url(&flags).as_deref(),
            Some("https://app.example.com/invocation/abc-123")
        );
    }

    #[test]
    fn bes_url_joins_with_exactly_one_slash() {
        let backend = "--bes_backend=grpcs://bes.example.com";
        for base in ["https://app.example.com/i", "https://app.example.com/i//"] {
            let flag = format!("--bes_results_url={base}");
            assert_eq!(
                bes_url(&[backend, &flag]).as_deref(),
                Some("https://app.example.com/i/abc-123"),
                "{base}"
            );
        }
    }

    #[test]
    fn bes_url_stops_reading_after_the_options_event() {
        let flags = [
            "--bes_backend=grpcs://bes.example.com",
            "--bes_results_url=https://app.example.com/i/",
        ];
        let late = options(&["--bes_results_url=https://evil.example.com/"]);
        let events = [STARTED, &options(&flags), &late].join("\n");
        assert_eq!(
            collect_bes_url(stream(&events)).as_deref(),
            Some("https://app.example.com/i/abc-123")
        );
    }

    #[test]
    fn bes_url_needs_a_backend_a_plain_url_and_an_invocation_id() {
        let url = "--bes_results_url=https://app.example.com/invocation/";
        assert_eq!(bes_url(&[url]), None);
        assert_eq!(bes_url(&["--bes_backend=", url]), None);
        let backend = "--bes_backend=grpcs://bes.example.com";
        assert_eq!(bes_url(&[backend]), None);
        for secret in [
            "--bes_results_url=https://user:pw@app.example.com/i/",
            "--bes_results_url=https://app.example.com/i/?key=hunter2",
            "--bes_results_url=file:///tmp/",
        ] {
            assert_eq!(bes_url(&[backend, secret]), None, "{secret}");
        }
        let no_id = collect_bes_url(stream(&options(&[backend, url])));
        assert_eq!(no_id, None);
    }

    #[test]
    fn run_metrics_reads_the_link_counts_and_totals_in_one_pass() {
        let flags = [
            "--bes_backend=grpcs://bes.example.com",
            "--bes_results_url=https://app.example.com/i/",
        ];
        let late = options(&["--bes_results_url=https://evil.example.com/"]);
        let events = [STARTED, &options(&flags), &late, FULL].join("\n");
        let metrics = collect_run_metrics(stream(&events));
        assert_eq!(
            metrics.bes_url.as_deref(),
            Some("https://app.example.com/i/abc-123")
        );
        assert_eq!(metrics.actions, collect_action_summary(stream(&events)));
        assert!(metrics.actions.is_some());
        assert_eq!(metrics.totals, collect_build_totals(stream(&events)));
        assert!(metrics.totals.is_some());
        assert_eq!(collect_run_metrics(stream(STARTED)), RunMetrics::default());
    }

    #[test]
    fn run_metrics_lists_the_rc_files_a_build_loaded_without_other_arguments() {
        let line = r#"{"id":{"unstructuredCommandLine":{}},"unstructuredCommandLine":{"args":["bazel","--rc_source=client","--client_env=TOKEN=y","--rc_source=/w/test.rc","test","//a"]}}"#;
        let metrics = collect_run_metrics(stream(&[STARTED, line, FULL].join("\n")));
        assert_eq!(metrics.rc_sources, Some(vec![PathBuf::from("/w/test.rc")]));
        assert!(metrics.actions.is_some());
    }

    fn bep_with_runners(runners: &str) -> String {
        format!(
            r#"{{"id":{{"buildMetrics":{{}}}},"buildMetrics":{{"actionSummary":{{"runnerCount":[{runners}]}}}}}}"#
        )
    }

    #[test]
    fn metrics_reads_every_process_kind_of_the_summary_line() {
        let line = bep_with_runners(
            r#"{"name":"total","count":1234},{"name":"disk cache hit","count":500},{"name":"remote cache hit","count":300},{"name":"internal","count":20},{"name":"linux-sandbox","count":300},{"name":"darwin-sandbox","count":50},{"name":"local","count":30},{"name":"worker","count":34}"#,
        );
        let summary = collect_action_summary(stream(&line)).expect("summary");
        assert_eq!(summary.process_total, 1234);
        let kinds: Vec<(&str, u64)> = summary
            .process_kinds
            .iter()
            .map(|(kind, count)| (kind.as_str(), *count))
            .collect();
        assert_eq!(
            kinds,
            [
                ("darwin-sandbox", 50),
                ("disk cache hit", 500),
                ("internal", 20),
                ("linux-sandbox", 300),
                ("local", 30),
                ("remote cache hit", 300),
                ("worker", 34),
            ]
        );
    }

    #[test]
    fn metrics_sums_the_kinds_when_total_is_missing() {
        let line = bep_with_runners(
            r#"{"name":"internal","count":4},{"name":"worker","count":3},{"name":"worker","count":1}"#,
        );
        let summary = collect_action_summary(stream(&line)).expect("summary");
        assert_eq!(summary.process_total, 8);
        assert_eq!(summary.process_kinds.get("worker"), Some(&4));
    }

    #[test]
    fn metrics_reads_bytes_received_from_network_stats() {
        let line = r#"{"id":{"buildMetrics":{}},"buildMetrics":{"networkMetrics":{"systemNetworkStats":{"bytesRecv":"2048"}}}}"#;
        assert_eq!(collect_bytes_received(stream(line)), Some(2048));
        assert_eq!(collect_bytes_received(stream(FULL)), None);
    }

    #[test]
    fn metrics_reads_totals_and_orders_mnemonics_by_cpu_time() {
        let line = r#"{"id":{"buildMetrics":{}},"buildMetrics":{"timingMetrics":{"wallTimeInMs":"4200","criticalPathTime":"3.500s"},"memoryMetrics":{"peakPostGcHeapSize":"1048576"},"actionSummary":{"actionData":[{"mnemonic":"Genrule","actionsExecuted":"1","userTime":"0.010s","systemTime":"0.005s"},{"mnemonic":"CppCompile","actionsExecuted":"7","userTime":"0.900s","systemTime":"0.100s"}]}}}"#;
        let totals = collect_build_totals(stream(line)).expect("totals");
        assert_eq!(totals.wall_ms, Some(4200));
        assert_eq!(totals.peak_heap_bytes, Some(0x10_0000));
        assert_eq!(totals.critical_path_ms, Some(3500));
        assert_eq!(totals.mnemonics[0].mnemonic, "CppCompile");
        assert_eq!(totals.mnemonics[0].executed, 7);
        assert_eq!(totals.mnemonics[0].cpu_ms, 1000);
        assert_eq!(totals.mnemonics[1].cpu_ms, 15);
        assert_eq!(collect_build_totals(stream(STARTED)), None);
    }

    #[test]
    fn durations_round_down_to_whole_milliseconds() {
        let ms = |seconds, nanos| duration_ms(Some(&Duration { seconds, nanos }));
        assert_eq!(ms(12i64, 0i32), 12_000);
        assert_eq!(ms(1i64, 250_999_999i32), 1250);
        assert_eq!(ms(0i64, 1000i32), 0);
        assert_eq!(ms(-1i64, 0i32), 0);
        assert_eq!(duration_ms(None), 0);
    }

    #[test]
    fn metrics_accepts_numeric_int64_action_counts() {
        let line = r#"{"id":{"buildMetrics":{}},"buildMetrics":{"actionSummary":{"actionsCreated":7,"actionsExecuted":6,"runnerCount":[{"name":"local","count":6}],"actionCacheStatistics":{"hits":1}}}}"#;
        let summary = collect(&[line]).expect("summary");
        assert_eq!(summary.created, 7);
        assert_eq!(summary.executed, 6);
        assert_eq!(summary.local_cache_hits, 1);
    }

    #[test]
    fn metrics_without_event_has_no_action_counts() {
        assert_eq!(collect(&[STARTED]), None);
        assert_eq!(collect(&[]), None);
    }

    #[test]
    fn metrics_bare_last_message_has_no_action_counts() {
        assert_eq!(
            collect(&[r#"{"id":{"buildMetrics":{}},"lastMessage":true}"#]),
            None
        );
    }

    #[test]
    fn metrics_matches_runner_names_exactly_for_action_counts() {
        let line = r#"{"id":{"buildMetrics":{}},"buildMetrics":{"actionSummary":{"actionsExecuted":"10","runnerCount":[{"name":"disk cache hits","count":4},{"name":"Remote cache hit","count":4},{"name":"remote cache hit","count":1}]}}}"#;
        let summary = collect(&[line]).expect("summary");
        assert_eq!(summary.disk_cache_hits, 0);
        assert_eq!(summary.remote_cache_hits, 1);
        assert_eq!(summary.executed, 8);
    }

    #[test]
    fn metrics_count_negative_action_counts_as_none() {
        let line = r#"{"id":{"buildMetrics":{}},"buildMetrics":{"actionSummary":{"actionsCreated":"-2","runnerCount":[{"name":"local","count":-5},{"name":"remote","count":1},{"name":"disk cache hit","count":3}]}}}"#;
        let summary = collect(&[line]).expect("summary");
        assert_eq!(summary.created, 0);
        assert_eq!(summary.executed, 1);
        assert_eq!(summary.disk_cache_hits, 3);
    }

    #[test]
    fn metrics_does_not_count_internal_actions_as_executed() {
        let internal_only = r#"{"id":{"buildMetrics":{}},"buildMetrics":{"actionSummary":{"actionsCreated":"2400","actionsExecuted":"2015","runnerCount":[{"name":"total","count":2015},{"name":"internal","count":2015}]}}}"#;
        let summary = collect(&[internal_only]).expect("summary");
        assert_eq!(summary.created, 2400);
        assert_eq!(summary.executed, 0);
        let with_tests = r#"{"id":{"buildMetrics":{}},"buildMetrics":{"actionSummary":{"actionsExecuted":"2015","runnerCount":[{"name":"total","count":2015},{"name":"internal","count":2005},{"name":"remote cache hit","count":2},{"name":"linux-sandbox","count":5,"execKind":"Local"},{"name":"remote","count":3,"execKind":"Remote"}]}}}"#;
        let tested = collect(&[with_tests]).expect("summary");
        assert_eq!(tested.executed, 8);
        assert_eq!(tested.remote_cache_hits, 2);
    }

    fn encoded(lines: &[&str]) -> Vec<u8> {
        stream(&lines.join("\n")).into_inner()
    }

    fn cut_after(lines: &[&str]) -> Cursor<Vec<u8>> {
        let mut bytes = encoded(lines);
        let _last = bytes.pop();
        Cursor::new(bytes)
    }

    #[test]
    fn metrics_skips_a_cut_off_metrics_event() {
        assert_eq!(collect_action_summary(cut_after(&[STARTED, FULL])), None);
        assert!(collect_action_summary(cut_after(&[FULL, FULL])).is_some());
        assert_eq!(collect_build_totals(cut_after(&[STARTED, FULL])), None);
    }

    #[test]
    fn metrics_ignores_other_events_naming_build_metrics() {
        let line = r#"{"id":{"progress":{}},"progress":{"stderr":"\"buildMetrics\""}}"#;
        assert_eq!(collect(&[line]), None);
    }

    #[test]
    fn metrics_skips_a_cut_off_bytes_received_event() {
        let line = r#"{"id":{"buildMetrics":{}},"buildMetrics":{"networkMetrics":{"systemNetworkStats":{"bytesRecv":"7"}}}}"#;
        assert_eq!(collect_bytes_received(cut_after(&[line])), None);
        assert_eq!(collect_bytes_received(cut_after(&[line, line])), Some(7));
    }

    fn after_undecodable(line: &str) -> Cursor<Vec<u8>> {
        let mut bytes = vec![0x02, 0xff, 0xfe];
        bytes.extend(encoded(&[line]));
        Cursor::new(bytes)
    }

    #[test]
    fn an_undecodable_event_does_not_hide_later_metrics() {
        assert!(collect_action_summary(after_undecodable(FULL)).is_some());
        assert!(collect_build_totals(after_undecodable(FULL)).is_some());
        let recv = r#"{"id":{"buildMetrics":{}},"buildMetrics":{"networkMetrics":{"systemNetworkStats":{"bytesRecv":"7"}}}}"#;
        assert_eq!(collect_bytes_received(after_undecodable(recv)), Some(7));
    }
}
