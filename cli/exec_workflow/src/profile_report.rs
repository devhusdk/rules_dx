use core::cmp::Reverse;
use core::fmt;
use dx_error::stdio::counted;
use dx_path::state;
use dx_path::state::TIMINGS;
use flate2::bufread::GzDecoder;
use serde::de::{SeqAccess, Visitor};
use serde::{Deserialize, Deserializer};
use serde_json::{Value, json};
use std::fs::{self, File};
use std::io::{self, BufRead as _, BufReader, Read};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

const GZIP_MAGIC: [u8; 2] = [0x1f, 0x8b];
const TRACE_SUFFIX: &str = ".json.gz";
const KEPT_TRACES: usize = 5;
const CRITICAL_SHOWN: usize = 5;
const SLOWEST_SHOWN: usize = 10;

#[derive(Deserialize)]
struct Trace {
    #[serde(rename = "traceEvents", default)]
    events: Events,
}

#[derive(Default)]
struct Events {
    critical: Longest<CRITICAL_SHOWN>,
    critical_micros: u64,
    fetch_micros: u64,
    fetches: u64,
    slowest: Longest<SLOWEST_SHOWN>,
    wall_micros: u64,
}

struct EventsVisitor;

#[derive(Default)]
struct Longest<const SHOWN: usize>(Vec<Timed>);

#[derive(Deserialize)]
struct Event {
    #[serde(default)]
    args: Option<EventArgs>,
    #[serde(default)]
    cat: Option<String>,
    #[serde(default)]
    dur: Option<u64>,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    ts: Option<i64>,
}

#[derive(Deserialize)]
struct EventArgs {
    #[serde(default)]
    mnemonic: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Timed {
    pub micros: u64,
    pub mnemonic: Option<String>,
    pub name: String,
}

impl Timed {
    fn label(&self) -> String {
        match self.mnemonic.as_ref() {
            Some(mnemonic) => format!("[{mnemonic}] {}", self.name),
            None => self.name.clone(),
        }
    }
}

impl<const SHOWN: usize> Longest<SHOWN> {
    fn push(&mut self, timed: Timed) {
        let at = self.0.partition_point(|kept| {
            (Reverse(kept.micros), &kept.name) <= (Reverse(timed.micros), &timed.name)
        });
        if at < SHOWN {
            self.0.insert(at, timed);
            self.0.truncate(SHOWN);
        }
    }
}

impl Events {
    fn add(&mut self, event: Event) {
        let (Some(cat), Some(micros)) = (event.cat, event.dur) else {
            return;
        };
        let end = u64::try_from(event.ts.unwrap_or(0).saturating_add_unsigned(micros).max(0))
            .unwrap_or(0);
        self.wall_micros = self.wall_micros.max(end);
        let timed = Timed {
            micros,
            mnemonic: event
                .args
                .and_then(|args| args.mnemonic)
                .filter(|mnemonic| !mnemonic.is_empty()),
            name: event.name.unwrap_or_default(),
        };
        match cat.as_str() {
            "critical path component" => {
                self.critical_micros = self.critical_micros.saturating_add(micros);
                self.critical.push(timed);
            }
            "action processing" => self.slowest.push(timed),
            "Fetching repository" => {
                self.fetch_micros = self.fetch_micros.saturating_add(micros);
                self.fetches += 1;
            }
            _ => {}
        }
    }
}

impl<'de> Deserialize<'de> for Events {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_seq(EventsVisitor)
    }
}

