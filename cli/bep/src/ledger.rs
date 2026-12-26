use alloc::collections::BTreeMap;
use std::collections::HashSet;

use crate::kind_name;
use crate::proto::BuildEvent;
use crate::proto::aborted::AbortReason as Reason;
use crate::proto::build_event::Payload;
use crate::proto::build_event_id::{ConfigurationId, Id};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EventGap {
    pub aborted: Option<String>,
    pub aspect: Option<String>,
    pub attempt: Option<u32>,
    pub configuration: Option<String>,
    pub detail: Option<String>,
    pub kind: String,
    pub label: Option<String>,
    pub run: Option<u32>,
    pub shard: Option<u32>,
}

impl EventGap {
    #[must_use]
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
    #[inline]
    pub fn is_follow_on(&self) -> bool {
        self.aborted.as_deref() == Some("INCOMPLETE")
    }

    #[must_use]
    #[inline]
    pub fn is_skipped(&self) -> bool {
        self.aborted.as_deref() == Some("SKIPPED")
    }

    #[must_use]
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
pub struct EventLedger {
    aborted: BTreeMap<Vec<u8>, EventGap>,
    announced: BTreeMap<Vec<u8>, Id>,
    delivered: HashSet<Vec<u8>>,
    ended: bool,
    kinds: Option<&'static [&'static str]>,
}

impl EventLedger {
    #[must_use]
    #[inline]
    pub const fn ended(&self) -> bool {
        self.ended
    }

