use core::time::Duration;
use std::fs;
use std::io;
use std::path::Path;

use crate::{GenerationId, SETUPS_DIR_NAME, SetupPair, read_current_pair};
use dx_atomic_fs::commit::{LockError, ManagedRoot, acquire_commit_lock};
use dx_atomic_fs::lease::{self, ExclusiveLease, GenerationUse};

use crate::prune::Failure;
use crate::prune::inventory::collect_inventory;
use crate::prune::planning::{GenerationView, PrunePlan};
use dx_path::state;

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PruneOutcome {
    pub removed_generations: Vec<GenerationView>,
    pub removed_setup_records: Vec<String>,
    pub skipped_leased_generations: Vec<GenerationView>,
}

#[derive(Debug, Default)]
pub struct Claims {
    held: Vec<(GenerationView, ExclusiveLease)>,
}

impl Claims {
    pub(crate) fn push(&mut self, generation: GenerationView, lease: ExclusiveLease) {
        self.held.push((generation, lease));
    }

    fn take(&mut self, generation: &GenerationView) -> Option<ExclusiveLease> {
        let index = self.held.iter().position(|(held, _)| held == generation)?;
        Some(self.held.swap_remove(index).1)
    }
}

pub(crate) fn claim(
    dx_dir: &Path,
    generation: &GenerationView,
) -> Result<Option<ExclusiveLease>, Failure> {
    lease::try_acquire_exclusive(dx_dir, generation.kind, &generation.hex).map_err(|error| {
        Failure::Install {
            reason: format!(
                "cannot probe the lease for .cache/dx/{}/{}: {error}",
                generation.kind.dir_name(),
                generation.hex
            ),
        }
    })
}

fn map_lock_error(error: LockError) -> Failure {
    match error {
        LockError::Busy { path, holder } => Failure::Busy { path, holder },
        LockError::LockFailed { path, reason } => Failure::LockFailed { path, reason },
    }
}

#[inline]
pub fn apply_plan(
    workspace_root: &Path,
    plan: &PrunePlan,
    claims: Claims,
) -> Result<PruneOutcome, Failure> {
    apply_plan_with_timeout(workspace_root, plan, claims, crate::COMMIT_LOCK_TIMEOUT)
}

#[inline]
pub fn apply_plan_with_timeout(
    workspace_root: &Path,
    plan: &PrunePlan,
    claims: Claims,
    timeout: Duration,
) -> Result<PruneOutcome, Failure> {
    if !workspace_root.is_dir() {
        return Err(Failure::WorkspaceRoot {
            path: workspace_root.to_path_buf(),
        });
    }
    let dx_dir = state::local_dir(workspace_root);
    fs::create_dir_all(&dx_dir).map_err(|error| Failure::Install {
        reason: format!("cannot create {}: {error}", dx_dir.display()),
    })?;
    let _lock =
        acquire_commit_lock(&ManagedRoot::new(dx_dir.clone()), timeout).map_err(map_lock_error)?;
    let live = collect_inventory(workspace_root, &[], &[])?;
    let live_current = live.current_hex;
    let live_pair = read_current_pair(workspace_root).map_err(|error| Failure::CurrentInvalid {
        reason: error.to_string(),
    })?;
    let mut outcome = PruneOutcome::default();
    prune_setup_records(&dx_dir, plan, live_current.as_deref(), &mut outcome)?;
    prune_generations(&dx_dir, plan, claims, live_pair.as_ref(), &mut outcome)?;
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

fn prune_setup_records(
    dx_dir: &Path,
    plan: &PrunePlan,
    live_current: Option<&str>,
    outcome: &mut PruneOutcome,
) -> Result<(), Failure> {
    let setups_dir = dx_dir.join(SETUPS_DIR_NAME);
    for hex in &plan.prune_setup_records {
        if GenerationId::new(hex).is_err() {
            continue;
        }
        if live_current == Some(hex.as_str()) {
            continue;
        }
        let record = setups_dir.join(hex);
        match fs::symlink_metadata(&record) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
            Err(error) => {
                return Err(Failure::Install {
                    reason: format!("cannot inspect {}: {error}", record.display()),
                });
            }
            Ok(_) => {}
        }
        fs::remove_dir_all(&record).map_err(|error| Failure::Install {
            reason: format!("cannot prune {}: {error}", record.display()),
        })?;
        outcome.removed_setup_records.push(hex.clone());
    }
    Ok(())
}