impl<'de> Visitor<'de> for EventsVisitor {
    type Value = Events;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("a list of trace events")
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Events, A::Error> {
        let mut events = Events::default();
        while let Some(event) = seq.next_element()? {
            events.add(event);
        }
        Ok(events)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct CacheUse {
    pub disk: u64,
    pub executed: u64,
    pub local: u64,
    pub remote: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Report {
    pub bytes_downloaded: Option<u64>,
    pub cache: Option<CacheUse>,
    pub critical: Vec<Timed>,
    pub critical_micros: u64,
    pub fetch_micros: u64,
    pub fetches: u64,
    pub slowest: Vec<Timed>,
    pub totals: Option<dx_bep::BuildTotals>,
    pub wall_micros: u64,
}

impl CacheUse {
    const fn hit_percent(&self) -> u64 {
        percent(
            self.disk
                .saturating_add(self.remote)
                .saturating_add(self.local),
            self.total(),
        )
    }

    const fn total(&self) -> u64 {
        self.executed
            .saturating_add(self.disk)
            .saturating_add(self.remote)
            .saturating_add(self.local)
    }
}

impl Report {
    pub(crate) fn json(&self) -> Value {
        let timed = |items: &[Timed]| -> Vec<Value> {
            items
                .iter()
                .map(|item| json!({ "name": item.name, "mnemonic": item.mnemonic, "micros": item.micros }))
                .collect()
        };
        let cache = self.cache.map(|cache| {
            json!({
                "actions": cache.total(),
                "executed": cache.executed,
                "disk_hits": cache.disk,
                "remote_hits": cache.remote,
                "local_hits": cache.local,
                "hit_percent": cache.hit_percent(),
            })
        });
        let totals = self.totals.as_ref().map(|totals| {
            json!({
                "duration_ms": totals.wall_ms,
                "peak_heap_bytes": totals.peak_heap_bytes,
                "critical_path_ms": totals.critical_path_ms,
                "mnemonics": totals.mnemonics.iter().map(|row| json!({
                    "mnemonic": row.mnemonic,
                    "executed": row.executed,
                    "cpu_ms": row.cpu_ms,
                })).collect::<Vec<_>>(),
            })
        });
        json!({
            "build_metrics": totals,
            "duration_micros": self.wall_micros(),
            "critical_path_micros": self.critical_micros,
            "critical_path": timed(&self.critical),
            "slowest_actions": timed(&self.slowest),
            "repository_fetch_micros": self.fetch_micros,
            "repository_fetches": self.fetches,
            "cache": cache,
            "bytes_downloaded": self.bytes_downloaded,
        })
    }

    pub(crate) fn text(&self) -> String {
        let mut lines = vec![format!(
            "dx: timings, wall time {}",
            seconds(self.wall_micros())
        )];
        lines.push(format!(
            "dx: critical path {}",
            seconds(self.critical_micros)
        ));
        for item in &self.critical {
            lines.push(format!(
                "dx:   {:>8}  {}",
                seconds(item.micros),
                item.label()
            ));
        }
        match self.cache.as_ref() {
            Some(cache) => lines.push(format!(
                "dx: cache hits {}% ({}% disk, {}% remote, {}% local action cache) of {}",
                cache.hit_percent(),
                percent(cache.disk, cache.total()),
                percent(cache.remote, cache.total()),
                percent(cache.local, cache.total()),
                counted(cache.total(), "action", "actions")
            )),
            None => lines.push("dx: cache hits unknown (no action summary)".to_owned()),
        }
        match self.bytes_downloaded {
            Some(bytes) => lines.push(format!("dx: downloaded {}", megabytes(bytes))),
            None => {
                lines.push("dx: downloaded unknown (Bazel reported no network usage)".to_owned());
            }
        }
        if let Some(totals) = self.totals.as_ref() {
            if let Some(heap) = totals.peak_heap_bytes {
                lines.push(format!("dx: peak heap {}", megabytes(heap)));
            }
            if !totals.mnemonics.is_empty() {
                lines.push("dx: executed actions by mnemonic (cpu time)".to_owned());
            }
            for row in totals.mnemonics.iter().take(CRITICAL_SHOWN) {
                lines.push(format!(
                    "dx:   {:>8}  {} x{}",
                    seconds(row.cpu_ms.saturating_mul(1000)),
                    row.mnemonic,
                    row.executed
                ));
            }
        }
        lines.push("dx: slowest actions".to_owned());
        for item in &self.slowest {
            lines.push(format!(
                "dx:   {:>8}  {}",
                seconds(item.micros),
                item.label()
            ));
        }
        lines.push(format!(
            "dx: repository fetches {} in {}",
            self.fetches,
            seconds(self.fetch_micros)
        ));
        lines.join("\n")
    }

    fn wall_micros(&self) -> u64 {
        match self.totals.as_ref().and_then(|totals| totals.wall_ms) {
            Some(ms) => ms.saturating_mul(1000),
            None => self.wall_micros,
        }
    }
}

pub(crate) fn dir(workspace: &Path) -> PathBuf {
    state::local_dir(workspace).join(TIMINGS)
}

pub(crate) fn profile_path(workspace: &Path, run_id: &str) -> PathBuf {
    dir(workspace).join(format!("{run_id}{TRACE_SUFFIX}"))
}

pub(crate) fn prune(workspace: &Path) {
    let Ok(entries) = fs::read_dir(dir(workspace)) else {
        return;
    };
    let mut traces: Vec<(SystemTime, PathBuf)> = entries
        .flatten()
        .filter(|entry| entry.file_name().to_string_lossy().ends_with(TRACE_SUFFIX))
        .filter_map(|entry| Some((entry.metadata().ok()?.modified().ok()?, entry.path())))
        .collect();
    traces.sort();
    let surplus = (traces.len() + 1).saturating_sub(KEPT_TRACES);
    for (_, path) in traces.into_iter().take(surplus) {
        dx_atomic_fs::discard_file(path);
    }
}

pub(crate) fn open_trace(path: &Path) -> io::Result<Box<dyn Read>> {
    let mut file = BufReader::new(File::open(path)?);
    if file.fill_buf()?.starts_with(&GZIP_MAGIC) {
        return Ok(Box::new(BufReader::new(GzDecoder::new(file))));
    }
    Ok(Box::new(file))
}

pub(crate) fn report_path(workspace: &Path) -> PathBuf {
    dir(workspace).join("report.json")
}

pub(crate) fn build(
    trace: impl Read,
    cache: Option<CacheUse>,
    bytes_downloaded: Option<u64>,
) -> Result<Report, serde_json::Error> {
    let Trace { events } = serde_json::from_reader(trace)?;
    Ok(Report {
        bytes_downloaded,
        cache,
        critical: events.critical.0,
        critical_micros: events.critical_micros,
        fetch_micros: events.fetch_micros,
        fetches: events.fetches,
        slowest: events.slowest.0,
        totals: None,
        wall_micros: events.wall_micros,
    })
}

fn seconds(micros: u64) -> String {
    format!("{}s", tenths(micros, 1_000_000))
}

fn tenths(value: u64, unit: u64) -> String {
    let step = unit / 10;
    let rounded = value.saturating_add(step / 2) / step;
    format!("{}.{}", rounded / 10, rounded % 10)
}

const fn percent(part: u64, total: u64) -> u64 {
    match part.saturating_mul(100).checked_div(total) {
        Some(share) => share,
        None => 0,
    }
}

fn megabytes(bytes: u64) -> String {
    format!("{} MB", tenths(bytes, 1_000_000))
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::time::Duration;
    use flate2::write::GzEncoder;
    use std::io::Write;

    const TRACE: &str = r#"{"otherData":{},"traceEvents":[
        {"cat":"critical path component","name":"action 'A'","ph":"X","ts":0,"dur":3000000,"args":{"mnemonic":"CppCompile"}},
        {"cat":"critical path component","name":"action 'B'","ph":"X","ts":3000000,"dur":1000000},
        {"cat":"action processing","name":"slow","ph":"X","ts":10,"dur":2500000},
        {"cat":"action processing","name":"fast","ph":"X","ts":20,"dur":5},
        {"cat":"Fetching repository","name":"@x","ph":"X","ts":1,"dur":500000},
        {"cat":"Fetching repository","name":"@y","ph":"X","ts":1,"dur":250000},
        {"ph":"M","name":"thread_name"}
    ]}"#;

    const fn cache() -> CacheUse {
        CacheUse {
            disk: 1,
            executed: 2,
            local: 2,
            remote: 5,
        }
    }

    #[test]
    fn prune_keeps_the_newest_traces_and_other_files() {
        let root = dx_test_scratch::tempdir("dx-profile-report-");
        let dir = dir(root.path());
        fs::create_dir_all(&dir).expect("dir");
        let epoch = SystemTime::UNIX_EPOCH;
        for number in 1..=7u64 {
            let file = File::create(dir.join(format!("{number}.json.gz"))).expect("file");
            file.set_modified(epoch + Duration::from_secs(number))
                .expect("mtime");
        }
        fs::write(dir.join("report.json"), "{}").expect("report");
        prune(root.path());
        let mut kept: Vec<String> = fs::read_dir(&dir)
            .expect("read")
            .map(|entry| {
                entry
                    .expect("entry")
                    .file_name()
                    .to_string_lossy()
                    .into_owned()
            })
            .collect();
        kept.sort();
        assert_eq!(
            kept,
            [
                "4.json.gz",
                "5.json.gz",
                "6.json.gz",
                "7.json.gz",
                "report.json"
            ]
        );
    }

    #[test]
    fn open_trace_takes_plain_and_gzipped_files() {
        let text = |path: &Path| io::read_to_string(open_trace(path).expect("open")).expect("read");
        let root = dx_test_scratch::tempdir("dx-profile-report-");
        let plain = root.path().join("a.json");
        fs::write(&plain, TRACE).expect("plain");
        assert_eq!(text(&plain), TRACE);
        let mut gz = GzEncoder::new(Vec::new(), flate2::Compression::fast());
        Write::write_all(&mut gz, TRACE.as_bytes()).expect("gzip");
        let packed = root.path().join("a.json.gz");
        fs::write(&packed, gz.finish().expect("finish")).expect("packed");
        assert_eq!(text(&packed), TRACE);
    }

    #[test]
    fn report_orders_critical_path_and_slowest_actions() {
        let report = build(TRACE.as_bytes(), Some(cache()), Some(2_500_000)).expect("report");
        assert_eq!(report.wall_micros, 4_000_000);
        assert_eq!(report.critical_micros, 4_000_000);
        assert_eq!(report.critical[0].name, "action 'A'");
        assert_eq!(report.critical[0].mnemonic.as_deref(), Some("CppCompile"));
        assert_eq!(report.critical[1].mnemonic, None);
        assert_eq!(report.slowest[0].name, "slow");
        assert_eq!((report.fetches, report.fetch_micros), (2, 750_000));
    }

    #[test]
    fn report_text_shows_cache_percent_and_bytes() {
        let text = build(TRACE.as_bytes(), Some(cache()), Some(2_500_000))
            .expect("report")
            .text();
        assert!(text.contains("wall time 4.0s"), "{text}");
        assert!(text.contains("[CppCompile] action 'A'"), "{text}");
        assert!(
            text.contains(
                "cache hits 80% (10% disk, 50% remote, 20% local action cache) of 10 actions"
            ),
            "{text}"
        );
        assert!(text.contains("downloaded 2.5 MB"), "{text}");
        assert!(text.contains("repository fetches 2 in 0.8s"), "{text}");
    }

    #[test]
    fn local_hits_outnumbering_executed_actions_stay_under_100_percent() {
        let cache = CacheUse {
            disk: 0,
            executed: 10,
            local: 500,
            remote: 0,
        };
        assert_eq!(cache.total(), 510);
        assert_eq!(cache.hit_percent(), 98);
        assert_eq!(percent(cache.local, cache.total()), 98);
    }

    #[test]
    fn report_json_carries_the_same_numbers() {
        let value = build(TRACE.as_bytes(), Some(cache()), None)
            .expect("report")
            .json();
        assert_eq!(value["cache"]["hit_percent"], 80i32);
        assert_eq!(value["cache"]["actions"], 10i32);
        assert_eq!(value["bytes_downloaded"], Value::Null);
        assert_eq!(value["slowest_actions"][0]["micros"], 2_500_000i32);
        assert_eq!(value["critical_path"][0]["mnemonic"], "CppCompile");
    }

    #[test]
    fn report_keeps_only_the_top_items() {
        let events: Vec<String> = (0i32..20i32)
            .map(|n| format!(r#"{{"cat":"action processing","name":"a{n}","ts":0,"dur":{n}}}"#))
            .collect();
        let trace = format!(r#"{{"traceEvents":[{}]}}"#, events.join(","));
        let report = build(trace.as_bytes(), None, None).expect("report");
        assert_eq!(report.slowest.len(), SLOWEST_SHOWN);
        assert_eq!(report.slowest[0].name, "a19");
    }

    #[test]
    fn longest_never_holds_more_than_it_shows() {
        let mut longest = Longest::<2>::default();
        for (micros, name) in [(3, "c"), (5, "b"), (1, "d"), (5, "a"), (4, "e")] {
            longest.push(Timed {
                micros,
                mnemonic: None,
                name: name.to_owned(),
            });
            assert!(longest.0.len() <= 2, "{:?}", longest.0);
        }
        let names: Vec<&str> = longest.0.iter().map(|kept| kept.name.as_str()).collect();
        assert_eq!(names, ["a", "b"]);
    }

    #[test]
    fn a_wrong_trace_is_reported_before_the_rest_is_read() {
        struct Unreadable;
        impl Read for Unreadable {
            fn read(&mut self, _buf: &mut [u8]) -> io::Result<usize> {
                Err(io::Error::other("read past the wrong event"))
            }
        }
        let trace = br#"{"traceEvents":[{"cat":"action processing","dur":"long""#;
        let error = build(trace.chain(Unreadable), None, None).expect_err("wrong duration");
        assert!(error.is_data(), "{error}");
    }

    #[test]
    fn report_shows_bep_totals_when_present() {
        let mut report = build(TRACE.as_bytes(), None, None).expect("report");
        assert!(!report.text().contains("peak heap"));
        assert_eq!(report.json()["build_metrics"], Value::Null);
        report.totals = Some(dx_bep::BuildTotals {
            bytes_received: None,
            configured_targets: None,
            configured_targets_without_aspects: None,
            wall_ms: Some(4200),
            peak_heap_bytes: Some(3_000_000),
            critical_path_ms: Some(900),
            mnemonics: vec![dx_bep::MnemonicTime {
                mnemonic: "CppCompile".to_owned(),
                executed: 7,
                cpu_ms: 1500,
            }],
        });
        let text = report.text();
        assert!(text.contains("wall time 4.2s"), "{text}");
        assert_eq!(report.json()["duration_micros"], 4_200_000i32);
        assert_eq!(report.json()["build_metrics"]["duration_ms"], 4200i32);
        assert_eq!(report.json()["build_metrics"]["critical_path_ms"], 900i32);
        assert!(text.contains("peak heap 3.0 MB"), "{text}");
        assert!(text.contains("1.5s  CppCompile x7"), "{text}");
        assert_eq!(
            report.json()["build_metrics"]["mnemonics"][0]["cpu_ms"],
            1500i32
        );
    }

    #[test]
    fn report_accepts_events_that_start_before_the_profile() {
        let trace = r#"{"traceEvents":[
            {"cat":"build phase marker","name":"Launch Blaze","ph":"X","ts":-5000,"dur":5000},
            {"cat":"action processing","name":"a","ts":10,"dur":90}]}"#;
        let report = build(trace.as_bytes(), None, None).expect("report");
        assert_eq!(report.wall_micros, 100);
    }

    #[test]
    fn real_bazel_output_gives_a_full_report() {
        let trace = include_str!("testdata/bazel_profile.json");
        let metrics = include_str!("testdata/bazel_build_metrics.jsonl");
        let mut report = build(trace.as_bytes(), None, None).expect("report");
        let encoded = dx_bep_testing::encode_stream(metrics).expect("encode metrics");
        report.totals = dx_bep::collect_build_totals(encoded.as_slice());
        assert!(!report.critical.is_empty(), "expected non-empty");
        assert!(report.critical_micros > 0);
        assert!(!report.slowest.is_empty(), "expected non-empty");
        assert!(report.fetches > 0);
        let totals = report.totals.as_ref().expect("totals");
        assert!(totals.critical_path_ms.unwrap_or(0) > 0);
        assert!(
            totals
                .mnemonics
                .iter()
                .all(|row| row.cpu_ms <= totals.mnemonics[0].cpu_ms)
        );
        assert!(totals.mnemonics[0].cpu_ms > 0);
        assert!(report.text().contains("critical path"), "{}", report.text());
    }

    #[test]
    fn report_rejects_a_truncated_trace() {
        let _unused = build(br#"{"traceEvents":[{"cat":"#.as_slice(), None, None)
            .expect_err("truncated trace");
    }
}
