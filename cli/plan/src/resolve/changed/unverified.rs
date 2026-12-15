use alloc::collections::{BTreeMap, BTreeSet};
use std::collections::HashSet;

use serde_json::Value;

pub const COVERAGE_TESTS: &str = "coverage_tests";
pub const FAILED: &str = "failed";
pub const FORMAT: &str = "format";
pub const GENERATE: &str = "generate";
pub const LINT: &str = "lint";
pub const TARGETS: &str = "targets";
pub const TESTS: &str = "tests";
pub const TYPECHECK: &str = "typecheck";

pub type Unverified = BTreeMap<String, Vec<String>>;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RunRecord {
    failed: BTreeSet<String>,
    passed: BTreeSet<String>,
    phases: BTreeMap<String, bool>,
}

impl RunRecord {
    #[inline]
    pub fn observe(&mut self, event: &Value) {
        let text = |key: &str| event.get(key).and_then(Value::as_str);
        match text("event") {
            Some("test_outcome") if event.get("final").and_then(Value::as_bool) != Some(false) => {
                let (Some(target), Some(outcome)) = (text("target"), text("outcome")) else {
                    return;
                };
                let set = if outcome == "passed" {
                    &mut self.passed
                } else {
                    &mut self.failed
                };
                let _new = set.insert(target.to_owned());
            }
            Some("build_failure") => {
                if let Some(target) = text("target") {
                    let _new = self.failed.insert(target.to_owned());
                }
            }
            Some("diagnostic") if text("severity") == Some("error") => {
                let origins = event.get("origins").and_then(Value::as_array);
                for origin in origins.into_iter().flatten() {
                    if let Some(target) = origin.get("target").and_then(Value::as_str) {
                        let _new = self.failed.insert(target.to_owned());
                    }
                }
            }
            Some("phase_finished") => {
                let Some(label) = text("phase") else {
                    return;
                };
                let name = label.rsplit('/').next().unwrap_or(label);
                let clean = event.get("exit_code").and_then(Value::as_i64) == Some(0);
                let _known = self
                    .phases
                    .entry(name.to_owned())
                    .and_modify(|seen| *seen &= clean)
                    .or_insert(clean);
            }
            _ => {}
        }
    }

    #[inline]
    pub fn verify(&mut self, label: &str) {
        let _new = self.passed.insert(label.to_owned());
    }

    #[inline]
    #[must_use]
    pub fn unverified(&self, selected: &Unverified, code: i32) -> Unverified {
        let mut kept = Unverified::new();
        if code == 0i32 {
            return kept;
        }
        for (category, labels) in selected {
            let clean =
                phase_of(category).is_some_and(|phase| self.phases.get(phase) == Some(&true));
            let by_outcome = matches!(category.as_str(), TESTS | TARGETS);
            let left: Vec<String> = labels
                .iter()
                .filter(|label| {
                    self.failed.contains(*label)
                        || !(clean || by_outcome && self.passed.contains(*label))
                })
                .cloned()
                .collect();
            if !left.is_empty() {
                drop(kept.insert(category.clone(), left));
            }
        }
        let listed: HashSet<&str> = selected.values().flatten().map(String::as_str).collect();
        let outside: Vec<String> = self
            .failed
            .iter()
            .filter(|label| !listed.contains(label.as_str()))
            .cloned()
            .collect();
        if !outside.is_empty() {
            kept.entry(FAILED.to_owned()).or_default().extend(outside);
        }
        kept
    }
}

fn phase_of(category: &str) -> Option<&'static str> {
    match category {
        TESTS => Some("test"),
        COVERAGE_TESTS => Some("coverage"),
        FORMAT => Some("format"),
        GENERATE => Some("generate"),
        LINT => Some("lint"),
        TYPECHECK => Some("typecheck"),
        _ => None,
    }
}

#[inline]
#[must_use]
pub fn carried(previous: &Unverified, exists: impl Fn(&str, &str) -> bool) -> Unverified {
    previous
        .iter()
        .filter_map(|(category, labels)| {
            let left: Vec<String> = labels
                .iter()
                .filter(|label| exists(category, label))
                .cloned()
                .collect();
            (!left.is_empty()).then(|| (category.clone(), left))
        })
        .collect()
}
