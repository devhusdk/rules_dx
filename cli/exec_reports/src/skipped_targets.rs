use dx_bep::{EventGap, EventLedger, for_each_event};
use dx_exec_core::common::{CODE_TARGETS_SKIPPED, emit_built};
use dx_output::{NoticeEvent, OutputMode, notice_event};
use serde_json::Value;
use std::fs::File;
use std::io::{BufReader, Write};
use std::path::Path;

const UNSUPPORTED_JSON: &str = include_str!(env!("DX_UNSUPPORTED_JSON"));

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkipLanguage {
    pub reason: String,
    pub title: String,
}

#[must_use]
#[inline]
pub fn read_skipped(bep: &Path) -> Vec<EventGap> {
    let Ok(file) = File::open(bep) else {
        return Vec::new();
    };
    let mut ledger = EventLedger::default();
    let _read = for_each_event(BufReader::new(file), |event| ledger.observe(&event));
    ledger
        .gaps(&["targetCompleted"])
        .into_iter()
        .filter(|gap| gap.is_skipped() && gap.aspect.is_none())
        .collect()
}

fn known_languages(json: &str) -> Vec<(String, String, String)> {
    let Ok(Value::Object(map)) = serde_json::from_str(json) else {
        return Vec::new();
    };
    map.into_iter()
        .map(|(constraint, entry)| {
            let title = entry
                .get("title")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned();
            let reasons: Vec<(&String, &str)> = entry
                .get("platforms")
                .and_then(Value::as_object)
                .map(|platforms| {
                    platforms
                        .iter()
                        .filter_map(|(platform, reason)| Some((platform, reason.as_str()?)))
                        .collect()
                })
                .unwrap_or_default();
            let reason = match reasons.as_slice() {
                [(_, reason)] => (*reason).to_owned(),
                many => many
                    .iter()
                    .map(|pair| format!("{}: {}", pair.0, pair.1))
                    .collect::<Vec<_>>()
                    .join("; "),
            };
            (constraint, title, reason)
        })
        .collect()
}

#[inline]
#[must_use]
pub fn language_in_message(message: &str) -> Option<SkipLanguage> {
    if !message.contains("explicitly requested") {
        return None;
    }
    known_languages(UNSUPPORTED_JSON)
        .into_iter()
        .find(|entry| {
            let constraint = &entry.0;
            message.contains(constraint.as_str())
        })
        .map(|(_, title, reason)| SkipLanguage { reason, title })
}

#[inline]
pub fn skipped_notice(
    output: OutputMode,
    out: &mut dyn Write,
    err: &mut dyn Write,
    skipped: &[EventGap],
) -> Result<(), i32> {
    let mut labels: Vec<String> = skipped.iter().filter_map(|gap| gap.label.clone()).collect();
    labels.sort();
    labels.dedup();
    if labels.is_empty() {
        return Ok(());
    }
    let noun = if labels.len() == 1 {
        "target"
    } else {
        "targets"
    };
    let message = format!(
        "skipped {} {noun} incompatible with this platform (docs/support-matrix.md)",
        labels.len()
    );
    match output {
        OutputMode::Json => {
            let mut notice = NoticeEvent::info(CODE_TARGETS_SKIPPED, message);
            notice.labels = Some(labels);
            emit_built(out, notice_event(&notice))?;
        }
        OutputMode::Text { quiet: _quiet } => {
            dx_output::write_stderr(err, format_args!("dx: {message}\n"));
        }
        OutputMode::Diff => {}
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn skipped_line(label: &str) -> String {
        serde_json::json!({
            "id": {"targetCompleted": {"label": label, "configuration": {"id": "c"}}},
            "aborted": {"reason": "SKIPPED"},
        })
        .to_string()
    }

    fn gap(label: &str) -> EventGap {
        EventGap {
            kind: "targetCompleted".to_owned(),
            label: Some(label.to_owned()),
            configuration: None,
            aspect: None,
            run: None,
            shard: None,
            attempt: None,
            aborted: Some("SKIPPED".to_owned()),
        }
    }

    #[test]
    fn reads_only_skipped_targets() {
        let scratch = dx_test_scratch::tempdir("dx-skipped-");
        let dir = scratch.path();
        let bep = dir.join("bep.bin");
        let done = serde_json::json!({
            "id": {"targetCompleted": {"label": "//a:ok", "configuration": {"id": "c"}}},
            "completed": {"success": true},
        });
        let text = format!(
            "{}\n{}\n{}\n",
            skipped_line("//a:x"),
            skipped_line("//a:y"),
            done
        );
        fs::write(&bep, dx_bep_testing::encode_stream(&text).unwrap()).unwrap();
        assert_eq!(read_skipped(&bep).len(), 2);
    }

    #[test]
    fn explicit_request_errors_name_the_language() {
        let (constraint, title, _) = known_languages(UNSUPPORTED_JSON).remove(0);
        let message = format!(
            "Target //a:x is incompatible and cannot be built, but was explicitly requested.\nDependency chain:\n    //a:x\n    @@rules_dx+{constraint}"
        );
        assert_eq!(language_in_message(&message).unwrap().title, title);
        assert!(language_in_message(&format!("other {constraint}")).is_none());
        assert!(language_in_message("explicitly requested, no constraint").is_none());
    }

    fn render(output: OutputMode, skipped: &[EventGap]) -> (String, String) {
        let (mut out, mut err) = (Vec::new(), Vec::new());
        skipped_notice(output, &mut out, &mut err, skipped).unwrap();
        (
            String::from_utf8(out).unwrap(),
            String::from_utf8(err).unwrap(),
        )
    }

    #[test]
    fn text_notice_is_one_stderr_line() {
        let output = OutputMode::Text { quiet: false };
        let (out, err) = render(output, &[gap("//a:x"), gap("//a:y")]);
        assert_eq!(
            err,
            "dx: skipped 2 targets incompatible with this platform (docs/support-matrix.md)\n"
        );
        assert!(out.is_empty(), "{out:?}");
        let (_, one) = render(output, &[gap("//a:x")]);
        assert_eq!(
            one,
            "dx: skipped 1 target incompatible with this platform (docs/support-matrix.md)\n"
        );
    }

    #[test]
    fn json_notice_lists_sorted_unique_labels() {
        let skipped = [gap("//b:z"), gap("//a:x"), gap("//b:z")];
        let (out, err) = render(OutputMode::Json, &skipped);
        assert!(err.is_empty(), "{err:?}");
        let event: Value = serde_json::from_str(out.trim()).unwrap();
        assert_eq!(event["code"], "targets_skipped");
        assert_eq!(event["labels"], serde_json::json!(["//a:x", "//b:z"]));
        assert_eq!(
            event["message"],
            "skipped 2 targets incompatible with this platform (docs/support-matrix.md)"
        );
        assert!(event.get("language").is_none(), "{event}");
    }

    #[test]
    fn zero_skipped_prints_nothing() {
        for output in [OutputMode::Json, OutputMode::Text { quiet: false }] {
            assert_eq!(render(output, &[]), (String::new(), String::new()));
        }
    }
}
