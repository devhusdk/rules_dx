use alloc::collections::BTreeMap;
use core::hash::{Hash as _, Hasher as _};
use std::collections::HashSet;
use std::hash::DefaultHasher;

use serde_json::{Map, Value};

#[derive(Debug, Clone, PartialEq, Eq)]
/// Event gap.
pub struct EventGap {
    /// The aborted.
    pub aborted: Option<String>,
    /// The aspect.
    pub aspect: Option<String>,
    /// The attempt.
    pub attempt: Option<u32>,
    /// The configuration.
    pub configuration: Option<String>,
    /// The kind.
    pub kind: String,
    /// The label.
    pub label: Option<String>,
    /// The run.
    pub run: Option<u32>,
    /// The shard.
    pub shard: Option<u32>,
}

impl EventGap {
    #[must_use]
    /// Describe.
    #[inline]
    pub fn describe(&self) -> String {
        let mut text = self.kind.clone();
        if let Some(label) = self.label.as_ref() {
            text.extend([" for ", label.as_str()]);
        }
        if let Some(aspect) = self.aspect.as_ref() {
            text.extend([" (", aspect.as_str(), ")"]);
        }
        if let (Some(run), Some(shard), Some(attempt)) = (self.run, self.shard, self.attempt) {
            text.extend([
                " (run ",
                run.to_string().as_str(),
                ", shard ",
                shard.to_string().as_str(),
                ", attempt ",
                attempt.to_string().as_str(),
                ")",
            ]);
        }
        match self.aborted.as_ref() {
            None => text.push_str(" was announced but never reported"),
            Some(reason) => text.extend([" was aborted: ", reason.as_str()]),
        }
        text
    }

    #[must_use]
    /// Is skipped.
    #[inline]
    pub fn is_skipped(&self) -> bool {
        self.aborted.as_deref() == Some("SKIPPED")
    }

    #[must_use]
    /// Outcome.
    #[inline]
    pub fn outcome(&self) -> &'static str {
        match self.aborted.as_deref() {
            None => "not_reported",
            Some("SKIPPED") => "skipped",
            Some("USER_INTERRUPTED") => "cancelled",
            Some("TIME_OUT") => "timeout",
            Some("LOADING_FAILURE" | "ANALYSIS_FAILURE") => "failed_to_build",
            Some(_) => "aborted",
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
/// Event ledger.
pub struct EventLedger {
    aborted: BTreeMap<u128, (Value, String)>,
    announced: BTreeMap<u128, Value>,
    delivered: HashSet<u128>,
    ended: bool,
    kinds: Option<&'static [&'static str]>,
}

impl EventLedger {
    #[must_use]
    /// Ended.
    #[inline]
    pub const fn ended(&self) -> bool {
        self.ended
    }

    #[must_use]
    /// Gaps.
    #[inline]
    pub fn gaps(&self, kinds: &[&str]) -> Vec<EventGap> {
        let mut gaps = Vec::new();
        for (key, id) in &self.announced {
            if !self.delivered.contains(key)
                && !self.aborted.contains_key(key)
                && let Some((kind, body)) = id.as_object().and_then(id_parts)
                && kinds.contains(&kind.as_str())
            {
                gaps.push(gap(&kind, &body, None));
            }
        }
        for (key, entry) in &self.aborted {
            if self.delivered.contains(key) {
                continue;
            }
            if let Some((kind, body)) = entry.0.as_object().and_then(id_parts)
                && kinds.contains(&kind.as_str())
            {
                gaps.push(gap(&kind, &body, Some(entry.1.clone())));
            }
        }
        gaps.sort_by(|left, right| {
            (
                &left.label,
                &left.kind,
                &left.aspect,
                left.run,
                left.shard,
                left.attempt,
            )
                .cmp(&(
                    &right.label,
                    &right.kind,
                    &right.aspect,
                    right.run,
                    right.shard,
                    right.attempt,
                ))
        });
        gaps
    }

    /// Observe.
    #[inline]
    pub fn observe(&mut self, object: &Map<String, Value>) {
        let kinds = self.kinds;
        if object.get("lastMessage").and_then(Value::as_bool) == Some(true) {
            self.ended = true;
        }
        if let Some(children) = object.get("children").and_then(Value::as_array) {
            for child in children
                .iter()
                .filter(|child| single_kind(child) && tracks(kinds, child))
            {
                let key = fingerprint(child);
                let _entry = self.announced.entry(key).or_insert_with(|| child.clone());
            }
        }
        let Some(id) = object.get("id") else {
            return;
        };
        match object.get("aborted") {
            Some(aborted) => {
                if single_kind(id) && tracks(kinds, id) {
                    let reason = aborted
                        .as_object()
                        .and_then(|object| object.get("reason"))
                        .and_then(Value::as_str)
                        .unwrap_or("UNKNOWN")
                        .to_owned();
                    let _previous = self.aborted.insert(fingerprint(id), (id.clone(), reason));
                }
            }
            None => {
                if tracks(kinds, id) {
                    let _fresh = self.delivered.insert(fingerprint(id));
                }
            }
        }
    }

