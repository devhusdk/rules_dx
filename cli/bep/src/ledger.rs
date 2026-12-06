use alloc::collections::BTreeMap;
use std::collections::HashSet;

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
    aborted: BTreeMap<String, String>,
    announced: HashSet<String>,
    delivered: HashSet<String>,
    ended: bool,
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
        let mut missing: Vec<&String> = self
            .announced
            .iter()
            .filter(|key| !self.delivered.contains(*key) && !self.aborted.contains_key(*key))
            .collect();
        missing.sort();
        let mut gaps = Vec::new();
        for key in missing {
            if let Some((kind, body)) = key_parts(key)
                && kinds.contains(&kind.as_str())
            {
                gaps.push(gap(&kind, &body, None));
            }
        }
        for (key, reason) in &self.aborted {
            if self.delivered.contains(key) {
                continue;
            }
            if let Some((kind, body)) = key_parts(key)
                && kinds.contains(&kind.as_str())
            {
                gaps.push(gap(&kind, &body, Some(reason.clone())));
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
        if object.get("lastMessage").and_then(Value::as_bool) == Some(true) {
            self.ended = true;
        }
        if let Some(children) = object.get("children").and_then(Value::as_array) {
            for child in children.iter().filter(|child| single_kind(child)) {
                let _fresh = self.announced.insert(canonical(child));
            }
        }
        let Some(id) = object.get("id") else {
            return;
        };
        match object.get("aborted") {
            Some(aborted) => {
                if single_kind(id) {
                    let reason = aborted
                        .as_object()
                        .and_then(|object| object.get("reason"))
                        .and_then(Value::as_str)
                        .unwrap_or("UNKNOWN")
                        .to_owned();
                    let _previous = self.aborted.insert(canonical(id), reason);
                }
            }
            None => {
                let _fresh = self.delivered.insert(canonical(id));
            }
        }
    }
}

fn canonical(value: &Value) -> String {
    value.to_string()
}

fn single_kind(id: &Value) -> bool {
    id.as_object().is_some_and(|object| object.len() == 1)
}

fn id_parts(id: &Map<String, Value>) -> Option<(String, Map<String, Value>)> {
    let mut entries = id.iter();
    let (kind, body) = entries.next()?;
    if entries.next().is_some() {
        return None;
    }
    Some((kind.clone(), body.as_object().cloned().unwrap_or_default()))
}

fn key_parts(key: &str) -> Option<(String, Map<String, Value>)> {
    serde_json::from_str::<Value>(key)
        .ok()?
        .as_object()
        .and_then(id_parts)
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
    fn canonical_ids_sort_nested_keys() {
        let first: Value =
            serde_json::from_str(r#"{"x":{"b":1,"a":[{"d":2,"c":3}]}}"#).expect("first");
        let second: Value =
            serde_json::from_str(r#"{"x":{"a":[{"c":3,"d":2}],"b":1}}"#).expect("second");
        assert_eq!(canonical(&first), canonical(&second));
        assert_eq!(canonical(&first), r#"{"x":{"a":[{"c":3,"d":2}],"b":1}}"#);
    }

    #[test]
    fn an_event_without_an_id_records_nothing_but_the_end() {
        let found = ledger(&[r#"{"lastMessage":true}"#]);
        assert!(found.ended());
        assert_eq!(found.gaps(&["targetCompleted"]), Vec::<EventGap>::new());
    }
}
