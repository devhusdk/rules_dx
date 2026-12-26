use alloc::collections::{BTreeMap, BTreeSet};
use std::io::BufRead;

use super::ledger::{key, non_empty};
use super::proto::aborted::AbortReason;
use super::proto::build_event::Payload;
use super::proto::build_event_id::Id;
use super::{BepError, Events};

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct RootCause {
    pub label: String,
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnbuiltTarget {
    pub causes: Option<BTreeSet<RootCause>>,
    pub label: String,
}

struct Failed {
    label: String,
    own: Option<RootCause>,
    links: Vec<Vec<u8>>,
}

#[inline]
pub fn collect_root_causes<R>(reader: R) -> Result<Vec<UnbuiltTarget>, BepError>
where
    R: BufRead,
{
    let mut reported: BTreeMap<Vec<u8>, RootCause> = BTreeMap::new();
    let mut failed = Vec::new();
    let mut stream = Events::new(reader);
    while let Some((_, event)) = stream.next_event()? {
        let Some(id) = event.id.and_then(|wrapper| wrapper.id) else {
            continue;
        };
        let reason = match event.payload {
            Some(Payload::Action(action)) if !action.success => non_empty(&action.r#type),
            Some(Payload::Aborted(aborted)) => match aborted.reason() {
                reason @ (AbortReason::AnalysisFailure | AbortReason::LoadingFailure) => {
                    Some(reason.as_str_name().to_owned())
                }
                AbortReason::Skipped | AbortReason::NoBuild => continue,
                _ => None,
            },
            Some(Payload::Completed(completed)) if !completed.success => None,
            _ => continue,
        };
        let label = label_of(&id).to_owned();
        let own = reason.map(|reason| RootCause {
            label: label.clone(),
            reason,
        });
        if matches!(id, Id::TargetCompleted(_) | Id::TargetConfigured(_)) {
            failed.push(Failed {
                label,
                own,
                links: event
                    .children
                    .into_iter()
                    .filter_map(|child| child.id)
                    .filter(is_cause)
                    .map(|child| key(&child))
                    .collect(),
            });
        } else if let Some(cause) = own {
            let _previous = reported.insert(key(&id), cause);
        }
    }
    Ok(failed
        .into_iter()
        .map(|target| UnbuiltTarget {
            causes: if target.links.is_empty() {
                target.own.map(|cause| BTreeSet::from([cause]))
            } else {
                target
                    .links
                    .iter()
                    .map(|link| reported.get(link).cloned())
                    .collect()
            },
            label: target.label,
        })
        .collect())
}

const fn is_cause(id: &Id) -> bool {
    matches!(
        *id,
        Id::ActionCompleted(_) | Id::ConfiguredLabel(_) | Id::UnconfiguredLabel(_)
    )
}

fn label_of(id: &Id) -> &str {
    match *id {
        Id::TargetCompleted(ref target) => &target.label,
        Id::TargetConfigured(ref target) => &target.label,
        Id::ActionCompleted(ref action) => &action.label,
        Id::ConfiguredLabel(ref target) => &target.label,
        Id::UnconfiguredLabel(ref target) => &target.label,
        _ => "",
    }
}

#[cfg(test)]
mod tests {
    use super::{RootCause, UnbuiltTarget, collect_root_causes};
    use crate::fixture::stream;

    type Causes = Option<&'static [(&'static str, &'static str)]>;

    const ACTION: &str = r#"{"actionCompleted":{"primaryOutput":"out/v","label":"//a:lib","configuration":{"id":"c1"}}}"#;
    const LABEL: &str = r#"{"configuredLabel":{"label":"//a:lib","configuration":{"id":"c1"}}}"#;

    fn ended(payload: &str, links: &[&str]) -> String {
        format!(
            r#"{{"id":{{"targetCompleted":{{"label":"//a:top"}}}},"children":[{}],{payload}}}"#,
            links.join(",")
        )
    }

    #[test]
    fn an_unbuilt_target_names_the_action_or_analysis_error_below_it() {
        const NOT_BUILT: &str = r#""completed":{"success":false}"#;
        let action = format!(r#"{{"id":{ACTION},"action":{{"success":false,"type":"Validate"}}}}"#);
        let analysis = format!(r#"{{"id":{LABEL},"aborted":{{"reason":"ANALYSIS_FAILURE"}}}}"#);
        let cases: [(&str, Vec<String>, Causes); 8] = [
            (
                "a failed action below it",
                vec![action.clone(), ended(NOT_BUILT, &[ACTION])],
                Some(&[("Validate", "//a:lib")]),
            ),
            (
                "the action is reported later",
                vec![ended(NOT_BUILT, &[ACTION]), action.clone()],
                Some(&[("Validate", "//a:lib")]),
            ),
            (
                "an analysis error below it",
                vec![
                    analysis.clone(),
                    ended(r#""aborted":{"reason":"ANALYSIS_FAILURE"}"#, &[LABEL]),
                ],
                Some(&[("ANALYSIS_FAILURE", "//a:lib")]),
            ),
            (
                "two causes",
                vec![action, analysis, ended(NOT_BUILT, &[ACTION, LABEL])],
                Some(&[("ANALYSIS_FAILURE", "//a:lib"), ("Validate", "//a:lib")]),
            ),
            (
                "its own analysis error",
                vec![ended(r#""aborted":{"reason":"ANALYSIS_FAILURE"}"#, &[])],
                Some(&[("ANALYSIS_FAILURE", "//a:top")]),
            ),
            (
                "a cause that was never reported",
                vec![ended(NOT_BUILT, &[ACTION])],
                None,
            ),
            ("no cause", vec![ended(NOT_BUILT, &[])], None),
            (
                "an abort that says nothing about the target",
                vec![ended(r#""aborted":{"reason":"OUT_OF_MEMORY"}"#, &[])],
                None,
            ),
        ];
        for (name, events, causes) in cases {
            let expected = UnbuiltTarget {
                causes: causes.map(|causes| {
                    causes
                        .iter()
                        .map(|&(reason, label)| RootCause {
                            label: label.to_owned(),
                            reason: reason.to_owned(),
                        })
                        .collect()
                }),
                label: "//a:top".to_owned(),
            };
            assert_eq!(
                collect_root_causes(stream(&events.join("\n"))),
                Ok(vec![expected]),
                "{name}"
            );
        }
    }

    #[test]
    fn built_and_skipped_targets_have_no_cause() {
        let events = [
            ended(r#""completed":{"success":true}"#, &[]),
            ended(r#""aborted":{"reason":"SKIPPED"}"#, &[]),
        ];
        assert_eq!(collect_root_causes(stream(&events.join("\n"))), Ok(vec![]));
    }
}
