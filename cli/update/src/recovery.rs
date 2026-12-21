use alloc::collections::{BTreeMap, BTreeSet};

use super::outcome::{ReportedStatus, UpdateReport};
use dx_process_core::shell;

pub const RECOVERY_CODE: &str = "update_recovery";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RetryMode {
    Apply,
    Check,
}

impl RetryMode {
    const fn prefix(self) -> &'static str {
        match self {
            Self::Apply => "dx update --apply",
            Self::Check => "dx update",
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RecoveryPlan {
    pub message: String,
    pub restore_command: Option<String>,
    pub restore_paths: Vec<String>,
    pub retry_command: String,
    pub retry_sets: Vec<String>,
}

#[must_use]
#[inline]
pub fn retry_sets(report: &UpdateReport) -> Vec<String> {
    let sets: BTreeSet<String> = report
        .outcomes
        .iter()
        .filter(|outcome| {
            matches!(
                outcome.status,
                ReportedStatus::Failed | ReportedStatus::Unsupported | ReportedStatus::Blocked
            )
        })
        .map(|outcome| outcome.set.clone())
        .collect();
    sets.into_iter().collect()
}

fn retry_words(
    report: &UpdateReport,
    retry: &[String],
    packages: &BTreeMap<String, Vec<String>>,
) -> Vec<String> {
    let mut words = Vec::new();
    for set in retry {
        // Why: an unsupported set refuses package selections, so its retry names the whole set.
        let unsupported = report
            .outcomes
            .iter()
            .any(|outcome| &outcome.set == set && outcome.status == ReportedStatus::Unsupported);
        match packages.get(set) {
            Some(names) if !unsupported => {
                words.extend(names.iter().map(|name| format!("{set}:{name}")));
            }
            _ => words.push(set.clone()),
        }
    }
    words
}

#[must_use]
#[inline]
pub fn restore_paths(report: &UpdateReport, locks: &BTreeMap<String, Vec<String>>) -> Vec<String> {
    let mut paths = BTreeSet::new();
    for outcome in &report.outcomes {
        if outcome.status != ReportedStatus::Updated {
            continue;
        }
        if let Some(set_locks) = locks.get(&outcome.set) {
            paths.extend(set_locks.iter().cloned());
        }
    }
    paths.into_iter().collect()
}

#[must_use]
#[inline]
pub fn retry_command(retry: &[String], mode: RetryMode) -> String {
    let mut command = String::from(mode.prefix());
    for set in retry {
        command.push(' ');
        command.push_str(&shell::word(set));
    }
    command
}

#[must_use]
#[inline]
pub fn restore_command(paths: &[String]) -> Option<String> {
    if paths.is_empty() {
        return None;
    }
    let mut command = String::from("git checkout --");
    for path in paths {
        command.push(' ');
        command.push_str(&shell::word(path));
    }
    Some(command)
}

#[must_use]
#[inline]
pub fn recovery_message(plan: &RecoveryPlan, succeeded: usize, failed: usize) -> String {
    let mut message = format!(
        "recovery: rerun `{}` for {} not-updated set(s) ({} succeeded, {} failed); retry is idempotent",
        plan.retry_command,
        plan.retry_sets.len(),
        succeeded,
        failed,
    );
    match plan.restore_command.as_deref() {
        Some(restore) => {
            message.push_str("; to discard kept successes run `");
            message.push_str(restore);
            message.push('`');
        }
        None => {
            message.push_str("; nothing to roll back");
        }
    }
    message
}

#[must_use]
#[inline]
pub fn plan(
    report: &UpdateReport,
    mode: RetryMode,
    locks: &BTreeMap<String, Vec<String>>,
    packages: &BTreeMap<String, Vec<String>>,
) -> Option<RecoveryPlan> {
    if !report.overall_failure {
        return None;
    }
    let retry = retry_sets(report);
    let restore = restore_paths(report, locks);
    let succeeded = report
        .outcomes
        .iter()
        .filter(|outcome| {
            matches!(
                outcome.status,
                ReportedStatus::Updated | ReportedStatus::Current | ReportedStatus::Pinned
            )
        })
        .count();
    let failed = report
        .outcomes
        .iter()
        .filter(|outcome| {
            matches!(
                outcome.status,
                ReportedStatus::Unsupported | ReportedStatus::Failed
            )
        })
        .count();
    let retry_command = retry_command(&retry_words(report, &retry, packages), mode);
    let restore_command = restore_command(&restore);
    let message = recovery_message(
        &RecoveryPlan {
            message: String::new(),
            restore_command: restore_command.clone(),
            restore_paths: restore.clone(),
            retry_command: retry_command.clone(),
            retry_sets: retry.clone(),
        },
        succeeded,
        failed,
    );
    Some(RecoveryPlan {
        message,
        restore_command,
        restore_paths: restore,
        retry_command,
        retry_sets: retry,
    })
}

#[cfg(test)]
mod tests {
    use super::super::outcome::ReportedOutcome;
    use super::*;
    use dx_adopt::lock_hubs::lock_of;

    fn cargo_lock() -> String {
        format!(
            "rust/tests/fixtures/hello/{}",
            lock_of("cargo").expect("hub")
        )
    }

    fn builtin_locks() -> BTreeMap<String, Vec<String>> {
        BTreeMap::from([
            ("cargo".to_owned(), vec![cargo_lock()]),
            (
                "maven".to_owned(),
                vec![lock_of("maven").expect("hub").to_owned()],
            ),
            (
                "npm".to_owned(),
                vec![lock_of("npm").expect("hub").to_owned()],
            ),
        ])
    }

    fn report() -> UpdateReport {
        UpdateReport {
            outcomes: vec![
                ReportedOutcome {
                    set: "cargo".to_owned(),
                    status: ReportedStatus::Updated,
                },
                ReportedOutcome {
                    set: "maven".to_owned(),
                    status: ReportedStatus::Failed,
                },
                ReportedOutcome {
                    set: "npm".to_owned(),
                    status: ReportedStatus::Updated,
                },
            ],
            overall_failure: true,
        }
    }

    #[test]
    fn success_needs_no_recovery() {
        let clean = UpdateReport {
            outcomes: vec![ReportedOutcome {
                set: "cargo".to_owned(),
                status: ReportedStatus::Updated,
            }],
            overall_failure: false,
        };
        assert_eq!(
            plan(&clean, RetryMode::Apply, &builtin_locks(), &BTreeMap::new()),
            None
        );
    }

    #[test]
    fn failed_report_plans_retry_plus_restore() {
        let plan = plan(
            &report(),
            RetryMode::Apply,
            &builtin_locks(),
            &BTreeMap::new(),
        )
        .expect("failed report plans recovery");
        assert_eq!(plan.retry_sets, vec!["maven".to_owned()]);
        assert_eq!(plan.retry_command, "dx update --apply maven");
        assert!(
            plan.restore_paths
                .contains(&lock_of("npm").expect("hub").to_owned())
        );
        assert!(plan.restore_paths.contains(&cargo_lock()));
        let restore = plan.restore_command.expect("kept successes restore");
        assert!(restore.starts_with("git checkout -- "));
        assert!(restore.contains(lock_of("npm").expect("hub")));
        assert!(plan.message.contains("dx update --apply maven"));
        assert!(plan.message.contains("idempotent"));
    }

    #[test]
    fn retry_is_sorted_and_restore_is_deduped() {
        let report = UpdateReport {
            outcomes: vec![
                ReportedOutcome {
                    set: "nuget".to_owned(),
                    status: ReportedStatus::Blocked,
                },
                ReportedOutcome {
                    set: "maven".to_owned(),
                    status: ReportedStatus::Failed,
                },
                ReportedOutcome {
                    set: "cargo".to_owned(),
                    status: ReportedStatus::Updated,
                },
            ],
            overall_failure: true,
        };
        let plan = plan(
            &report,
            RetryMode::Apply,
            &builtin_locks(),
            &BTreeMap::new(),
        )
        .expect("recovery");
        assert_eq!(
            plan.retry_sets,
            vec!["maven".to_owned(), "nuget".to_owned()]
        );
        assert_eq!(plan.retry_command, "dx update --apply maven nuget");
        let mut sorted = plan.restore_paths.clone();
        sorted.sort();
        assert_eq!(plan.restore_paths, sorted);
    }

    #[test]
    fn retry_command_is_idempotent_shape() {
        let go = ["go".to_owned()];
        assert_eq!(retry_command(&[], RetryMode::Apply), "dx update --apply");
        assert_eq!(retry_command(&go, RetryMode::Apply), "dx update --apply go");
        assert_eq!(retry_command(&[], RetryMode::Check), "dx update");
        assert_eq!(retry_command(&go, RetryMode::Check), "dx update go");
    }

    #[test]
    fn check_mode_retry_omits_apply() {
        let plan = plan(
            &report(),
            RetryMode::Check,
            &builtin_locks(),
            &BTreeMap::new(),
        )
        .expect("failed report plans recovery");
        assert_eq!(plan.retry_command, "dx update maven");
        assert!(plan.message.contains("rerun `dx update maven`"));
        assert!(!plan.message.contains("--apply"));
    }

    #[test]
    fn unsupported_sets_retry_but_pinned_and_current_never_restore() {
        let report = UpdateReport {
            outcomes: vec![
                ReportedOutcome {
                    set: "cargo".to_owned(),
                    status: ReportedStatus::Unsupported,
                },
                ReportedOutcome {
                    set: "go".to_owned(),
                    status: ReportedStatus::Pinned,
                },
                ReportedOutcome {
                    set: "uv".to_owned(),
                    status: ReportedStatus::Current,
                },
            ],
            overall_failure: true,
        };
        let plan = plan(
            &report,
            RetryMode::Apply,
            &builtin_locks(),
            &BTreeMap::new(),
        )
        .expect("unsupported plans recovery");
        assert_eq!(plan.retry_sets, vec!["cargo".to_owned()]);
        assert_eq!(plan.retry_command, "dx update --apply cargo");
        assert_eq!(plan.restore_paths, Vec::<String>::new());
        assert!(plan.restore_command.is_none());
        assert!(plan.message.contains("; nothing to roll back"));
        assert!(plan.message.contains("2 succeeded, 1 failed"));
    }

    #[test]
    fn restore_paths_come_from_the_given_locks() {
        let report = UpdateReport {
            outcomes: vec![
                ReportedOutcome {
                    set: "uv".to_owned(),
                    status: ReportedStatus::Updated,
                },
                ReportedOutcome {
                    set: "cargo".to_owned(),
                    status: ReportedStatus::Failed,
                },
            ],
            overall_failure: true,
        };
        let uv_lock = format!("apps/frontend/{}", lock_of("uv").expect("hub"));
        let locks = BTreeMap::from([("uv".to_owned(), vec![uv_lock.clone()])]);
        let plan = plan(&report, RetryMode::Apply, &locks, &BTreeMap::new()).expect("recovery");
        assert_eq!(
            plan.restore_command,
            Some(format!("git checkout -- {uv_lock}"))
        );
        assert!(!plan.message.contains("python/tests/fixtures"));
    }

    #[test]
    fn updated_set_without_locks_restores_nothing() {
        let locks = BTreeMap::new();
        let plan = plan(&report(), RetryMode::Apply, &locks, &BTreeMap::new()).expect("recovery");
        assert_eq!(plan.restore_paths, Vec::<String>::new());
        assert!(plan.restore_command.is_none());
        assert!(plan.message.contains("nothing to roll back"));
    }

    #[test]
    fn package_selections_retry_their_packages_unless_the_set_is_unsupported() {
        let packages = BTreeMap::from([(
            "cargo".to_owned(),
            vec!["serde".to_owned(), "tokio".to_owned()],
        )]);
        let rows = [
            (
                ReportedStatus::Failed,
                "dx update --apply cargo:serde cargo:tokio maven",
            ),
            (
                ReportedStatus::Blocked,
                "dx update --apply cargo:serde cargo:tokio maven",
            ),
            (ReportedStatus::Unsupported, "dx update --apply cargo maven"),
        ];
        let commands = rows.map(|(status, _)| {
            let report = UpdateReport {
                outcomes: vec![
                    ReportedOutcome {
                        set: "cargo".to_owned(),
                        status,
                    },
                    ReportedOutcome {
                        set: "maven".to_owned(),
                        status: ReportedStatus::Failed,
                    },
                ],
                overall_failure: true,
            };
            plan(&report, RetryMode::Apply, &BTreeMap::new(), &packages)
                .expect("recovery")
                .retry_command
        });
        assert_eq!(commands, rows.map(|(_, command)| command.to_owned()));
    }

    #[test]
    fn commands_quote_words_the_shell_would_split() {
        assert_eq!(
            restore_command(&["my dir/app.lock".to_owned(), "a;b/it's.lock".to_owned()]),
            Some("git checkout -- 'my dir/app.lock' 'a;b/it'\\''s.lock'".to_owned())
        );
        assert_eq!(
            retry_command(
                &["npm root".to_owned(), "cargo".to_owned()],
                RetryMode::Apply
            ),
            "dx update --apply 'npm root' cargo"
        );
    }
}
