use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
/// The set status type.
pub enum SetStatus {
    /// The current case.
    Current,
    /// The failed case.
    Failed,
    /// The pinned case.
    Pinned,
    /// The unsupported case.
    Unsupported,
    /// The updated case.
    Updated,
}

#[derive(Clone, Debug, Eq, PartialEq)]
/// The set outcome type.
pub struct SetOutcome {
    /// The set field.
    pub set: String,
    /// The status field.
    pub status: SetStatus,
}

#[derive(Clone, Debug, Eq, PartialEq)]
/// The reported status type.
pub enum ReportedStatus {
    /// The blocked case.
    Blocked,
    /// The current case.
    Current,
    /// The failed case.
    Failed,
    /// The pinned case.
    Pinned,
    /// The unsupported case.
    Unsupported,
    /// The updated case.
    Updated,
}

#[derive(Clone, Debug, Eq, PartialEq)]
/// The reported outcome type.
pub struct ReportedOutcome {
    /// The set field.
    pub set: String,
    /// The status field.
    pub status: ReportedStatus,
}

#[derive(Clone, Debug, Eq, PartialEq)]
/// The update report type.
pub struct UpdateReport {
    /// The outcomes field.
    pub outcomes: Vec<ReportedOutcome>,
    /// The overall failure field.
    pub overall_failure: bool,
}

impl UpdateReport {
    #[must_use]
    /// Successes.
    #[inline]
    pub fn successes(&self) -> Vec<String> {
        self.outcomes
            .iter()
            .filter(|outcome| {
                matches!(
                    outcome.status,
                    ReportedStatus::Updated | ReportedStatus::Current | ReportedStatus::Pinned
                )
            })
            .map(|outcome| outcome.set.clone())
            .collect()
    }

    #[must_use]
    /// Failures.
    #[inline]
    pub fn failures(&self) -> Vec<String> {
        self.outcomes
            .iter()
            .filter(|outcome| {
                matches!(
                    outcome.status,
                    ReportedStatus::Unsupported | ReportedStatus::Failed
                )
            })
            .map(|outcome| outcome.set.clone())
            .collect()
    }

    #[must_use]
    /// Blocked.
    #[inline]
    pub fn blocked(&self) -> Vec<String> {
        self.outcomes
            .iter()
            .filter(|outcome| outcome.status == ReportedStatus::Blocked)
            .map(|outcome| outcome.set.clone())
            .collect()
    }
}

#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
/// The aggregate error type.
pub enum AggregateError {
    #[error("update set {set:?} has no reported result; refusing to guess")]
    /// The missing result case.
    MissingResult { set: String },
}

/// Aggregate.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn aggregate(
    selected: &[String],
    results: &[SetOutcome],
    depends_on: &BTreeMap<String, Vec<String>>,
) -> Result<UpdateReport, AggregateError> {
    let selected_sets: BTreeSet<String> = selected.iter().cloned().collect();
    let mut reported: BTreeMap<String, ReportedStatus> = BTreeMap::new();
    for result in results {
        if !selected_sets.contains(&result.set) {
            continue;
        }
        let status = match result.status {
            SetStatus::Updated => ReportedStatus::Updated,
            SetStatus::Current => ReportedStatus::Current,
            SetStatus::Pinned => ReportedStatus::Pinned,
            SetStatus::Unsupported => ReportedStatus::Unsupported,
            SetStatus::Failed => ReportedStatus::Failed,
        };
        if reported.get(&result.set).is_some_and(|prior| {
            matches!(*prior, ReportedStatus::Unsupported | ReportedStatus::Failed)
        }) {
            continue;
        }
        drop(reported.insert(result.set.clone(), status));
    }
    let failed: BTreeSet<String> = reported
        .iter()
        .filter_map(|(set, status)| {
            if matches!(
                *status,
                ReportedStatus::Unsupported | ReportedStatus::Failed
            ) {
                Some(set.clone())
            } else {
                None
            }
        })
        .collect();
    for set in &selected_sets {
        if reported.contains_key(set) {
            continue;
        }
        if depends_on_failed(set, depends_on, &failed) {
            drop(reported.insert(set.clone(), ReportedStatus::Blocked));
        } else {
            debug_assert!(results_missing(set, results));
            return Err(AggregateError::MissingResult { set: set.clone() });
        }
    }
    let overall_failure = reported.values().any(|status| {
        matches!(
            *status,
            ReportedStatus::Unsupported | ReportedStatus::Failed
        )
    });
    let mut outcomes: Vec<ReportedOutcome> = reported
        .into_iter()
        .map(|(set, status)| ReportedOutcome { set, status })
        .collect();
    outcomes.sort_by(|left, right| left.set.cmp(&right.set));
    Ok(UpdateReport {
        outcomes,
        overall_failure,
    })
}