fn prune_generations(
    dx_dir: &Path,
    plan: &PrunePlan,
    mut claims: Claims,
    live_pair: Option<&SetupPair>,
    outcome: &mut PruneOutcome,
) -> Result<(), Failure> {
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
            .any(|entry| entry.0 == generation.kind && entry.1 == generation.hex)
        {
            continue;
        }
        let claimed = match claims.take(generation) {
            Some(lease) => Some(lease),
            None => claim(dx_dir, generation)?,
        };
        let Some(lease) = claimed else {
            outcome.skipped_leased_generations.push(generation.clone());
            continue;
        };
        let dir = dx_dir
            .join(generation.kind.dir_name())
            .join(&generation.hex);
        match fs::symlink_metadata(&dir) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
            Err(error) => {
                return Err(Failure::Install {
                    reason: format!("cannot inspect {}: {error}", dir.display()),
                });
            }
            Ok(_) => {}
        }
        fs::remove_dir_all(&dir).map_err(|error| Failure::Install {
            reason: format!("cannot prune {}: {error}", dir.display()),
        })?;
        drop(lease);
        outcome.removed_generations.push(generation.clone());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::prune::fixtures::{
        digest, generation, record, setup_pair, two_record_workspace, workspace_of,
    };
    use crate::prune::planning::{PruneInputs, plan_prune};
    use crate::prune::records::SetupRecordView;
    use std::env;
    use std::path::PathBuf;
    use std::process;
    use std::process::Command;
    use std::thread;

    #[test]
    fn empty_workspace_collects_nothing() {
        let scratch = {
            let __scratch = dx_test_scratch::tempdir("dx-prune-test-empty-");
            fs::create_dir_all(__scratch.path().join("ws")).expect("create workspace");
            __scratch
        };
        let root = scratch.path().to_path_buf();
        let workspace = workspace_of(&root);
        let inventory = collect_inventory(&workspace, &[], &[]).expect("collect");
        assert_eq!(inventory.records, Vec::<SetupRecordView>::new());
        assert_eq!(inventory.generations, Vec::<GenerationView>::new());
        assert_eq!(inventory.current_hex, None);
        assert_eq!(inventory.unmanaged_names, Vec::<String>::new());
        let plan = inventory.plan();
        assert_eq!(plan.prune_setup_records, Vec::<String>::new());
        assert_eq!(plan.prune_generations, Vec::<GenerationView>::new());
        let outcome = apply_plan(&workspace, &plan, Claims::default()).expect("apply empty");
        assert_eq!(outcome, PruneOutcome::default());
        dx_atomic_fs::discard_dir(&root);
    }

    #[test]
    fn malformed_current_fails_closed() {
        let scratch = {
            let __scratch = dx_test_scratch::tempdir("dx-prune-test-bad-current-");
            fs::create_dir_all(__scratch.path().join("ws")).expect("create workspace");
            __scratch
        };
        let root = scratch.path().to_path_buf();
        let workspace = workspace_of(&root);
        crate::prune::fixtures::commit(&workspace, &setup_pair('1', '2'), "commit");
        let current = state::local_dir(&workspace).join("setups").join("current");
        dx_test_scratch::remove_directory_link(&current).expect("remove pointer");
        fs::write(&current, "not a symlink").expect("file pointer");
        assert!(matches!(
            collect_inventory(&workspace, &[], &[]),
            Err(Failure::CurrentInvalid { reason: _reason })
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
            apply_plan(&workspace, &plan, Claims::default()),
            Err(Failure::CurrentInvalid { reason: _reason })
        ));
        dx_atomic_fs::discard_dir(&root);
    }

    #[test]
    fn apply_removes_prune_set_and_preserves_current() {
        let scratch = {
            let __scratch = dx_test_scratch::tempdir("dx-prune-test-apply-");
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
        let outcome = apply_plan(&workspace, &plan, Claims::default()).expect("apply");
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
            read_current_pair(&workspace)
                .expect("read")
                .map(|pair| crate::setup_hex(&pair)),
            Some(current_hex)
        );
        let again = apply_plan(&workspace, &plan, Claims::default()).expect("re-apply");
        assert_eq!(again, PruneOutcome::default());
        dx_atomic_fs::discard_dir(&root);
    }

    #[test]
    fn apply_skips_entries_that_became_current() {
        let scratch = {
            let __scratch = dx_test_scratch::tempdir("dx-prune-test-race-");
            fs::create_dir_all(__scratch.path().join("ws")).expect("create workspace");
            __scratch
        };
        let root = scratch.path().to_path_buf();
        let workspace = workspace_of(&root);
        let first = setup_pair('1', '2');
        let second = setup_pair('3', '4');
        crate::prune::fixtures::commit(&workspace, &first, "commit first");
        crate::prune::fixtures::commit(&workspace, &second, "commit second");
        let plan = collect_inventory(&workspace, &[], &[])
            .expect("collect")
            .plan();
        assert_eq!(plan.prune_setup_records, vec![crate::setup_hex(&first)]);
        crate::prune::fixtures::commit(&workspace, &first, "reselect first");
        let outcome = apply_plan(&workspace, &plan, Claims::default()).expect("apply");
        assert_eq!(outcome.removed_setup_records, Vec::<String>::new());
        assert_eq!(read_current_pair(&workspace).expect("read"), Some(first));
        dx_atomic_fs::discard_dir(&root);
    }

    #[test]
    fn apply_skips_generations_referenced_by_live_current() {
        let scratch = {
            let __scratch = dx_test_scratch::tempdir("dx-prune-test-race-gen-");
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
        let outcome = apply_plan(&workspace, &plan, Claims::default()).expect("apply");
        assert_eq!(outcome.removed_setup_records, vec![stale_hex]);
        assert_eq!(outcome.removed_generations, Vec::<GenerationView>::new());
        assert!(
            state::local_dir(&workspace)
                .join("environments")
                .join(digest('1'))
                .is_dir()
        );
        dx_atomic_fs::discard_dir(&root);
    }

    fn wait_for(path: &Path, what: &str) {
        dx_test_wait::path_appears(path, dx_test_wait::time_left())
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
            let _lease = lease::acquire_shared(
                &dx_dir,
                GenerationUse::Generated,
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
            let __scratch = dx_test_scratch::tempdir("dx-prune-test-lease-race-");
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
        let mut child = dx_test_scratch::KillOnDrop::new(
            Command::new(env::current_exe().expect("test binary"))
                .arg("prune::apply::tests::prune_cannot_remove_a_generation_leased_by_another_process")
                .arg("--exact")
                .env("DX_PRUNE_LEASE_CHILD", "1")
                .env("DX_PRUNE_LEASE_ROOT", &workspace)
                .env("DX_PRUNE_LEASE_HEX", &stale_gen)
                .spawn()
                .expect("spawn the leasing reader"),
        );
        wait_for(&workspace.join("child-ready"), "child ready");
        let inventory = collect_inventory(&workspace, &[], &[]).expect("collect");
        let plan = inventory.plan();
        assert!(
            plan.prune_generations
                .iter()
                .any(|generation| generation.hex == stale_gen),
            "the plan names the stale generation before the lease is consulted"
        );
        let outcome = apply_plan(&workspace, &plan, Claims::default()).expect("apply");
        assert_eq!(outcome.removed_setup_records, vec![stale_hex]);
        assert_eq!(outcome.removed_generations.len(), 1);
        assert_eq!(outcome.removed_generations[0].hex, digest('3'));
        assert_eq!(outcome.skipped_leased_generations.len(), 1);
        assert_eq!(outcome.skipped_leased_generations[0].hex, stale_gen);
        assert!(stale_dir.is_dir(), "the leased generation survives pruning");
        fs::write(workspace.join("child-release"), b"go").expect("release the reader");
        let status = child.wait().expect("reap the reader");
        assert!(status.success(), "the reader exits cleanly");
        let lease = lease::lease_path(
            &state::local_dir(&workspace),
            GenerationUse::Generated,
            &stale_gen,
        )
        .expect("lease path");
        assert!(
            lease::try_lock_file(&lease, false)
                .expect("probe")
                .is_some(),
            "the reaped reader's lease is free"
        );
        let reapplied = apply_plan(&workspace, &plan, Claims::default()).expect("re-apply");
        assert_eq!(
            reapplied.skipped_leased_generations,
            Vec::<GenerationView>::new()
        );
        assert_eq!(reapplied.removed_generations.len(), 1);
        assert_eq!(reapplied.removed_generations[0].hex, stale_gen);
        assert!(!stale_dir.exists(), "the released generation prunes");
        dx_atomic_fs::discard_dir(&root);
    }

    #[test]
    fn apply_preserves_both_leased_sides_after_a_selection_change() {
        let _fork = dx_testing::holding();
        let scratch = dx_test_scratch::tempdir("dx-prune-test-leased-pair-");
        fs::create_dir_all(workspace_of(scratch.path())).expect("create workspace");
        let (workspace, _, _) = two_record_workspace(scratch.path());
        let dx_dir = state::local_dir(&workspace);
        let stale = [
            generation(GenerationUse::Environment, '3'),
            generation(GenerationUse::Generated, '4'),
        ];
        let leases = stale.clone().map(|side| {
            lease::acquire_shared(&dx_dir, side.kind, &side.hex, Duration::ZERO).expect("lease")
        });
        let plan = collect_inventory(&workspace, &[], &[])
            .expect("collect")
            .plan();
        let outcome = apply_plan(&workspace, &plan, Claims::default()).expect("apply");
        assert_eq!(outcome.skipped_leased_generations, stale);
        assert_eq!(outcome.removed_generations, Vec::<GenerationView>::new());
        for side in &stale {
            assert!(dx_dir.join(side.kind.dir_name()).join(&side.hex).is_dir());
        }
        drop(leases);
        let released = apply_plan(&workspace, &plan, Claims::default()).expect("re-apply");
        assert_eq!(released.removed_generations, stale);
        for side in &stale {
            assert!(!dx_dir.join(side.kind.dir_name()).join(&side.hex).exists());
        }
    }

    #[test]
    fn a_claim_on_one_generation_never_removes_another_that_is_leased() {
        let _fork = dx_testing::holding();
        let scratch = dx_test_scratch::tempdir("dx-prune-test-foreign-claim-");
        fs::create_dir_all(workspace_of(scratch.path())).expect("create workspace");
        let (workspace, _, _) = two_record_workspace(scratch.path());
        let dx_dir = state::local_dir(&workspace);
        let claimed = generation(GenerationUse::Generated, '4');
        let leased = generation(GenerationUse::Environment, '3');
        let plan = collect_inventory(&workspace, &[], &[])
            .expect("collect")
            .plan();
        let mut claims = Claims::default();
        claims.push(
            claimed.clone(),
            claim(&dx_dir, &claimed).expect("claim").expect("free"),
        );
        let reader = lease::acquire_shared(&dx_dir, leased.kind, &leased.hex, Duration::ZERO)
            .expect("lease");
        let outcome = apply_plan(&workspace, &plan, claims).expect("apply");
        drop(reader);
        assert_eq!(outcome.removed_generations, vec![claimed]);
        assert_eq!(outcome.skipped_leased_generations, vec![leased.clone()]);
        assert!(
            dx_dir
                .join(leased.kind.dir_name())
                .join(&leased.hex)
                .is_dir(),
            "the leased generation survives"
        );
    }

    #[test]
    fn names_that_are_no_digest_never_delete_anything() {
        let scratch = dx_test_scratch::tempdir("dx-prune-test-foreign-names-");
        fs::create_dir_all(workspace_of(scratch.path())).expect("create workspace");
        let (workspace, _, _) = two_record_workspace(scratch.path());
        let dx_dir = state::local_dir(&workspace);
        let source = workspace.join("src");
        let latest = dx_dir.join("environments").join("latest");
        for kept in [&source, &latest] {
            fs::create_dir_all(kept).expect("create kept dir");
            fs::write(kept.join("file"), "mine").expect("write kept file");
        }
        let names = ["../../../src", "latest", "", "."];
        let mut plan = collect_inventory(&workspace, &[], &[])
            .expect("collect")
            .plan();
        plan.prune_setup_records = names.map(str::to_owned).to_vec();
        plan.prune_generations = names
            .map(|name| GenerationView {
                hex: name.to_owned(),
                kind: GenerationUse::Environment,
            })
            .to_vec();
        let outcome = apply_plan(&workspace, &plan, Claims::default()).expect("apply");
        assert_eq!(outcome, PruneOutcome::default());
        for kept in [&source, &latest] {
            assert_eq!(
                fs::read_to_string(kept.join("file")).expect("kept file"),
                "mine"
            );
        }
        assert!(
            read_current_pair(&workspace)
                .expect("read current")
                .is_some()
        );
    }

    #[test]
    fn a_streamed_child_keeps_its_generation_through_cleanup() {
        use dx_process_core::lifecycle::{
            CleanupBudget, EnvPolicy, Exit, StreamGroup, StreamOutcome, StreamSpec, StreamStdin,
            run_streamed,
        };
        let _fork = dx_testing::spawning();
        let scratch = dx_test_scratch::tempdir("dx-prune-test-streamed-");
        fs::create_dir_all(workspace_of(scratch.path())).expect("create workspace");
        let (workspace, _, _) = two_record_workspace(scratch.path());
        let dx_dir = state::local_dir(&workspace);
        let stale = generation(GenerationUse::Generated, '4');
        let stale_dir = dx_dir.join(stale.kind.dir_name()).join(&stale.hex);
        let lease =
            lease::acquire_shared(&dx_dir, stale.kind, &stale.hex, Duration::ZERO).expect("lease");
        let alive = scratch.path().join("child.alive");
        let gate = scratch.path().join("child.gate");
        let mut spec = StreamSpec::new(
            vec![
                dx_testing::process_probe().into_os_string(),
                "--hold".into(),
                format!("--gate={}", gate.display()).into(),
                format!("--alive-lock={}", alive.display()).into(),
            ],
            workspace.clone(),
            EnvPolicy::Inherited { extra: vec![] },
            StreamGroup::Owned,
        );
        spec.stdin = StreamStdin::Null;
        spec.held = vec![lease.into_file()];
        let run = thread::spawn(move || run_streamed(spec, CleanupBudget::STANDARD, &|| None));
        dx_testing::wait_armed(&alive);
        assert!(
            dx_testing::alive_lock_held(&alive),
            "the probe never started"
        );
        let plan = collect_inventory(&workspace, &[], &[])
            .expect("collect")
            .plan();
        let outcome = apply_plan(&workspace, &plan, Claims::default()).expect("apply");
        assert_eq!(outcome.skipped_leased_generations, vec![stale]);
        assert!(stale_dir.is_dir(), "the child's generation survives");
        fs::write(&gate, b"").expect("open the child gate");
        assert_eq!(
            run.join().expect("run thread").expect("probe runs"),
            StreamOutcome::Exited(Exit::Code(0))
        );
        let after_child = apply_plan(&workspace, &plan, Claims::default()).expect("re-apply");
        assert_eq!(
            after_child.skipped_leased_generations,
            Vec::<GenerationView>::new()
        );
        assert!(
            !stale_dir.exists(),
            "cleanup removes the generation once the child is gone"
        );
    }

    #[test]
    fn busy_lock_fails_after_deadline() {
        let scratch = {
            let __scratch = dx_test_scratch::tempdir("dx-prune-test-busy-");
            fs::create_dir_all(__scratch.path().join("ws")).expect("create workspace");
            __scratch
        };
        let root = scratch.path().to_path_buf();
        let workspace = workspace_of(&root);
        let dx_dir = state::local_dir(&workspace);
        fs::create_dir_all(&dx_dir).expect("dx dir");
        let held = acquire_commit_lock(&ManagedRoot::new(dx_dir), Duration::from_secs(10))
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
        let error = apply_plan_with_timeout(
            &workspace,
            &plan,
            Claims::default(),
            Duration::from_millis(1),
        )
        .unwrap_err();
        assert!(matches!(error, Failure::Busy { .. }));
        let pid = format!("pid {}", process::id());
        let text = error.to_string();
        assert!(text.contains(&pid), "{text}");
        assert!(
            text.ends_with("wait for it to finish, then retry"),
            "{text}"
        );
        drop(held);
        dx_atomic_fs::discard_dir(&root);
    }

    #[test]
    fn workspace_missing_fails() {
        let scratch = {
            let __scratch = dx_test_scratch::tempdir("dx-prune-test-ws-missing-");
            fs::create_dir_all(__scratch.path().join("ws")).expect("create workspace");
            __scratch
        };
        let root = scratch.path().to_path_buf();
        let missing = root.join("no-such-dir");
        assert!(matches!(
            collect_inventory(&missing, &[], &[]),
            Err(Failure::WorkspaceRoot { .. })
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
            apply_plan(&missing, &plan, Claims::default()),
            Err(Failure::WorkspaceRoot { path: _path })
        ));
        dx_atomic_fs::discard_dir(&root);
    }
}
