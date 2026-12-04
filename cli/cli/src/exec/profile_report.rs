use dx_path::state;
use dx_path::state::TIMINGS;
use flate2::read::GzDecoder;
use serde::Deserialize;
use serde_json::{Value, json};
use std::fs;
use std::io;
use std::io::ErrorKind;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

pub(in crate) const CODE_PROFILE_REPORT: &str = "timings_report";
pub(in crate) const CODE_PROFILE_UNREADABLE: &str = "timings_unreadable";

const TRACE_SUFFIX: &str = ".json.gz";
const KEPT_TRACES: usize = 5;
const CRITICAL_SHOWN: usize = 5;
const SLOWEST_SHOWN: usize = 10;

pub(in crate) fn dir(workspace: &Path) -> PathBuf {
    state::local_dir(workspace).join(TIMINGS)
}

pub(in crate) fn profile_path(workspace: &Path, run_id: &str) -> PathBuf {
    dir(workspace).join(format!("{run_id}{TRACE_SUFFIX}"))
}

pub(in crate) fn prune(workspace: &Path) {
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

pub(in crate) fn read_trace(path: &Path) -> io::Result<String> {
    let bytes = fs::read(path)?;
    if !bytes.starts_with(&[0x1f, 0x8b]) {
        return String::from_utf8(bytes)
            .map_err(|error| io::Error::new(ErrorKind::InvalidData, error));
    }
    let mut text = String::new();
    GzDecoder::new(bytes.as_slice()).read_to_string(&mut text)?;
    Ok(text)
}

pub(in crate) fn report_path(workspace: &Path) -> PathBuf {
    dir(workspace).join("report.json")
}

#[derive(Deserialize)]
struct Trace {
    #[serde(rename = "traceEvents", default)]
    events: Vec<Event>,
}

#[derive(Deserialize)]
struct Event {
    #[serde(default)]
    cat: Option<String>,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    ts: Option<i64>,
    #[serde(default)]
    dur: Option<u64>,
    #[serde(default)]
    args: Option<EventArgs>,
}

#[derive(Deserialize)]
struct EventArgs {
    #[serde(default)]
    mnemonic: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate) struct Timed {
    pub(in crate) name: String,
    pub(in crate) mnemonic: Option<String>,
    pub(in crate) micros: u64,
}

impl Timed {
    fn label(&self) -> String {
        match &self.mnemonic {
            Some(mnemonic) => format!("[{mnemonic}] {}", self.name),
            None => self.name.clone(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate) struct CacheUse {
    pub(in crate) executed: u64,
    pub(in crate) disk: u64,
    pub(in crate) remote: u64,
    pub(in crate) local: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate) struct Report {
    pub(in crate) wall_micros: u64,
    pub(in crate) critical_micros: u64,
    pub(in crate) critical: Vec<Timed>,
    pub(in crate) slowest: Vec<Timed>,
    pub(in crate) fetch_micros: u64,
    pub(in crate) fetches: u64,
    pub(in crate) cache: Option<CacheUse>,
    pub(in crate) bytes_downloaded: Option<u64>,
    pub(in crate) totals: Option<dx_bep::BuildTotals>,
}

#[expect(clippy::cast_sign_loss, reason = "display only")]
pub(in crate) fn build(
    trace: &str,
    cache: Option<CacheUse>,
    bytes_downloaded: Option<u64>,
) -> Result<Report, serde_json::Error> {
    let trace: Trace = serde_json::from_str(trace)?;
    let mut report = Report {
        wall_micros: 0,
        critical_micros: 0,
        critical: Vec::new(),
        slowest: Vec::new(),
        fetch_micros: 0,
        fetches: 0,
        cache,
        bytes_downloaded,
        totals: None,
    };
    for event in trace.events {
        let (Some(cat), Some(micros)) = (event.cat.as_deref(), event.dur) else {
            continue;
        };
        let end = event.ts.unwrap_or(0).saturating_add_unsigned(micros).max(0) as u64;
        report.wall_micros = report.wall_micros.max(end);
        let timed = || Timed {
            name: event.name.clone().unwrap_or_default(),
            mnemonic: event
                .args
                .as_ref()
                .and_then(|args| args.mnemonic.clone())
                .filter(|mnemonic| !mnemonic.is_empty()),
            micros,
        };
        match cat {
            "critical path component" => {
                report.critical_micros = report.critical_micros.saturating_add(micros);
                report.critical.push(timed());
            }
            "action processing" => report.slowest.push(timed()),
            "Fetching repository" => {
                report.fetch_micros = report.fetch_micros.saturating_add(micros);
                report.fetches += 1;
            }
            _ => {}
        }
    }
    for list in [&mut report.critical, &mut report.slowest] {
        list.sort_by(|first, second| {
            second
                .micros
                .cmp(&first.micros)
                .then_with(|| first.name.cmp(&second.name))
        });
    }
    report.critical.truncate(CRITICAL_SHOWN);
    report.slowest.truncate(SLOWEST_SHOWN);
    Ok(report)
}

#[expect(clippy::cast_precision_loss, reason = "display only")]
fn seconds(micros: u64) -> String {
    format!("{:.1}s", micros as f64 / 1_000_000.0)
}

fn percent(part: u64, total: u64) -> u64 {
    part.saturating_mul(100).checked_div(total).unwrap_or(0)
}

#[expect(clippy::cast_precision_loss, reason = "display only")]
fn megabytes(bytes: u64) -> String {
    format!("{:.1} MB", bytes as f64 / 1_000_000.0)
}

impl CacheUse {
    fn total(&self) -> u64 {
        self.executed
            .saturating_add(self.disk)
            .saturating_add(self.remote)
            .saturating_add(self.local)
    }

    fn hit_percent(&self) -> u64 {
        percent(
            self.disk
                .saturating_add(self.remote)
                .saturating_add(self.local),
            self.total(),
        )
    }
}

impl Report {
    fn wall_micros(&self) -> u64 {
        match self.totals.as_ref().and_then(|totals| totals.wall_ms) {
            Some(ms) => ms.saturating_mul(1000),
            None => self.wall_micros,
        }
    }

    pub(in crate) fn text(&self) -> String {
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
        match &self.cache {
            Some(cache) => lines.push(format!(
                "dx: cache hits {}% ({}% disk, {}% remote, {}% local action cache) of {} actions",
                cache.hit_percent(),
                percent(cache.disk, cache.total()),
                percent(cache.remote, cache.total()),
                percent(cache.local, cache.total()),
                cache.total()
            )),
            None => lines.push("dx: cache hits unknown (no action summary)".to_owned()),
        }
        match self.bytes_downloaded {
            Some(bytes) => lines.push(format!("dx: downloaded {}", megabytes(bytes))),
            None => {
                lines.push("dx: downloaded unknown (Bazel reported no network usage)".to_owned());
            }
        }
        if let Some(totals) = &self.totals {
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

    pub(in crate) fn json(&self) -> Value {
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
                "wall_ms": totals.wall_ms,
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
            "wall_micros": self.wall_micros(),
            "critical_path_micros": self.critical_micros,
            "critical_path": timed(&self.critical),
            "slowest_actions": timed(&self.slowest),
            "repository_fetch_micros": self.fetch_micros,
            "repository_fetches": self.fetches,
            "cache": cache,
            "bytes_downloaded": self.bytes_downloaded,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::Compression;
    use flate2::write::GzEncoder;
    use std::fs;
    use std::fs::File;
    use std::io::Write;
    use std::time::Duration;
    use std::time::SystemTime;

    const TRACE: &str = r#"{"otherData":{},"traceEvents":[
        {"cat":"critical path component","name":"action 'A'","ph":"X","ts":0,"dur":3000000,"args":{"mnemonic":"CppCompile"}},
        {"cat":"critical path component","name":"action 'B'","ph":"X","ts":3000000,"dur":1000000},
        {"cat":"action processing","name":"slow","ph":"X","ts":10,"dur":2500000},
        {"cat":"action processing","name":"fast","ph":"X","ts":20,"dur":5},
        {"cat":"Fetching repository","name":"@x","ph":"X","ts":1,"dur":500000},
        {"cat":"Fetching repository","name":"@y","ph":"X","ts":1,"dur":250000},
        {"ph":"M","name":"thread_name"}
    ]}"#;

    fn cache() -> CacheUse {
        CacheUse {
            executed: 2,
            disk: 1,
            remote: 5,
            local: 2,
        }
    }

    #[test]
    fn prune_keeps_the_newest_traces_and_other_files() {
        let root = tempfile::tempdir().expect("tempdir");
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
    fn read_trace_takes_plain_and_gzipped_files() {
        let root = tempfile::tempdir().expect("tempdir");
        let plain = root.path().join("a.json");
        fs::write(&plain, TRACE).expect("plain");
        assert_eq!(read_trace(&plain).expect("plain"), TRACE);
        let mut gz = GzEncoder::new(Vec::new(), Compression::fast());
        Write::write_all(&mut gz, TRACE.as_bytes()).expect("gzip");
        let packed = root.path().join("a.json.gz");
        fs::write(&packed, gz.finish().expect("finish")).expect("packed");
        assert_eq!(read_trace(&packed).expect("packed"), TRACE);
    }

    #[test]
    fn report_orders_critical_path_and_slowest_actions() {
        let report = build(TRACE, Some(cache()), Some(2_500_000)).expect("report");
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
        let text = build(TRACE, Some(cache()), Some(2_500_000))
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
            executed: 10,
            disk: 0,
            remote: 0,
            local: 500,
        };
        assert_eq!(cache.total(), 510);
        assert_eq!(cache.hit_percent(), 98);
        assert_eq!(percent(cache.local, cache.total()), 98);
    }

    #[test]
    fn report_json_carries_the_same_numbers() {
        let value = build(TRACE, Some(cache()), None).expect("report").json();
        assert_eq!(value["cache"]["hit_percent"], 80);
        assert_eq!(value["cache"]["actions"], 10);
        assert_eq!(value["bytes_downloaded"], Value::Null);
        assert_eq!(value["slowest_actions"][0]["micros"], 2_500_000);
        assert_eq!(value["critical_path"][0]["mnemonic"], "CppCompile");
    }

    #[test]
    fn report_keeps_only_the_top_items() {
        let events: Vec<String> = (0..20)
            .map(|num| {
                format!(r#"{{"cat":"action processing","name":"a{num}","ts":0,"dur":{num}}}"#)
            })
            .collect();
        let trace = format!(r#"{{"traceEvents":[{}]}}"#, events.join(","));
        let report = build(&trace, None, None).expect("report");
        assert_eq!(report.slowest.len(), SLOWEST_SHOWN);
        assert_eq!(report.slowest[0].name, "a19");
    }

    #[test]
    fn report_shows_bep_totals_when_present() {
        let mut report = build(TRACE, None, None).expect("report");
        assert!(!report.text().contains("peak heap"));
        assert_eq!(report.json()["build_metrics"], Value::Null);
        report.totals = Some(dx_bep::BuildTotals {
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
        assert_eq!(report.json()["wall_micros"], 4_200_000);
        assert_eq!(report.json()["build_metrics"]["critical_path_ms"], 900);
        assert!(text.contains("peak heap 3.0 MB"), "{text}");
        assert!(text.contains("1.5s  CppCompile x7"), "{text}");
        assert_eq!(
            report.json()["build_metrics"]["mnemonics"][0]["cpu_ms"],
            1500
        );
    }

    #[test]
    fn report_accepts_events_that_start_before_the_profile() {
        let trace = r#"{"traceEvents":[
            {"cat":"build phase marker","name":"Launch Blaze","ph":"X","ts":-5000,"dur":5000},
            {"cat":"action processing","name":"a","ts":10,"dur":90}]}"#;
        let report = build(trace, None, None).expect("report");
        assert_eq!(report.wall_micros, 100);
    }

    #[test]
    fn real_bazel_output_gives_a_full_report() {
        let trace = include_str!("testdata/bazel_profile.json");
        let metrics = include_str!("testdata/bazel_build_metrics.json");
        let mut report = build(trace, None, None).expect("report");
        report.totals = dx_bep::collect_build_totals(metrics.as_bytes());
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
        assert!(totals.mnemonics[0].cpu_ms > 0, "{totals:?}");
        assert!(report.text().contains("critical path"), "{}", report.text());
    }

    #[test]
    fn report_rejects_a_truncated_trace() {
        drop(build(r#"{"traceEvents":[{"cat":"#, None, None).expect_err("expected an error"));
    }
}
