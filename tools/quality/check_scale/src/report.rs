use serde::{Deserialize, Serialize};

use crate::generate::Mix;

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub(crate) struct Setup {
    pub targets: usize,
    pub mix: Mix,
    pub heap_mb: u64,
    pub bazel_options: Vec<String>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Report {
    pub commit: String,
    pub setup: Setup,
    pub hub: Edited,
    pub leaf: Edited,
    pub phases: Phases,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Edited {
    pub dependents: usize,
    pub file: String,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Phases {
    pub cold: Numbers,
    pub warm: Numbers,
    pub leaf_edit: Numbers,
    pub hub_edit: Numbers,
}

impl Phases {
    const fn named(&self) -> [(&'static str, &Numbers); 4] {
        [
            ("Cold", &self.cold),
            ("Warm", &self.warm),
            ("Edit of a file without dependents", &self.leaf_edit),
            ("Edit of the file with the most dependents", &self.hub_edit),
        ]
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Numbers {
    pub configured_targets: u64,
    pub configured_targets_and_aspects: u64,
    pub actions: u64,
    pub executed_actions: u64,
    pub cache_hits: u64,
    pub repositories: u64,
    pub peak_heap_bytes: u64,
    pub wall_ms: u64,
}

impl Report {
    pub(crate) fn json(&self) -> Result<String, String> {
        serde_json::to_string_pretty(self)
            .map(|text| format!("{text}\n"))
            .map_err(|error| format!("cannot write the report as JSON: {error}"))
    }
}

pub(crate) fn compare(before: &Report, after: &Report) -> Result<String, String> {
    if before.setup != after.setup {
        return Err(format!(
            "the reports have different setups, so their numbers do not compare: {:?} and {:?}",
            before.setup, after.setup
        ));
    }
    if (&before.leaf, &before.hub) != (&after.leaf, &after.hub) {
        return Err(format!(
            "the reports edited different files, so their numbers do not compare: {:?}, {:?} and {:?}, {:?}",
            before.leaf, before.hub, after.leaf, after.hub
        ));
    }
    let mut table = format!(
        "| | {} | {} | Change |\n| --- | --- | --- | --- |\n",
        before.commit, after.commit
    );
    for ((phase, old), (_, new)) in before.phases.named().into_iter().zip(after.phases.named()) {
        table.extend(rows(old, new).map(|(name, old, new)| {
            let change = i128::from(new).saturating_sub(i128::from(old));
            format!("| {phase}: {name} | {old} | {new} | {change:+} |\n")
        }));
    }
    Ok(table)
}

const fn rows(before: &Numbers, after: &Numbers) -> [(&'static str, u64, u64); 8] {
    [
        (
            "configured targets (without aspects)",
            before.configured_targets,
            after.configured_targets,
        ),
        (
            "configured targets and aspects",
            before.configured_targets_and_aspects,
            after.configured_targets_and_aspects,
        ),
        ("actions", before.actions, after.actions),
        (
            "executed actions",
            before.executed_actions,
            after.executed_actions,
        ),
        (
            "actions from a disk or remote cache",
            before.cache_hits,
            after.cache_hits,
        ),
        ("repositories", before.repositories, after.repositories),
        (
            "peak heap (bytes)",
            before.peak_heap_bytes,
            after.peak_heap_bytes,
        ),
        (
            "wall time (ms, information only)",
            before.wall_ms,
            after.wall_ms,
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::{Edited, Numbers, Phases, Report, Setup, compare};
    use crate::generate::Mix;

    fn numbers(actions: u64) -> Numbers {
        Numbers {
            configured_targets: 10,
            configured_targets_and_aspects: 25,
            actions,
            executed_actions: 9,
            cache_hits: 1,
            repositories: 3,
            peak_heap_bytes: 5000,
            wall_ms: 7,
        }
    }

    fn report(commit: &str, actions: u64) -> Report {
        Report {
            commit: commit.to_owned(),
            setup: Setup {
                targets: 200,
                mix: Mix::Go,
                heap_mb: 4096,
                bazel_options: vec!["--nobuild".to_owned()],
            },
            hub: Edited {
                dependents: 4,
                file: "a/value.go".to_owned(),
            },
            leaf: Edited {
                dependents: 0,
                file: "b/value.go".to_owned(),
            },
            phases: Phases {
                cold: numbers(100),
                warm: numbers(0),
                leaf_edit: numbers(actions),
                hub_edit: numbers(50),
            },
        }
    }

    #[test]
    fn a_report_reads_back_from_its_json() {
        let written = report("a", 100);
        let read: Report = serde_json::from_str(&written.json().expect("json")).expect("a report");
        assert_eq!(read, written);
    }

    #[test]
    fn a_comparison_shows_each_change_with_its_sign() {
        let table = compare(&report("a", 100), &report("b", 70)).expect("one setup");
        for row in [
            "| Edit of a file without dependents: actions | 100 | 70 | -30 |",
            "| Cold: actions | 100 | 100 | +0 |",
            "| Warm: actions | 0 | 0 | +0 |",
            "| Edit of the file with the most dependents: actions | 50 | 50 | +0 |",
            "| Cold: configured targets (without aspects) | 10 | 10 | +0 |",
            "| Cold: configured targets and aspects | 25 | 25 | +0 |",
            "| Cold: executed actions | 9 | 9 | +0 |",
            "| Cold: actions from a disk or remote cache | 1 | 1 | +0 |",
        ] {
            assert!(table.contains(row), "{row}: {table}");
        }
        let grown = compare(&report("a", 70), &report("b", 100)).expect("one setup");
        assert!(
            grown.contains("| Edit of a file without dependents: actions | 70 | 100 | +30 |"),
            "{grown}"
        );
    }

    #[test]
    fn reports_of_different_setups_do_not_compare() {
        let before = report("a", 100);
        let setups = [
            Setup {
                targets: 400,
                ..before.setup.clone()
            },
            Setup {
                mix: Mix::Mixed,
                ..before.setup.clone()
            },
            Setup {
                heap_mb: 8192,
                ..before.setup.clone()
            },
            Setup {
                targets: before.setup.targets,
                mix: before.setup.mix,
                heap_mb: before.setup.heap_mb,
                bazel_options: Vec::new(),
            },
        ];
        for setup in setups {
            let after = Report {
                setup,
                ..before.clone()
            };
            let _refused = compare(&before, &after).unwrap_err();
        }
    }

    #[test]
    fn reports_of_different_edits_do_not_compare() {
        let before = report("a", 100);
        for edited in [
            Edited {
                dependents: 7,
                file: before.hub.file.clone(),
            },
            Edited {
                dependents: before.hub.dependents,
                file: "c/value.go".to_owned(),
            },
        ] {
            for after in [
                Report {
                    hub: edited.clone(),
                    ..before.clone()
                },
                Report {
                    leaf: edited.clone(),
                    ..before.clone()
                },
            ] {
                let _refused = compare(&before, &after).unwrap_err();
            }
        }
    }
}
