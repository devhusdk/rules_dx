use super::managed_staging::{ensure_generation_dir, symlink_leaf};
use dx_atomic_fs::lease::SharedLease;
use dx_exec_core::common::{ExecError, collect_targets};
use alloc::collections::BTreeMap;
use std::path::Path;
use std::fs;

pub(in crate) const ENV_ARTIFACTS_DIR: &str = "artifacts";

pub(in crate) const ENV_VALUES_FILE: &str = "values.json";

pub(in crate) type ManagedEnvCollection = (Vec<dx_bep::TargetOutput>, dx_env_plan::CollectedPlan);

pub(in crate) fn collect_managed_env(
    bep: &Path,
    workspace: &Path,
) -> Result<ManagedEnvCollection, dx_error::DxError> {
    let outputs = collect_targets(bep, dx_env_plan::OUTPUT_GROUP, workspace)?;
    let plan = dx_env_plan::collect_plan(&outputs)
        .map_err(|err| dx_error::DxError::failure(format!("invalid env plan: {err}")))?;
    Ok((outputs, plan))
}

pub(in crate) fn empty_env_id() -> dx_setup::GenerationId {
    dx_setup::GenerationId::from_digest(dx_env_plan::plan_digest("[]"))
}

fn validate_env_key(key: &str) -> Result<(), ExecError> {
    if key.is_empty() {
        return Err(ExecError::EmptyEnvKey);
    }
    if key.contains('/') || key.contains('\\') || key == "." || key == ".." {
        return Err(ExecError::BadEnvKey {
            key: key.to_owned(),
        });
    }
    Ok(())
}

pub(in crate) fn stage_env_generation(
    state_root: &Path,
    id: &dx_setup::GenerationId,
    projection: &[dx_env_plan::ProjectionEntry],
) -> Result<SharedLease, dx_error::DxError> {
    let (dir, lease) =
        ensure_generation_dir(state_root, dx_setup::ENVIRONMENTS_DIR_NAME, id.as_str())?;
    let mut seen: BTreeMap<&str, (&str, &str)> = BTreeMap::new();
    for entry in projection {
        validate_env_key(&entry.key)
            .map_err(|reason| dx_error::DxError::failure(format!("invalid env plan: {reason}")))?;
        if let Some((value, artifact)) = seen.insert(
            entry.key.as_str(),
            (entry.value.as_str(), entry.artifact.as_str()),
        ) && (value != entry.value.as_str() || artifact != entry.artifact.as_str())
        {
            return Err(dx_error::DxError::failure(format!(
                "env identity key {} maps to multiple inputs",
                entry.key
            )));
        }
    }
    let artifacts = dir.join(ENV_ARTIFACTS_DIR);
    fs::create_dir_all(&artifacts).map_err(|err| {
        dx_error::DxError::failure(format!("cannot create {}: {err}", artifacts.display()))
    })?;
    for entry in projection {
        let artifact = Path::new(&entry.artifact);
        if artifact.symlink_metadata().is_err() {
            return Err(dx_error::DxError::failure(format!(
                "invalid env plan: referenced artifact {} is missing; Bazel owns materialization",
                entry.artifact
            )));
        }
        let leaf = artifacts.join(&entry.key);
        let needs_link = match fs::symlink_metadata(&leaf) {
            Ok(meta) => {
                if meta.file_type().is_dir() && !meta.file_type().is_symlink() {
                    return Err(dx_error::DxError::failure(format!(
                        "invalid env plan: env identity key {} collides within its generation",
                        entry.key
                    )));
                }
                match fs::read_link(&leaf) {
                    Ok(current) if current == *artifact => false,
                    _ => {
                        fs::remove_file(&leaf).map_err(|err| {
                            dx_error::DxError::failure(format!(
                                "cannot replace {}: {err}",
                                leaf.display()
                            ))
                        })?;
                        true
                    }
                }
            }
            Err(_) => true,
        };
        if needs_link {
            symlink_leaf(artifact, &leaf).map_err(|err| {
                dx_error::DxError::failure(format!("cannot link {}: {err}", leaf.display()))
            })?;
        }
    }
    let values: BTreeMap<&str, &str> = seen
        .iter()
        .map(|(key, (value, _))| (*key, *value))
        .collect();
    let rendered = serde_json::to_string(&values)
        .map_err(|err| dx_error::DxError::failure(format!("cannot render values.json: {err}")))?;
    let target = dir.join(ENV_VALUES_FILE);
    dx_atomic_fs::write_atomic(&target, rendered.as_bytes()).map_err(|err| {
        dx_error::DxError::failure(format!("cannot publish {}: {err}", target.display()))
    })?;
    Ok(lease)
}

