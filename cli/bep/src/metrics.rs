use alloc::collections::BTreeMap;
use std::io::BufRead;

use serde_json::Value;

const DISK_RUNNER: &str = "disk cache hit";

const REMOTE_RUNNER: &str = "remote cache hit";
const TOTAL_RUNNER: &str = "total";
const INTERNAL_RUNNER: &str = "internal";
#[derive(Debug, Clone, Default, PartialEq, Eq)]
/// Action summary.
pub struct ActionSummary {
    /// The created.
    pub created: u64,
    /// The disk cache hits.
    pub disk_cache_hits: u64,
    /// The executed.
    pub executed: u64,
    /// The local cache hits.
    pub local_cache_hits: u64,
    /// The process count by kind, as in Bazel's process summary line.
    pub process_kinds: BTreeMap<String, u64>,
    /// The total process count of Bazel's process summary line.
    pub process_total: u64,
    /// The remote cache hits.
    pub remote_cache_hits: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
/// Mnemonic time.
pub struct MnemonicTime {
    /// The cpu ms.
    pub cpu_ms: u64,
    /// The executed.
    pub executed: u64,
    /// The mnemonic.
    pub mnemonic: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
/// Build totals.
pub struct BuildTotals {
    /// The critical path ms.
    pub critical_path_ms: Option<u64>,
    /// The mnemonics.
    pub mnemonics: Vec<MnemonicTime>,
    /// The peak heap bytes.
    pub peak_heap_bytes: Option<u64>,
    /// The wall ms.
    pub wall_ms: Option<u64>,
}

/// Collect action summary.
#[must_use]
#[inline]
pub fn collect_action_summary<R>(reader: R) -> Option<ActionSummary>
where
    R: BufRead,
{
    let mut found = None;
    for line in crate::readable_lines(reader) {
        if !line.contains("\"buildMetrics\"") {
            continue;
        }
        let Ok(event) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        if event.pointer("/id/buildMetrics").is_none() {
            continue;
        }
        if let Some(summary) = event.pointer("/buildMetrics/actionSummary") {
            found = Some(parse_summary(summary));
        }
    }
    found
}

/// The BES results URL of the build, such as `https://app.example.com/invocation/<uuid>`.
///
/// Built from the `--bes_results_url` flag and the invocation id, and only when a
/// `--bes_backend` is set. Header flags are never read.
#[must_use]
#[inline]
pub fn collect_bes_url<R>(reader: R) -> Option<String>
where
    R: BufRead,
{
    let mut uuid = None;
    let mut results_url = None;
    let mut backend = false;
    for line in crate::readable_lines(reader) {
        let started = line.contains("\"started\"");
        if !started && !line.contains("\"optionsParsed\"") {
            continue;
        }
        let Ok(event) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        if started && event.pointer("/id/started").is_some() {
            uuid = event
                .pointer("/started/uuid")
                .and_then(Value::as_str)
                .filter(|id| !id.is_empty())
                .map(str::to_owned);
        }
        if let Some(flags) = event
            .pointer("/optionsParsed/cmdLine")
            .and_then(Value::as_array)
        {
            for flag in flags.iter().filter_map(Value::as_str) {
                if let Some(value) = flag.strip_prefix("--bes_backend=") {
                    backend = !value.is_empty();
                }
                if let Some(value) = flag.strip_prefix("--bes_results_url=") {
                    results_url = Some(value.to_owned());
                }
            }
            // `started` and `optionsParsed` open the stream, so the rest is not read.
            if uuid.is_some() {
                break;
            }
        }
    }
    let base = results_url.filter(|url| backend && is_plain_url(url))?;
    Some(format!("{}/{}", base.trim_end_matches('/'), uuid?))
}

fn is_plain_url(url: &str) -> bool {
    (url.starts_with("https://") || url.starts_with("http://"))
        && !url.contains(['@', '?', '#'])
        && !url.contains(char::is_whitespace)
}

/// Collect bytes received.
#[must_use]
#[inline]
pub fn collect_bytes_received<R>(reader: R) -> Option<u64>
where
    R: BufRead,
{
    let mut found = None;
    for line in crate::readable_lines(reader) {
        if !line.contains("\"bytesRecv\"") {
            continue;
        }
        let Ok(event) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        if let Some(bytes) =
            event.pointer("/buildMetrics/networkMetrics/systemNetworkStats/bytesRecv")
        {
            found = Some(count_of(Some(bytes)));
        }
    }
    found
}

/// Collect build totals.
#[must_use]
#[inline]
pub fn collect_build_totals<R>(reader: R) -> Option<BuildTotals>
where
    R: BufRead,
{
    let mut found = None;
    for line in crate::readable_lines(reader) {
        if !line.contains("\"buildMetrics\"") {
            continue;
        }
        let Ok(event) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        let Some(metrics) = event.get("buildMetrics") else {
            continue;
        };
        found = Some(parse_totals(metrics));
    }
    found
}

fn parse_totals(metrics: &Value) -> BuildTotals {
    let present = |pointer: &str| metrics.pointer(pointer).map(|value| count_of(Some(value)));
    let mut mnemonics: Vec<MnemonicTime> = metrics
        .pointer("/actionSummary/actionData")
        .and_then(Value::as_array)
        .map(|rows| {
            rows.iter()
                .map(|row| MnemonicTime {
                    cpu_ms: duration_ms(row.get("userTime"))
                        .saturating_add(duration_ms(row.get("systemTime"))),
                    executed: count_of(row.get("actionsExecuted")),
                    mnemonic: row
                        .get("mnemonic")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_owned(),
                })
                .collect()
        })
        .unwrap_or_default();
    mnemonics.sort_by(|left, right| {
        right
            .cpu_ms
            .cmp(&left.cpu_ms)
            .then_with(|| left.mnemonic.cmp(&right.mnemonic))
    });
    BuildTotals {
        critical_path_ms: metrics
            .pointer("/timingMetrics/criticalPathTime")
            .map(|value| duration_ms(Some(value))),
        mnemonics,
        peak_heap_bytes: present("/memoryMetrics/peakPostGcHeapSize"),
        wall_ms: present("/timingMetrics/wallTimeInMs"),
    }
}

fn parse_summary(summary: &Value) -> ActionSummary {
    let mut disk = 0u64;
    let mut remote = 0u64;
    let mut spawned = 0u64;
    let mut kinds = BTreeMap::new();
    let mut total = None;
    if let Some(runners) = summary.get("runnerCount").and_then(Value::as_array) {
        for runner in runners {
            let count = count_of(runner.get("count"));
            let name = runner.get("name").and_then(Value::as_str);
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
    }
    let process_total = total.unwrap_or_else(|| {
        kinds
            .values()
            .fold(0u64, |sum, count| sum.saturating_add(*count))
    });
    ActionSummary {
        created: count_of(summary.get("actionsCreated")),
        disk_cache_hits: disk,
        executed: spawned,
        local_cache_hits: count_of(summary.pointer("/actionCacheStatistics/hits")),
        process_kinds: kinds,
        process_total,
        remote_cache_hits: remote,
    }
}

fn duration_ms(value: Option<&Value>) -> u64 {
    let Some(text) = value.and_then(Value::as_str) else {
        return 0;
    };
    let Some(seconds) = text.strip_suffix('s') else {
        return 0;
    };
    let (whole_text, fraction) = seconds.split_once('.').unwrap_or((seconds, ""));
    let Ok(whole) = whole_text.parse::<u64>() else {
        return 0;
    };
    if !fraction.bytes().all(|byte| byte.is_ascii_digit()) {
        return 0;
    }
    let millis: String = fraction.chars().chain("000".chars()).take(3).collect();
    whole
        .saturating_mul(1000)
        .saturating_add(millis.parse().unwrap_or(0))
}

fn count_of(value: Option<&Value>) -> u64 {
    value.map_or(0, |inner| match inner.as_str() {
        Some(text) => text.parse().unwrap_or(0),
        None => inner.as_u64().unwrap_or(0),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const FULL: &str = r#"{"id":{"buildMetrics":{}},"buildMetrics":{"actionSummary":{"actionsCreated":"12","actionsExecuted":"13","runnerCount":[{"name":"total","count":13},{"name":"internal","count":4},{"name":"disk cache hit","count":2,"execKind":"Remote"},{"name":"remote cache hit","count":3,"execKind":"Remote"},{"name":"linux-sandbox","count":4}],"actionCacheStatistics":{"hits":5,"misses":9}}},"lastMessage":true}"#;

    const STARTED: &str = r#"{"id":{"started":{}},"started":{"uuid":"abc-123"}}"#;

    fn collect(lines: &[&str]) -> Option<ActionSummary> {
        collect_action_summary(lines.join("\n").as_bytes())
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
        collect_bes_url([STARTED, &options(flags)].join("\n").as_bytes())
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
        let stream = [STARTED, &options(&flags), &late].join("\n");
        assert_eq!(
            collect_bes_url(stream.as_bytes()).as_deref(),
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
        let no_id = collect_bes_url(options(&[backend, url]).as_bytes());
        assert_eq!(no_id, None);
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
        let summary = collect_action_summary(line.as_bytes()).expect("summary");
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
        let summary = collect_action_summary(line.as_bytes()).expect("summary");
        assert_eq!(summary.process_total, 8);
        assert_eq!(summary.process_kinds.get("worker"), Some(&4));
    }

    #[test]
    fn metrics_reads_bytes_received_from_network_stats() {
        let line = r#"{"id":{"buildMetrics":{}},"buildMetrics":{"networkMetrics":{"systemNetworkStats":{"bytesRecv":"2048"}}}}"#;
        assert_eq!(collect_bytes_received(line.as_bytes()), Some(2048));
        assert_eq!(collect_bytes_received(FULL.as_bytes()), None);
    }

    #[test]
    fn metrics_reads_totals_and_orders_mnemonics_by_cpu_time() {
        let line = r#"{"id":{"buildMetrics":{}},"buildMetrics":{"timingMetrics":{"wallTimeInMs":"4200","criticalPathTime":"3.500s"},"memoryMetrics":{"peakPostGcHeapSize":"1048576"},"actionSummary":{"actionData":[{"mnemonic":"Genrule","actionsExecuted":"1","userTime":"0.010s","systemTime":"0.005s"},{"mnemonic":"CppCompile","actionsExecuted":"7","userTime":"0.900s","systemTime":"0.100s"}]}}}"#;
        let totals = collect_build_totals(line.as_bytes()).expect("totals");
        assert_eq!(totals.wall_ms, Some(4200));
        assert_eq!(totals.peak_heap_bytes, Some(0x10_0000));
        assert_eq!(totals.critical_path_ms, Some(3500));
        assert_eq!(totals.mnemonics[0].mnemonic, "CppCompile");
        assert_eq!(totals.mnemonics[0].executed, 7);
        assert_eq!(totals.mnemonics[0].cpu_ms, 1000);
        assert_eq!(totals.mnemonics[1].cpu_ms, 15);
        assert_eq!(
            collect_build_totals(br#"{"id":{"started":{}}}"#.as_slice()),
            None
        );
    }

    #[test]
    fn metrics_reads_durations_in_whole_seconds_and_ignores_garbage() {
        let text = |value: &str| duration_ms(Some(&Value::String(value.to_owned())));
        assert_eq!(text("12s"), 12_000);
        assert_eq!(text("1.250s"), 1250);
        assert_eq!(text("0.000001s"), 0);
        for bad in ["", "s", "12", "1.2.3s", "-1s", "abcs", "1.x5s"] {
            assert_eq!(text(bad), 0, "{bad}");
        }
        assert_eq!(duration_ms(None), 0);
    }

    #[test]
    fn metrics_accepts_numeric_int64_action_counts() {
        let line = r#"{"id":{"buildMetrics":{}},"buildMetrics":{"actionSummary":{"actionsCreated":7,"actionsExecuted":6,"runnerCount":[{"name":"local","count":6}],"actionCacheStatistics":{"hits":"1"}}}}"#;
        let summary = collect(&[line]).expect("summary");
        assert_eq!(summary.created, 7);
        assert_eq!(summary.executed, 6);
        assert_eq!(summary.local_cache_hits, 1);
    }

    #[test]
    fn metrics_without_event_has_no_action_counts() {
        assert_eq!(collect(&[r#"{"id":{"started":{}}}"#]), None);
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
    fn metrics_saturates_executed_action_counts() {
        let line = r#"{"id":{"buildMetrics":{}},"buildMetrics":{"actionSummary":{"actionsExecuted":"1","runnerCount":[{"name":"local","count":"18446744073709551615"},{"name":"remote","count":1},{"name":"disk cache hit","count":3}]}}}"#;
        let summary = collect(&[line]).expect("summary");
        assert_eq!(summary.executed, u64::MAX);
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

    #[test]
    fn metrics_skips_cut_off_action_counts_line() {
        let cut = FULL
            .get(..FULL.len().saturating_div(2))
            .expect("string slice within bounds");
        assert_eq!(collect(&[r#"{"id":{"started":{}}}"#, cut]), None);
        assert!(collect(&[FULL, cut]).is_some());
    }

    #[test]
    fn metrics_ignores_other_events_naming_build_metrics() {
        let line = r#"{"id":{"progress":{}},"progress":{"stderr":"\"buildMetrics\""}}"#;
        assert_eq!(collect(&[line]), None);
    }

    #[test]
    fn metrics_skips_events_that_only_mention_build_metrics_in_the_body() {
        let line = r#"{"id":{"started":{}},"note":"buildMetrics"}"#;
        assert_eq!(collect(&[line]), None);
    }

    #[test]
    fn metrics_skips_cut_off_bytes_received_line() {
        let line =
            r#"{"buildMetrics":{"networkMetrics":{"systemNetworkStats":{"bytesRecv":"7"}}}}"#;
        let cut = line
            .get(..line.len() - 8)
            .expect("string slice within bounds");
        assert_eq!(collect_bytes_received(cut.as_bytes()), None);
        let both = format!("{cut}\n{line}");
        assert_eq!(collect_bytes_received(both.as_bytes()), Some(7));
    }

    #[test]
    fn totals_skip_cut_off_and_metricless_lines() {
        let metricless = r#"{"id":{"started":{}},"note":"buildMetrics"}"#;
        let cut = r#"{"buildMetrics":{"timingMetrics"#;
        let input = format!("{cut}\n{metricless}");
        assert_eq!(collect_build_totals(input.as_bytes()), None);
    }

    fn after_non_utf8(line: &str) -> Vec<u8> {
        let mut bytes = b"\xff\xfe\n".to_vec();
        bytes.extend_from_slice(line.as_bytes());
        bytes
    }

    #[test]
    fn a_non_utf8_line_does_not_hide_later_metrics() {
        assert!(collect_action_summary(after_non_utf8(FULL).as_slice()).is_some());
        assert!(collect_build_totals(after_non_utf8(FULL).as_slice()).is_some());
        let recv =
            r#"{"buildMetrics":{"networkMetrics":{"systemNetworkStats":{"bytesRecv":"7"}}}}"#;
        assert_eq!(
            collect_bytes_received(after_non_utf8(recv).as_slice()),
            Some(7)
        );
    }
}