    #[must_use]
    /// Tracks only events of `kinds`, which is all `gaps` can report for them.
    #[inline]
    pub fn tracking(kinds: &'static [&'static str]) -> Self {
        Self {
            kinds: Some(kinds),
            ..Self::default()
        }
    }
}

/// A 128-bit structural hash of `value`; maps iterate sorted, so key order never matters.
fn fingerprint(value: &Value) -> u128 {
    let mut low = DefaultHasher::new();
    let mut high = DefaultHasher::new();
    high.write_u8(1);
    feed(value, &mut low);
    feed(value, &mut high);
    (u128::from(high.finish()) << 64) | u128::from(low.finish())
}

fn feed(value: &Value, hasher: &mut DefaultHasher) {
    match *value {
        Value::Null => hasher.write_u8(0),
        Value::Bool(flag) => hasher.write_u8(if flag { 2 } else { 1 }),
        Value::Number(ref number) => {
            hasher.write_u8(3);
            number.hash(hasher);
        }
        Value::String(ref text) => {
            hasher.write_u8(4);
            text.hash(hasher);
        }
        Value::Array(ref items) => {
            hasher.write_u8(5);
            items.len().hash(hasher);
            for item in items {
                feed(item, hasher);
            }
        }
        Value::Object(ref map) => {
            hasher.write_u8(6);
            map.len().hash(hasher);
            for (key, item) in map {
                key.hash(hasher);
                feed(item, hasher);
            }
        }
    }
}

fn single_kind(id: &Value) -> bool {
    id.as_object().is_some_and(|object| object.len() == 1)
}

fn tracks(wanted: Option<&[&str]>, id: &Value) -> bool {
    let Some(allowed) = wanted else {
        return true;
    };
    id.as_object()
        .and_then(|fields| fields.keys().next())
        .is_some_and(|kind| allowed.contains(&kind.as_str()))
}

fn id_parts(id: &Map<String, Value>) -> Option<(String, Map<String, Value>)> {
    let mut entries = id.iter();
    let (kind, body) = entries.next()?;
    if entries.next().is_some() {
        return None;
    }
    Some((kind.clone(), body.as_object().cloned().unwrap_or_default()))
}

fn index_of(body: &Map<String, Value>, field: &str) -> Option<u32> {
    u32::try_from(body.get(field)?.as_u64()?).ok()
}

