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
    pub configured_targets: u64,
    pub configured_targets_and_aspects: u64,
    pub actions: u64,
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
    let mut table = format!(
        "| | {} | {} | Change |\n| --- | --- | --- | --- |\n",
        before.commit, after.commit
    );
    table.extend(
        [
            (
                "Configured targets (without aspects)",
                before.configured_targets,
                after.configured_targets,
            ),
            (
                "Configured targets and aspects",
                before.configured_targets_and_aspects,
                after.configured_targets_and_aspects,
            ),
            ("Actions", before.actions, after.actions),
            ("Repositories", before.repositories, after.repositories),
            (
                "Peak heap (bytes)",
                before.peak_heap_bytes,
                after.peak_heap_bytes,
            ),
            (
                "Wall time (ms, information only)",
                before.wall_ms,
                after.wall_ms,
            ),
        ]
        .map(|(name, old, new)| {
            let change = i128::from(new).saturating_sub(i128::from(old));
            format!("| {name} | {old} | {new} | {change:+} |\n")
        }),
    );
    Ok(table)
}

#[cfg(test)]
mod tests {
    use super::{Report, Setup, compare};
    use crate::generate::Mix;

    fn report(commit: &str, actions: u64) -> Report {
        Report {
            commit: commit.to_owned(),
            setup: Setup {
                targets: 200,
                mix: Mix::Go,
                heap_mb: 4096,
                bazel_options: vec!["--nobuild".to_owned()],
            },
            configured_targets: 10,
            configured_targets_and_aspects: 25,
            actions,
            repositories: 3,
            peak_heap_bytes: 5000,
            wall_ms: 7,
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
        assert!(table.contains("| Actions | 100 | 70 | -30 |"), "{table}");
        assert!(table.contains("| Repositories | 3 | 3 | +0 |"), "{table}");
        for row in [
            "| Configured targets (without aspects) | 10 | 10 | +0 |",
            "| Configured targets and aspects | 25 | 25 | +0 |",
        ] {
            assert!(table.contains(row), "{row}: {table}");
        }
        let grown = compare(&report("a", 70), &report("b", 100)).expect("one setup");
        assert!(grown.contains("| Actions | 70 | 100 | +30 |"), "{grown}");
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
}