#[must_use]
/// Depends on failed.
#[inline]
pub fn depends_on_failed(
    set: &str,
    depends_on: &BTreeMap<String, Vec<String>>,
    failed: &BTreeSet<String>,
) -> bool {
    let mut visited = BTreeSet::new();
    let mut stack: Vec<String> = depends_on.get(set).cloned().unwrap_or_default();
    while let Some(next) = stack.pop() {
        if !visited.insert(next.clone()) {
            continue;
        }
        if failed.contains(&next) {
            return true;
        }
        if let Some(parents) = depends_on.get(&next) {
            stack.extend(parents.iter().cloned());
        }
    }
    false
}

#[must_use]
/// Results missing.
#[inline]
pub fn results_missing(set: &str, results: &[SetOutcome]) -> bool {
    !results.iter().any(|result| result.set == set)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sets(words: &[&str]) -> Vec<String> {
        words.iter().copied().map(str::to_owned).collect()
    }

    fn outcomes(pairs: &[(&str, SetStatus)]) -> Vec<SetOutcome> {
        pairs
            .iter()
            .map(|pair| SetOutcome {
                set: pair.0.to_owned(),
                status: pair.1,
            })
            .collect()
    }

    fn empty_deps() -> BTreeMap<String, Vec<String>> {
        BTreeMap::new()
    }

    #[test]
    fn independent_failure_preserves_success_and_fails_overall() {
        let report = aggregate(
            &sets(&["cargo-lock", "npm-root"]),
            &outcomes(&[
                ("cargo-lock", SetStatus::Updated),
                ("npm-root", SetStatus::Failed),
            ]),
            &empty_deps(),
        )
        .expect("complete results aggregate");
        assert!(report.overall_failure);
        assert_eq!(report.successes(), vec!["cargo-lock".to_owned()]);
        assert_eq!(report.failures(), vec!["npm-root".to_owned()]);
        assert_eq!(report.blocked(), Vec::<String>::new());
    }

    #[test]
    fn all_success_passes_overall() {
        let report = aggregate(
            &sets(&["cargo-lock", "npm-root"]),
            &outcomes(&[
                ("cargo-lock", SetStatus::Updated),
                ("npm-root", SetStatus::Updated),
            ]),
            &empty_deps(),
        )
        .expect("complete results aggregate");
        assert!(!report.overall_failure);
        assert_eq!(report.failures(), Vec::<String>::new());
        assert_eq!(report.blocked(), Vec::<String>::new());
    }

    #[test]
    fn dependent_of_failure_reports_blocked_not_successful() {
        let mut deps = BTreeMap::new();
        drop(deps.insert("app-set".to_owned(), vec!["base-set".to_owned()]));
        let report = aggregate(
            &sets(&["base-set", "app-set"]),
            &outcomes(&[("base-set", SetStatus::Failed)]),
            &deps,
        )
        .expect("dependent blocks");
        assert!(report.overall_failure);
        assert_eq!(report.failures(), vec!["base-set".to_owned()]);
        assert_eq!(report.blocked(), vec!["app-set".to_owned()]);
        assert_eq!(report.successes(), Vec::<String>::new());
    }

    #[test]
    fn transitive_dependent_reports_blocked() {
        let mut deps = BTreeMap::new();
        drop(deps.insert("mid".to_owned(), vec!["base".to_owned()]));
        drop(deps.insert("top".to_owned(), vec!["mid".to_owned()]));
        let report = aggregate(
            &sets(&["base", "mid", "top"]),
            &outcomes(&[("base", SetStatus::Failed)]),
            &deps,
        )
        .expect("transitive dependents block");
        assert_eq!(report.failures(), vec!["base".to_owned()]);
        assert_eq!(report.blocked(), vec!["mid".to_owned(), "top".to_owned()]);
    }

    #[test]
    fn unrelated_set_still_attempts_despite_failure_elsewhere() {
        let mut deps = BTreeMap::new();
        drop(deps.insert("app-set".to_owned(), vec!["base-set".to_owned()]));
        let report = aggregate(
            &sets(&["base-set", "app-set", "other-set"]),
            &outcomes(&[
                ("base-set", SetStatus::Failed),
                ("other-set", SetStatus::Updated),
            ]),
            &deps,
        )
        .expect("independent set attempts");
        assert!(report.overall_failure);
        assert_eq!(report.successes(), vec!["other-set".to_owned()]);
        assert_eq!(report.blocked(), vec!["app-set".to_owned()]);
    }

    #[test]
    fn pinned_and_current_sets_pass_without_claiming_an_update() {
        let report = aggregate(
            &sets(&["go", "uv"]),
            &outcomes(&[("go", SetStatus::Pinned), ("uv", SetStatus::Current)]),
            &empty_deps(),
        )
        .expect("pinned and current aggregate");
        assert!(!report.overall_failure);
        assert_eq!(report.successes(), vec!["go".to_owned(), "uv".to_owned()]);
        assert_eq!(report.failures(), Vec::<String>::new());
    }

    #[test]
    fn unsupported_sets_fail_overall_without_blocking() {
        let report = aggregate(
            &sets(&["cargo", "npm"]),
            &outcomes(&[
                ("cargo", SetStatus::Unsupported),
                ("npm", SetStatus::Updated),
            ]),
            &empty_deps(),
        )
        .expect("unsupported aggregates");
        assert!(report.overall_failure);
        assert_eq!(report.failures(), vec!["cargo".to_owned()]);
        assert_eq!(report.successes(), vec!["npm".to_owned()]);
        assert_eq!(report.blocked(), Vec::<String>::new());
    }

    #[test]
    fn missing_result_without_failed_dependency_errors() {
        let error = aggregate(&sets(&["cargo-lock"]), &[], &empty_deps())
            .expect_err("unexplained gap must error");
        assert_eq!(
            error,
            AggregateError::MissingResult {
                set: "cargo-lock".to_owned()
            }
        );
    }

    #[test]
    fn unselected_results_are_ignored() {
        let report = aggregate(
            &sets(&["cargo-lock"]),
            &outcomes(&[
                ("cargo-lock", SetStatus::Updated),
                ("elsewhere", SetStatus::Failed),
            ]),
            &empty_deps(),
        )
        .expect("unselected results ignored");
        assert!(!report.overall_failure);
        assert_eq!(report.successes(), vec!["cargo-lock".to_owned()]);
    }

    #[test]
    fn report_order_is_sorted_and_deterministic() {
        let report = aggregate(
            &sets(&["b-set", "a-set"]),
            &outcomes(&[("b-set", SetStatus::Updated), ("a-set", SetStatus::Updated)]),
            &empty_deps(),
        )
        .expect("complete results aggregate");
        let order: Vec<&str> = report
            .outcomes
            .iter()
            .map(|outcome| outcome.set.as_str())
            .collect();
        assert_eq!(order, vec!["a-set", "b-set"]);
    }

    #[test]
    fn execution_gaps_parallelism_stays_sequential() {
        let report = aggregate(
            &sets(&["c-set", "a-set", "b-set"]),
            &outcomes(&[
                ("c-set", SetStatus::Updated),
                ("a-set", SetStatus::Updated),
                ("b-set", SetStatus::Updated),
            ]),
            &empty_deps(),
        )
        .expect("complete results aggregate");
        let order: Vec<&str> = report
            .outcomes
            .iter()
            .map(|outcome| outcome.set.as_str())
            .collect();
        assert_eq!(order, vec!["a-set", "b-set", "c-set"]);
        assert!(!report.overall_failure);
    }

    #[test]
    fn a_failure_is_not_hidden_by_a_later_duplicate_result() {
        let report = aggregate(
            &sets(&["cargo-lock"]),
            &outcomes(&[
                ("cargo-lock", SetStatus::Failed),
                ("cargo-lock", SetStatus::Updated),
            ]),
            &empty_deps(),
        )
        .expect("complete results aggregate");
        assert!(report.overall_failure);
        assert_eq!(report.failures(), vec!["cargo-lock".to_owned()]);
    }
}