fn gap(kind: &str, body: &Map<String, Value>, aborted: Option<String>) -> EventGap {
    EventGap {
        aborted,
        aspect: body
            .get("aspect")
            .and_then(Value::as_str)
            .map(str::to_owned),
        attempt: index_of(body, "attempt"),
        configuration: body
            .get("configuration")
            .and_then(Value::as_object)
            .and_then(|configuration| configuration.get("id"))
            .and_then(Value::as_str)
            .map(str::to_owned),
        kind: kind.to_owned(),
        label: body.get("label").and_then(Value::as_str).map(str::to_owned),
        run: index_of(body, "run"),
        shard: index_of(body, "shard"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ledger(lines: &[&str]) -> EventLedger {
        let mut ledger = EventLedger::default();
        for line in lines {
            let value: Value = serde_json::from_str(line).expect("json");
            ledger.observe(value.as_object().expect("object"));
        }
        ledger
    }

    #[test]
    fn a_stream_without_its_last_event_has_not_ended() {
        let open = ledger(&[r#"{"id":{"started":{}}}"#]);
        assert!(!open.ended());
        let closed = ledger(&[
            r#"{"id":{"started":{}}}"#,
            r#"{"id":{"buildMetrics":{}},"lastMessage":true}"#,
        ]);
        assert!(closed.ended());
    }

    #[test]
    fn announced_events_match_regardless_of_key_order() {
        let found = ledger(&[
            r#"{"id":{"targetCompleted":{"label":"//a:t","configuration":{"id":"c"}}},"children":[{"testResult":{"label":"//a:t","run":1,"shard":1,"attempt":1,"configuration":{"id":"c"}}}]}"#,
            r#"{"id":{"testResult":{"configuration":{"id":"c"},"attempt":1,"shard":1,"run":1,"label":"//a:t"}},"testResult":{"status":"PASSED"}}"#,
        ]);
        assert_eq!(found.gaps(&["testResult"]), Vec::<EventGap>::new());
    }

    #[test]
    fn an_announced_event_that_never_arrives_is_a_gap() {
        let found = ledger(&[
            r#"{"id":{"targetCompleted":{"label":"//a:t"}},"children":[{"testResult":{"label":"//a:t","run":1,"shard":2,"attempt":1}},{"testSummary":{"label":"//a:t"}}]}"#,
        ]);
        let gaps = found.gaps(&["testResult"]);
        assert_eq!(gaps.len(), 1);
        assert_eq!(gaps[0].label.as_deref(), Some("//a:t"));
        assert_eq!(gaps[0].shard, Some(2));
        assert_eq!(gaps[0].aborted, None);
        assert_eq!(gaps[0].outcome(), "not_reported");
        assert_eq!(
            gaps[0].describe(),
            "testResult for //a:t (run 1, shard 2, attempt 1) was announced but never reported"
        );
        assert_eq!(found.gaps(&["testResult", "testSummary"]).len(), 2);
    }

    #[test]
    fn an_aborted_event_names_its_reason_and_outcome() {
        let found = ledger(&[
            r#"{"id":{"testResult":{"label":"//a:t","run":1,"shard":1,"attempt":1}},"aborted":{"reason":"USER_INTERRUPTED"}}"#,
            r#"{"id":{"targetCompleted":{"label":"//a:i","aspect":"//q.bzl%a"}},"aborted":{"reason":"SKIPPED"}}"#,
            r#"{"id":{"targetCompleted":{"label":"//a:b"}},"aborted":{}}"#,
            r#"{"id":{"targetConfigured":{"label":"//a:x"}},"aborted":{"reason":"ANALYSIS_FAILURE"}}"#,
            r#"{"id":{"targetCompleted":{"label":"//a:s"}},"aborted":{"reason":"TIME_OUT"}}"#,
        ]);
        let results = found.gaps(&["testResult"]);
        assert_eq!(results[0].outcome(), "cancelled");
        assert!(
            results[0]
                .describe()
                .ends_with("was aborted: USER_INTERRUPTED")
        );
        let targets = found.gaps(&["targetCompleted"]);
        assert_eq!(targets.len(), 3);
        assert_eq!(targets[0].outcome(), "aborted");
        assert_eq!(targets[0].aborted.as_deref(), Some("UNKNOWN"));
        assert!(targets[1].is_skipped());
        assert_eq!(targets[1].outcome(), "skipped");
        assert!(targets[1].describe().contains("(//q.bzl%a)"));
        assert_eq!(targets[2].outcome(), "timeout");
        assert_eq!(
            found.gaps(&["targetConfigured"])[0].outcome(),
            "failed_to_build"
        );
    }

    #[test]
    fn ids_with_several_kinds_are_not_tracked() {
        let found = ledger(&[
            r#"{"id":{"a":{},"b":{}},"aborted":{}}"#,
            r#"{"id":{"started":{}},"children":[{"a":{},"b":{}}]}"#,
        ]);
        assert_eq!(found.gaps(&["a", "b"]), Vec::<EventGap>::new());
    }

    #[test]
    fn fingerprints_ignore_key_order_and_tell_values_apart() {
        let first: Value =
            serde_json::from_str(r#"{"x":{"b":1,"a":[{"d":2,"c":3}]}}"#).expect("first");
        let second: Value =
            serde_json::from_str(r#"{"x":{"a":[{"c":3,"d":2}],"b":1}}"#).expect("second");
        let other: Value =
            serde_json::from_str(r#"{"x":{"a":[{"c":3,"d":9}],"b":1}}"#).expect("other");
        assert_eq!(fingerprint(&first), fingerprint(&second));
        assert_ne!(fingerprint(&first), fingerprint(&other));
    }

    #[test]
    fn a_tracking_ledger_reports_only_its_kinds() {
        let mut found = EventLedger::tracking(&["targetCompleted"]);
        let event: Value = serde_json::from_str(
            r#"{"id":{"started":{}},"children":[{"targetCompleted":{"label":"//a:t"}},{"testResult":{"label":"//a:t"}}]}"#,
        )
        .expect("json");
        found.observe(event.as_object().expect("object"));
        let gaps = found.gaps(&["targetCompleted", "testResult"]);
        assert_eq!(gaps.len(), 1);
        assert_eq!(gaps[0].kind, "targetCompleted");
    }

    #[test]
    fn a_delivered_event_is_not_a_gap_under_a_tracking_ledger() {
        let mut found = EventLedger::tracking(&["targetCompleted"]);
        for line in [
            r#"{"id":{"started":{}},"children":[{"targetCompleted":{"label":"//a:t"}}]}"#,
            r#"{"id":{"targetCompleted":{"label":"//a:t"}}}"#,
        ] {
            let event: Value = serde_json::from_str(line).expect("json");
            found.observe(event.as_object().expect("object"));
        }
        assert_eq!(found.gaps(&["targetCompleted"]), Vec::<EventGap>::new());
    }

    #[test]
    fn an_event_without_an_id_records_nothing_but_the_end() {
        let found = ledger(&[r#"{"lastMessage":true}"#]);
        assert!(found.ended());
        assert_eq!(found.gaps(&["targetCompleted"]), Vec::<EventGap>::new());
    }
}