pub(in crate) fn stage_env_side(
    state_root: &Path,
    plan: &dx_env_plan::CollectedPlan,
) -> Result<(dx_setup::GenerationId, SharedLease), dx_error::DxError> {
    let id = dx_setup::GenerationId::from_digest(plan.digest);
    let lease = stage_env_generation(state_root, &id, &plan.projection)?;
    Ok((id, lease))
}

#[cfg(test)]
mod tests {
    use super::super::test_support::*;
    use super::*;
    use dx_setup::{ENVIRONMENTS_DIR_NAME, read_current_pair};
    use dx_atomic_fs::lease::GenerationUse;
    use dx_path::state;
    use std::fs;
    use std::time::Duration;

    #[test]
    fn managed_live_invalid_env_shard_fails_closed() {
        let mut harness = Harness::new("managed-bad-env-shard");
        let shard = harness.temp.join("bad.dxenv.pb");
        fs::write(&shard, b"not an env shard").expect("shard");
        harness.raw_bep = Some(managed_shard_bep(&shard, dx_env_plan::OUTPUT_GROUP));
        let (code, _, err) = harness.run(&["sync"]);
        assert_eq!(code, 1_i32, "{err}");
        assert!(
            err.contains("dx: invalid_result: invalid env plan"),
            "{err}"
        );
        assert_eq!(
            read_current_pair(&harness.workspace).expect("read current"),
            None,
            "collection failure commits nothing"
        );
    }

    #[test]
    fn managed_env_keys_validate() {
        assert!(validate_env_key("key.json").is_ok());
        for bad in ["", "a/b", "a\\b", ".", ".."] {
            assert!(validate_env_key(bad).is_err(), "env key {bad:?} must fail");
        }
    }

    #[test]
    fn staged_environment_stays_leased_until_released() {
        let fixture = managed_stage_fixture("managed-env-leased");
        let workspace = fixture.workspace().to_path_buf();
        let first = fixture.first.clone();
        let id = empty_env_id();
        let lease =
            stage_env_generation(&workspace, &id, &[env_entry("k", "v", &first)]).expect("stage");
        assert!(
            dx_atomic_fs::lease::shared_held(
                &state::local_dir(&workspace),
                GenerationUse::Environment,
                id.as_str(),
            )
            .expect("probe"),
            "staging holds the generation lease so cleanup cannot prune mid-stage"
        );
        drop(lease);
        let path = dx_atomic_fs::lease::lease_path(
            &state::local_dir(&workspace),
            GenerationUse::Environment,
            id.as_str(),
        )
        .expect("lease path");
        let freed = dx_test_wait::lock_free(&path, Duration::from_secs(5));
        assert!(
            freed.is_ok(),
            "releasing the staging lease makes the generation prunable again: {freed:?}"
        );
    }

    #[test]
    fn managed_stage_env_mirrors_leaves_and_values() {
        let fixture = managed_stage_fixture("managed-env-mirror");
        let workspace = fixture.workspace().to_path_buf();
        let first = fixture.first.clone();
        let second = fixture.second.clone();
        let id = empty_env_id();
        let projection = vec![
            env_entry("k2", "x\"y", &second),
            env_entry("k1", "v1", &first),
        ];
        drop(stage_env_generation(&workspace, &id, &projection).expect("stage"));
        let dir = state::local_dir(&workspace)
            .join(ENVIRONMENTS_DIR_NAME)
            .join(id.as_str());
        assert_eq!(
            fs::read_link(dir.join("artifacts/k1")).expect("leaf"),
            first
        );
        assert_eq!(
            fs::read_link(dir.join("artifacts/k2")).expect("leaf"),
            second
        );
        let values = fs::read_to_string(dir.join("values.json")).expect("values");
        assert_eq!(values, "{\"k1\":\"v1\",\"k2\":\"x\\\"y\"}");
        assert!(
            !dir.join("values.json.next").exists(),
            "staging file is always published"
        );
        drop(stage_env_generation(&workspace, &id, &projection).expect("restage"));
        assert_eq!(
            fs::read_link(dir.join("artifacts/k1")).expect("leaf"),
            first
        );
        fs::remove_file(dir.join("artifacts/k1")).expect("remove leaf");
        symlink_leaf(&second, &dir.join("artifacts/k1")).expect("stale leaf");
        drop(stage_env_generation(&workspace, &id, &projection).expect("repair stale"));
        assert_eq!(
            fs::read_link(dir.join("artifacts/k1")).expect("leaf"),
            first
        );
        let doubled = vec![env_entry("k1", "v1", &first), env_entry("k1", "v1", &first)];
        drop(stage_env_generation(&workspace, &id, &doubled).expect("identical duplicates"));
    }