    #[must_use]
    #[inline]
    pub fn gaps(&self, kinds: &[&str]) -> Vec<EventGap> {
        let mut gaps = Vec::new();
        for (key, id) in &self.announced {
            if !self.delivered.contains(key)
                && !self.aborted.contains_key(key)
                && kinds.contains(&kind_name(id))
            {
                gaps.push(gap(id));
            }
        }
        for (key, aborted) in &self.aborted {
            if !self.delivered.contains(key) && kinds.contains(&aborted.kind.as_str()) {
                gaps.push(aborted.clone());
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

    #[inline]
    pub fn observe(&mut self, event: &BuildEvent) {
        let kinds = self.kinds;
        if event.last_message {
            self.ended = true;
        }
        for child in event
            .children
            .iter()
            .filter_map(|child| child.id.as_ref())
            .filter(|child| tracks(kinds, child))
        {
            let _entry = self
                .announced
                .entry(key(child))
                .or_insert_with(|| child.clone());
        }
        let Some(id) = event.id.as_ref().and_then(|id| id.id.as_ref()) else {
            return;
        };
        if !tracks(kinds, id) {
            return;
        }
        if let Some(payload) = event.payload.as_ref()
            && let Payload::Aborted(ref aborted) = *payload
        {
            let reason = Reason::try_from(aborted.reason)
                .unwrap_or(Reason::Unknown)
                .as_str_name()
                .to_owned();
            let _previous = self.aborted.insert(
                key(id),
                EventGap {
                    aborted: Some(reason),
                    detail: non_empty(&aborted.description),
                    ..gap(id)
                },
            );
        } else {
            let _fresh = self.delivered.insert(key(id));
        }
    }

    #[must_use]
    #[inline]
    pub fn tracking(kinds: &'static [&'static str]) -> Self {
        Self {
            kinds: Some(kinds),
            ..Self::default()
        }
    }
}

pub(crate) fn key(id: &Id) -> Vec<u8> {
    let mut encoded = Vec::with_capacity(id.encoded_len());
    id.encode(&mut encoded);
    encoded
}

fn tracks(wanted: Option<&[&str]>, id: &Id) -> bool {
    wanted.is_none_or(|allowed| allowed.contains(&kind_name(id)))
}

pub(crate) fn configuration_id(configuration: Option<&ConfigurationId>) -> Option<String> {
    configuration
        .map(|config| config.id.clone())
        .filter(|id| !id.is_empty())
}

pub(crate) fn non_empty(text: &str) -> Option<String> {
    (!text.is_empty()).then(|| text.to_owned())
}

fn index(value: i32) -> Option<u32> {
    u32::try_from(value).ok().filter(|index| *index > 0)
}

fn gap(id: &Id) -> EventGap {
    let mut gap = EventGap {
        aborted: None,
        aspect: None,
        attempt: None,
        configuration: None,
        detail: None,
        kind: kind_name(id).to_owned(),
        label: None,
        run: None,
        shard: None,
    };
    match *id {
        Id::TargetConfigured(ref target) => {
            gap.label = non_empty(&target.label);
            gap.aspect = non_empty(&target.aspect);
        }
        Id::TargetCompleted(ref target) => {
            gap.label = non_empty(&target.label);
            gap.aspect = non_empty(&target.aspect);
            gap.configuration = configuration_id(target.configuration.as_ref());
        }
        Id::TestResult(ref result) => {
            gap.label = non_empty(&result.label);
            gap.configuration = configuration_id(result.configuration.as_ref());
            gap.run = index(result.run);
            gap.shard = index(result.shard);
            gap.attempt = index(result.attempt);
        }
        Id::TestSummary(ref summary) => {
            gap.label = non_empty(&summary.label);
            gap.configuration = configuration_id(summary.configuration.as_ref());
        }
        Id::TargetSummary(ref summary) => {
            gap.label = non_empty(&summary.label);
            gap.configuration = configuration_id(summary.configuration.as_ref());
        }
        Id::ConfiguredLabel(ref configured) => {
            gap.label = non_empty(&configured.label);
            gap.configuration = configuration_id(configured.configuration.as_ref());
        }
        Id::UnconfiguredLabel(ref unconfigured) => gap.label = non_empty(&unconfigured.label),
        Id::ActionCompleted(ref action) => {
            gap.label = non_empty(&action.label);
            gap.configuration = configuration_id(action.configuration.as_ref());
        }
        Id::Unknown(_)
        | Id::Progress(_)
        | Id::Started(_)
        | Id::UnstructuredCommandLine(_)
        | Id::StructuredCommandLine(_)
        | Id::WorkspaceStatus(_)
        | Id::OptionsParsed(_)
        | Id::Fetch(_)
        | Id::Configuration(_)
        | Id::Pattern(_)
        | Id::PatternSkipped(_)
        | Id::NamedSet(_)
        | Id::TestProgress(_)
        | Id::BuildFinished(_)
        | Id::BuildToolLogs(_)
        | Id::BuildMetrics(_)
        | Id::Workspace(_)
        | Id::BuildMetadata(_)
        | Id::ConvenienceSymlinksIdentified(_)
        | Id::ExecRequest(_)
        | Id::SkyvalueUploaded(_)
        | Id::Package(_) => {}
    }
    gap
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::fixture::event;

    fn ledger(lines: &[&str]) -> EventLedger {
        let mut ledger = EventLedger::default();
        for line in lines {
            ledger.observe(&event(line));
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
            r#"{"id":{"targetCompleted":{"label":"//a:i","aspect":"//q.bzl%a"}},"aborted":{"reason":"SKIPPED","description":"no SDK"}}"#,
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
        assert_eq!(targets[0].detail, None);
        assert!(targets[1].is_skipped());
        assert_eq!(targets[1].detail.as_deref(), Some("no SDK"));
        assert_eq!(targets[1].outcome(), "skipped");
        assert!(targets[1].describe().contains("(//q.bzl%a)"));
        assert_eq!(targets[2].outcome(), "timeout");
        assert_eq!(
            found.gaps(&["targetConfigured"])[0].outcome(),
            "failed_to_build"
        );
    }

    #[test]
    fn an_announced_skyvalue_upload_is_a_gap_of_its_own_kind() {
        let found = ledger(&[
            r#"{"id":{"progress":{"opaqueCount":1}},"children":[{"skyvalueUploaded":{"key":"k"}}]}"#,
        ]);
        let gaps = found.gaps(&["skyvalueUploaded"]);
        assert_eq!(gaps.len(), 1);
        assert_eq!(gaps[0].kind, "skyvalueUploaded");
        assert_eq!(gaps[0].label, None);
    }

    #[test]
    fn a_package_that_fails_to_load_is_a_gap_of_its_own_kind() {
        let found = ledger(&[
            r#"{"id":{"package":{"name":"//a"}},"aborted":{"reason":"LOADING_FAILURE","description":"no such package"}}"#,
        ]);
        let gaps = found.gaps(&["package"]);
        assert_eq!(gaps.len(), 1);
        assert_eq!(gaps[0].kind, "package");
        assert_eq!(gaps[0].label, None);
        assert_eq!(gaps[0].detail.as_deref(), Some("no such package"));
        assert_eq!(gaps[0].outcome(), "failed_to_build");
    }

    #[test]
    fn a_tracking_ledger_reports_only_its_kinds() {
        let mut found = EventLedger::tracking(&["targetCompleted"]);
        found.observe(&event(
            r#"{"id":{"started":{}},"children":[{"targetCompleted":{"label":"//a:t"}},{"testResult":{"label":"//a:t"}}]}"#,
        ));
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
            found.observe(&event(line));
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
