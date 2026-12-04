use std::fs;
use std::io;
use std::path::Path;
use core::time::Duration;

use crate::{GenerationId, SETUPS_DIR_NAME, read_current_pair};
use dx_atomic_fs::commit::{LockError, ManagedRoot, acquire_commit_lock};
use dx_atomic_fs::lease::{self, GenerationUse};

use crate::prune::PruneError;
use crate::prune::inventory::collect_inventory;
use crate::prune::planning::{GenerationView, PrunePlan};
use dx_path::state;

pub(in crate) fn map_lock_error(error: LockError) -> PruneError {
    match error {
        LockError::Busy { path, holder } => PruneError::Busy { path, holder },
        LockError::LockFailed { path, reason } => PruneError::LockFailed { path, reason },
    }
}

/// PruneOutcome.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PruneOutcome {
    /// Removed setup records.
    pub removed_setup_records: Vec<String>,
    /// Removed generations.
    pub removed_generations: Vec<GenerationView>,
    /// Skipped leased generations.
    pub skipped_leased_generations: Vec<GenerationView>,
}

/// Apply plan.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn apply_plan(workspace_root: &Path, plan: &PrunePlan) -> Result<PruneOutcome, PruneError> {
    apply_plan_with_timeout(workspace_root, plan, crate::COMMIT_LOCK_TIMEOUT)
}