    #[test]
    fn managed_stage_env_rejects_bad_plans() {
        let fixture = managed_stage_fixture("managed-env-reject");
        let workspace = fixture.workspace().to_path_buf();
        let first = fixture.first.clone();
        let second = fixture.second.clone();
        let id = empty_env_id();
        for key in ["", "a/b", ".", ".."] {
            let message = stage_env_generation(&workspace, &id, &[env_entry(key, "v", &first)])
                .expect_err("bad key")
                .to_string();
            assert!(message.contains("invalid env plan"), "{message}");
        }
        for projection in [
            vec![env_entry("k", "v1", &first), env_entry("k", "v2", &first)],
            vec![env_entry("k", "v", &first), env_entry("k", "v", &second)],
        ] {
            let message = stage_env_generation(&workspace, &id, &projection)
                .expect_err("conflict")
                .to_string();
            assert!(message.contains("multiple inputs"), "{message}");
        }
        let missing = workspace.join("no-such-artifact.txt");
        let message = stage_env_generation(&workspace, &id, &[env_entry("k", "v", &missing)])
            .expect_err("missing artifact")
            .to_string();
        assert!(message.contains("Bazel owns materialization"), "{message}");
        let dir_id = dx_setup::GenerationId::new(&"4".repeat(64)).expect("fixture id");
        let (dir, _lease) =
            ensure_generation_dir(&workspace, ENVIRONMENTS_DIR_NAME, dir_id.as_str())
                .expect("gen dir");
        fs::create_dir_all(dir.join("artifacts")).expect("artifacts dir");
        fs::create_dir_all(dir.join("artifacts/k")).expect("blocking dir");
        let message_5 = stage_env_generation(&workspace, &dir_id, &[env_entry("k", "v", &first)])
            .expect_err("generation collision")
            .to_string();
        assert!(
            message_5.contains("collides within its generation"),
            "{message_5}"
        );
        let blocked_id = dx_setup::GenerationId::new(&"5".repeat(64)).expect("fixture id");
        let (blocked_dir, _held) =
            ensure_generation_dir(&workspace, ENVIRONMENTS_DIR_NAME, blocked_id.as_str())
                .expect("gen dir");
        fs::write(blocked_dir.join("artifacts"), "file").expect("blocking file");
        let message_4 = stage_env_generation(&workspace, &blocked_id, &[env_entry("k", "v", &first)])
            .expect_err("artifacts creation")
            .to_string();
        assert!(message_4.contains("cannot create"), "{message_4}");
        let publish_id = dx_setup::GenerationId::new(&"7".repeat(64)).expect("fixture id");
        let (publish_dir, _published) =
            ensure_generation_dir(&workspace, ENVIRONMENTS_DIR_NAME, publish_id.as_str())
                .expect("gen dir");
        fs::create_dir_all(publish_dir.join("values.json")).expect("blocking dir");
        let message_3 = stage_env_generation(&workspace, &publish_id, &[env_entry("k", "v", &first)])
            .expect_err("values publish")
            .to_string();
        assert!(message_3.contains("cannot publish"), "{message_3}");
    }

    #[test]
    #[cfg(unix)]
    fn managed_stage_env_filesystem_failures_fail_closed() {
        let fixture = managed_stage_fixture("managed-env-fs");
        let workspace = fixture.workspace().to_path_buf();
        let first = fixture.first.clone();
        let second = fixture.second.clone();
        let id = empty_env_id();
        drop(stage_env_generation(&workspace, &id, &[env_entry("k", "v", &first)]).expect("stage"));
        let dir = state::local_dir(&workspace)
            .join(ENVIRONMENTS_DIR_NAME)
            .join(id.as_str());
        set_mode(&dir.join("artifacts"), 0o555);
        let replaced = stage_env_generation(&workspace, &id, &[env_entry("k", "v", &second)]);
        let linked = stage_env_generation(&workspace, &id, &[env_entry("fresh", "v", &second)]);
        set_mode(&dir.join("artifacts"), 0o755);
        if dx_test_scratch::running_as_root() {
            drop(replaced.expect("root replaces"));
            drop(linked.expect("root links"));
            return;
        }
        let message = replaced.expect_err("cannot replace").to_string();
        assert!(message.contains("cannot replace"), "{message}");
        let message_2 = linked.expect_err("cannot link").to_string();
        assert!(message_2.contains("cannot link"), "{message_2}");
    }
}