/// Apply plan with timeout.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn apply_plan_with_timeout(
    workspace_root: &Path,
    plan: &PrunePlan,
    timeout: Duration,
) -> Result<PruneOutcome, PruneError> {
    if !workspace_root.is_dir() {
        return Err(PruneError::WorkspaceRoot {
            path: workspace_root.to_path_buf(),
        });
    }
    let dx_dir = state::local_dir(workspace_root);
    fs::create_dir_all(&dx_dir).map_err(|e| PruneError::Install {
        reason: format!("cannot create {}: {e}", dx_dir.display()),
    })?;
    let _lock =
        acquire_commit_lock(&ManagedRoot::new(dx_dir.clone()), timeout).map_err(map_lock_error)?;
    let live = collect_inventory(workspace_root, &[], &[])?;
    let live_current = live.current_hex;
    let live_pair = match read_current_pair(workspace_root) {
        Ok(pair) => pair,
        Err(e) => {
            return Err(PruneError::CurrentInvalid {
                reason: e.to_string(),
            });
        }
    };
    let mut outcome = PruneOutcome::default();
    let setups_dir = dx_dir.join(SETUPS_DIR_NAME);
    for hex in &plan.prune_setup_records {
        if GenerationId::new(hex).is_err() {
            continue;
        }
        if live_current.as_deref() == Some(hex.as_str()) {
            continue;
        }
        let record = setups_dir.join(hex);
        match fs::symlink_metadata(&record) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
            Err(e) => {
                return Err(PruneError::Install {
                    reason: format!("cannot inspect {}: {e}", record.display()),
                });
            }
            Ok(_) => {}
        }
        fs::remove_dir_all(&record).map_err(|e| PruneError::Install {
            reason: format!("cannot prune {}: {e}", record.display()),
        })?;
        outcome.removed_setup_records.push(hex.clone());
    }
    let mut live_referenced: Vec<(GenerationUse, String)> = Vec::new();
    if let Some(pair) = live_pair {
        live_referenced.push((
            GenerationUse::Environment,
            pair.environment.as_str().to_owned(),
        ));
        live_referenced.push((GenerationUse::Generated, pair.generated.as_str().to_owned()));
    }
    for generation in &plan.prune_generations {
        if GenerationId::new(&generation.hex).is_err() {
            continue;
        }
        if live_referenced
            .iter()
            .any(|(kind, hex)| *kind == generation.kind && *hex == generation.hex)
        {
            continue;
        }
        let lease = match lease::try_acquire_exclusive(&dx_dir, generation.kind, &generation.hex) {
            Ok(Some(lease)) => lease,
            Ok(None) => {
                outcome.skipped_leased_generations.push(generation.clone());
                continue;
            }
            Err(error) => {
                return Err(PruneError::Install {
                    reason: format!(
                        "cannot probe the lease for .dx/local/{}/{}: {error}",
                        generation.kind.dir_name(),
                        generation.hex
                    ),
                });
            }
        };
        let dir = dx_dir
            .join(generation.kind.dir_name())
            .join(&generation.hex);
        match fs::symlink_metadata(&dir) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
            Err(e) => {
                return Err(PruneError::Install {
                    reason: format!("cannot inspect {}: {e}", dir.display()),
                });
            }
            Ok(_) => {}
        }
        fs::remove_dir_all(&dir).map_err(|e| PruneError::Install {
            reason: format!("cannot prune {}: {e}", dir.display()),
        })?;
        drop(lease);
        outcome.removed_generations.push(generation.clone());
    }
    outcome.removed_setup_records.sort();
    outcome.removed_generations.sort_by(|left, right| {
        left.kind
            .dir_name()
            .cmp(right.kind.dir_name())
            .then_with(|| left.hex.cmp(&right.hex))
    });
    outcome.skipped_leased_generations.sort_by(|left, right| {
        left.kind
            .dir_name()
            .cmp(right.kind.dir_name())
            .then_with(|| left.hex.cmp(&right.hex))
    });
    Ok(outcome)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::prune::fixtures::*;
    use crate::prune::inventory::collect_inventory;
    use crate::prune::planning::{PruneInputs, plan_prune};
    use std::path::PathBuf;
    use dx_path::state;
    use std::env;
    use std::fs;
    use std::process;
    use std::process::Command;

    #[test]
    fn empty_workspace_collects_nothing() {
        let scratch = {
            let __scratch = dx_test_scratch::scratch("dx-prune-test-empty-").unwrap();
            fs::create_dir_all(__scratch.path().join("ws")).expect("create workspace");
            __scratch
        };
        let root = scratch.path().to_path_buf();
        let workspace = workspace_of(&root);
        let inventory = collect_inventory(&workspace, &[], &[]).expect("collect");
        assert_eq!(
            inventory.records,
            [] as [crate::prune::records::SetupRecordView; 0]
        );
        assert_eq!(
            inventory.generations,
            [] as [crate::prune::planning::GenerationView; 0]
        );
        assert_eq!(inventory.current_hex, None);
        assert_eq!(inventory.unmanaged_names, [] as [String; 0]);
        let plan = inventory.plan();
        assert_eq!(plan.prune_setup_records, [] as [String; 0]);
        assert_eq!(
            plan.prune_generations,
            [] as [crate::prune::planning::GenerationView; 0]
        );
        let outcome = apply_plan(&workspace, &plan).expect("apply empty");
        assert_eq!(outcome, PruneOutcome::default());
        dx_atomic_fs::discard_dir(&root);
    }

    #[test]
    fn malformed_current_fails_closed() {
        let scratch = {
            let __scratch = dx_test_scratch::scratch("dx-prune-test-bad-current-").unwrap();
            fs::create_dir_all(__scratch.path().join("ws")).expect("create workspace");
            __scratch
        };
        let root = scratch.path().to_path_buf();
        let workspace = workspace_of(&root);
        crate::commit_pair(&workspace, &setup_pair('1', '2')).expect("commit");
        let current = state::local_dir(&workspace)
            .join("setups")
            .join("current");
        dx_test_scratch::remove_directory_link(&current).expect("remove pointer");
        fs::write(&current, "not a symlink").expect("file pointer");
        assert!(matches!(
            collect_inventory(&workspace, &[], &[]),
            Err(PruneError::CurrentInvalid { .. })
        ));
        let plan = PrunePlan {
            prune_setup_records: Vec::new(),
            prune_generations: Vec::new(),
            refused_unmanaged: Vec::new(),
            preserved_current: None,
            observation_unknown: false,
            preserved_unobserved_setup_records: Vec::new(),
            preserved_unobserved_generations: Vec::new(),
        };
        assert!(matches!(
            apply_plan(&workspace, &plan),
            Err(PruneError::CurrentInvalid { .. })
        ));
        dx_atomic_fs::discard_dir(&root);
    }

    #[test]
    fn apply_removes_prune_set_and_preserves_current() {
        let scratch = {
            let __scratch = dx_test_scratch::scratch("dx-prune-test-apply-").unwrap();
            fs::create_dir_all(__scratch.path().join("ws")).expect("create workspace");
            __scratch
        };
        let root = scratch.path().to_path_buf();
        let (workspace, stale_hex, current_hex) = two_record_workspace(&root);
        let inventory = collect_inventory(&workspace, &[], &[]).expect("collect");
        let plan = inventory.plan();
        assert_eq!(plan.prune_setup_records, vec![stale_hex.clone()]);
        let mut pruned_hexes: Vec<String> = plan
            .prune_generations
            .iter()
            .map(|generation| generation.hex.clone())
            .collect();
        pruned_hexes.sort();
        assert_eq!(pruned_hexes, vec![digest('3'), digest('4')]);
        let outcome = apply_plan(&workspace, &plan).expect("apply");
        assert_eq!(outcome.removed_setup_records, vec![stale_hex.clone()]);
        assert_eq!(outcome.removed_generations.len(), 2);
        let setups = state::local_dir(&workspace).join("setups");
        assert!(setups.join(&current_hex).join("environment").is_symlink());
        assert!(
            state::local_dir(&workspace)
                .join("environments")
                .join(digest('1'))
                .is_dir()
        );
        assert!(
            state::local_dir(&workspace)
                .join("generated")
                .join(digest('2'))
                .is_dir()
        );
        assert!(!setups.join(&stale_hex).exists());
        assert_eq!(
            crate::read_current_pair(&workspace)
                .expect("read")
                .map(|pair| crate::setup_hex(&pair)),
            Some(current_hex)
        );
        let again = apply_plan(&workspace, &plan).expect("re-apply");
        assert_eq!(again, PruneOutcome::default());
        dx_atomic_fs::discard_dir(&root);
    }

    #[test]
    fn apply_skips_entries_that_became_current() {
        let scratch = {
            let __scratch = dx_test_scratch::scratch("dx-prune-test-race-").unwrap();
            fs::create_dir_all(__scratch.path().join("ws")).expect("create workspace");
            __scratch
        };
        let root = scratch.path().to_path_buf();
        let workspace = workspace_of(&root);
        let first = setup_pair('1', '2');
        let second = setup_pair('3', '4');
        crate::commit_pair(&workspace, &first).expect("commit first");
        crate::commit_pair(&workspace, &second).expect("commit second");
        let plan = collect_inventory(&workspace, &[], &[])
            .expect("collect")
            .plan();
        assert_eq!(plan.prune_setup_records, vec![crate::setup_hex(&first)]);
        crate::commit_pair(&workspace, &first).expect("reselect first");
        let outcome = apply_plan(&workspace, &plan).expect("apply");
        assert_eq!(outcome.removed_setup_records, [] as [String; 0]);
        assert_eq!(
            crate::read_current_pair(&workspace).expect("read"),
            Some(first)
        );
        dx_atomic_fs::discard_dir(&root);
    }

    #[test]
    fn apply_skips_generations_referenced_by_live_current() {
        let scratch = {
            let __scratch = dx_test_scratch::scratch("dx-prune-test-race-gen-").unwrap();
            fs::create_dir_all(__scratch.path().join("ws")).expect("create workspace");
            __scratch
        };
        let root = scratch.path().to_path_buf();
        let (workspace, stale_hex, _) = two_record_workspace(&root);
        let stale_record = record('3', '4');
        let plan = plan_prune(PruneInputs {
            records: &[stale_record],
            generations: &[
                generation(GenerationUse::Environment, '1'),
                generation(GenerationUse::Generated, '2'),
            ],
            current_hex: None,
            active_setup_hexes: &[],
            active_generation_hexes: &[],
            unmanaged_names: &[],
            observation_unknown: false,
            previous_hex: None,
        });
        assert_eq!(plan.prune_setup_records, vec![stale_hex.clone()]);
        assert_eq!(plan.prune_generations.len(), 2);
        let outcome = apply_plan(&workspace, &plan).expect("apply");
        assert_eq!(outcome.removed_setup_records, vec![stale_hex]);
        assert_eq!(
            outcome.removed_generations,
            [] as [crate::prune::planning::GenerationView; 0]
        );
        assert!(
            state::local_dir(&workspace)
                .join("environments")
                .join(digest('1'))
                .is_dir()
        );
        dx_atomic_fs::discard_dir(&root);
    }

    fn wait_for(path: &Path, what: &str) {
        dx_test_wait::path_appears(path, Duration::from_secs(30))
            .unwrap_or_else(|error| panic!("{what}: {error}"));
    }

    #[test]
    fn prune_cannot_remove_a_generation_leased_by_another_process() {
        if env::var_os("DX_PRUNE_LEASE_CHILD").is_some() {
            let workspace = env::var_os("DX_PRUNE_LEASE_ROOT")
                .map(PathBuf::from)
                .expect("child workspace");
            let hex = env::var_os("DX_PRUNE_LEASE_HEX")
                .map(|hex| hex.into_string().expect("child hex"))
                .expect("child hex");
            let dx_dir = state::local_dir(&workspace);
            let _lease = dx_atomic_fs::lease::acquire_shared(
                &dx_dir,
                dx_atomic_fs::lease::GenerationUse::Generated,
                &hex,
                Duration::from_secs(30),
            )
            .expect("child leases its generation");
            fs::write(workspace.join("child-ready"), b"ready").expect("signal ready");
            wait_for(&workspace.join("child-release"), "release");
            return;
        }
        let _fork = dx_testing::spawning();
        let scratch = {
            let __scratch = dx_test_scratch::scratch("dx-prune-test-lease-race-").unwrap();
            fs::create_dir_all(__scratch.path().join("ws")).expect("create workspace");
            __scratch
        };
        let root = scratch.path().to_path_buf();
        let (workspace, stale_hex, _) = two_record_workspace(&root);
        let stale_gen = digest('4');
        let stale_dir = state::local_dir(&workspace)
            .join("generated")
            .join(&stale_gen);
        assert!(
            stale_dir.is_dir(),
            "the stale generation exists before pruning"
        );
        let mut child = Command::new(env::current_exe().expect("test binary"))
            .arg("prune::apply::tests::prune_cannot_remove_a_generation_leased_by_another_process")
            .arg("--exact")
            .env("DX_PRUNE_LEASE_CHILD", "1")
            .env("DX_PRUNE_LEASE_ROOT", &workspace)
            .env("DX_PRUNE_LEASE_HEX", &stale_gen)
            .spawn()
            .expect("spawn the leasing reader");
        wait_for(&workspace.join("child-ready"), "child ready");
        let plan = collect_inventory(&workspace, &[], &[]).expect("collect");
        let plan = plan.plan();
        assert!(
            plan.prune_generations
                .iter()
                .any(|generation| generation.hex == stale_gen),
            "the plan names the stale generation before the lease is consulted"
        );
        let outcome = apply_plan(&workspace, &plan).expect("apply");
        assert_eq!(outcome.removed_setup_records, vec![stale_hex]);
        assert_eq!(outcome.removed_generations.len(), 1);
        assert_eq!(outcome.removed_generations[0].hex, digest('3'));
        assert_eq!(outcome.skipped_leased_generations.len(), 1);
        assert_eq!(outcome.skipped_leased_generations[0].hex, stale_gen);
        assert!(stale_dir.is_dir(), "the leased generation survives pruning");
        fs::write(workspace.join("child-release"), b"go").expect("release the reader");
        let status = child.wait().expect("reap the reader");
        assert!(status.success(), "the reader exits cleanly");
        let lease = dx_atomic_fs::lease::lease_path(
            &state::local_dir(&workspace),
            dx_atomic_fs::lease::GenerationUse::Generated,
            &stale_gen,
        )
        .expect("lease path");
        dx_test_wait::lock_free(&lease, Duration::from_secs(30))
            .expect("the reader's lease comes free");
        let outcome = apply_plan(&workspace, &plan).expect("re-apply");
        assert_eq!(
            outcome.skipped_leased_generations,
            [] as [crate::prune::planning::GenerationView; 0]
        );
        assert_eq!(outcome.removed_generations.len(), 1);
        assert_eq!(outcome.removed_generations[0].hex, stale_gen);
        assert!(!stale_dir.exists(), "the released generation prunes");
        dx_atomic_fs::discard_dir(&root);
    }

    #[test]
    fn busy_lock_fails_after_deadline() {
        let scratch = {
            let __scratch = dx_test_scratch::scratch("dx-prune-test-busy-").unwrap();
            fs::create_dir_all(__scratch.path().join("ws")).expect("create workspace");
            __scratch
        };
        let root = scratch.path().to_path_buf();
        let workspace = workspace_of(&root);
        let dx_dir = state::local_dir(&workspace);
        fs::create_dir_all(&dx_dir).expect("dx dir");
        let _held = acquire_commit_lock(&ManagedRoot::new(dx_dir.clone()), Duration::from_secs(10))
            .expect("hold commit lock");
        let plan = PrunePlan {
            prune_setup_records: Vec::new(),
            prune_generations: Vec::new(),
            refused_unmanaged: Vec::new(),
            preserved_current: None,
            observation_unknown: false,
            preserved_unobserved_setup_records: Vec::new(),
            preserved_unobserved_generations: Vec::new(),
        };
        let error =
            apply_plan_with_timeout(&workspace, &plan, Duration::from_millis(1)).unwrap_err();
        assert!(matches!(error, PruneError::Busy { .. }));
        let pid = format!("pid {}", process::id());
        let text = error.to_string();
        assert!(text.contains(&pid), "{text}");
        assert!(
            text.ends_with("wait for it to finish, then retry"),
            "{text}"
        );
        drop(_held);
        dx_atomic_fs::discard_dir(&root);
    }

    #[test]
    fn workspace_missing_fails() {
        let scratch = {
            let __scratch = dx_test_scratch::scratch("dx-prune-test-ws-missing-").unwrap();
            fs::create_dir_all(__scratch.path().join("ws")).expect("create workspace");
            __scratch
        };
        let root = scratch.path().to_path_buf();
        let missing = root.join("no-such-dir");
        assert!(matches!(
            collect_inventory(&missing, &[], &[]),
            Err(PruneError::WorkspaceRoot { .. })
        ));
        let plan = PrunePlan {
            prune_setup_records: Vec::new(),
            prune_generations: Vec::new(),
            refused_unmanaged: Vec::new(),
            preserved_current: None,
            observation_unknown: false,
            preserved_unobserved_setup_records: Vec::new(),
            preserved_unobserved_generations: Vec::new(),
        };
        assert!(matches!(
            apply_plan(&missing, &plan),
            Err(PruneError::WorkspaceRoot { .. })
        ));
        dx_atomic_fs::discard_dir(&root);
    }

    #[test]
    fn clean_errors_display() {
        let errors = [
            PruneError::WorkspaceRoot {
                path: PathBuf::from("/ws"),
            },
            PruneError::Busy {
                path: PathBuf::from("/ws/.dx/local/.commit.lock"),
                holder: None,
            },
            PruneError::LockFailed {
                path: PathBuf::from("/ws/.dx/local/.commit.lock"),
                reason: "r".to_owned(),
            },
            PruneError::CurrentInvalid {
                reason: "r".to_owned(),
            },
            PruneError::Install {
                reason: "r".to_owned(),
            },
        ];
        for error in &errors {
            assert_ne!(format!("{error}"), "");
        }
    }
}
