use super::codegen::{collect_managed_codegen, empty_generated_id, stage_codegen_side};
use super::environment::{collect_managed_env, empty_env_id, stage_env_side};
use dx_atomic_fs::lease::SharedLease;
use dx_exec_core::common::{
    CODE_INVALID_BEP, CODE_INVALID_RESULT, CODE_MANAGED_COMMIT_FAILED, CODE_UNREADABLE_BEP,
};
use std::path::Path;

pub(crate) struct PreparedSync {
    pub leases: Vec<SharedLease>,
    pub sides: dx_setup::PreparedSides,
}

pub(crate) fn map_commit_error(error: dx_setup::CommitError) -> dx_error::DxError {
    match error {
        dx_setup::CommitError::NoCapability => dx_error::DxError::failure(
            "selected scope provides neither environment nor codegen capability",
        ),
        other @ (dx_setup::CommitError::WorkspaceRoot { .. }
        | dx_setup::CommitError::Busy { .. }
        | dx_setup::CommitError::LockFailed { .. }
        | dx_setup::CommitError::CurrentInvalid { .. }
        | dx_setup::CommitError::RecordMismatch { .. }
        | dx_setup::CommitError::Install { .. }) => dx_error::DxError::failure(other.to_string()),
    }
}

pub(crate) fn prepare_error_code(error: &dx_error::DxError) -> &'static str {
    let message = error.message();
    if message.starts_with("failed to read build events: ") {
        CODE_UNREADABLE_BEP
    } else if message.starts_with("invalid build events")
        || message.starts_with("invalid BEP config")
    {
        CODE_INVALID_BEP
    } else if message.starts_with("invalid codegen plan") || message.starts_with("invalid env plan")
    {
        CODE_INVALID_RESULT
    } else {
        CODE_MANAGED_COMMIT_FAILED
    }
}

pub(crate) fn prepare_managed_sides(
    workspace: &Path,
    state_root: &Path,
    bep: &Path,
) -> Result<PreparedSync, dx_error::DxError> {
    let (_, env_plan) = collect_managed_env(bep, workspace)?;
    let (_, codegen_plan) = collect_managed_codegen(bep, workspace)?;
    let (environment, env_lease) = stage_env_side(state_root, &env_plan)?;
    let (generated, codegen_lease) = stage_codegen_side(state_root, workspace, &codegen_plan)?;
    Ok(PreparedSync {
        leases: vec![env_lease, codegen_lease],
        sides: dx_setup::PreparedSides {
            prepared_environment: Some(environment),
            prepared_generated: Some(generated),
            empty_environment: empty_env_id(),
            empty_generated: empty_generated_id(),
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use dx_path::state;
    use dx_setup::ENVIRONMENTS_DIR_NAME;
    use std::fs;
    use std::path::PathBuf;

    #[test]
    fn managed_empty_sides_derive_the_managed_empty_identities() {
        let workspace = dx_test_scratch::tempdir("dx-exec-test-managed-empty-sides-ws-");
        let workspace_2 = workspace.path();
        let codegen_plan = dx_codegen::collect_plan(&[]).expect("empty codegen plan");
        let (staged, _lease) =
            stage_codegen_side(workspace_2, workspace_2, &codegen_plan).expect("stage");
        assert_eq!(staged, empty_generated_id());
        let env_plan = dx_env_plan::collect_plan(&[]).expect("empty env plan");
        let (staged_2, _held) = stage_env_side(workspace_2, &env_plan).expect("stage");
        assert_eq!(staged_2, empty_env_id());
        let values = fs::read_to_string(
            state::local_dir(workspace_2)
                .join(ENVIRONMENTS_DIR_NAME)
                .join(empty_env_id().as_str())
                .join("values.json"),
        )
        .expect("values");
        assert_eq!(values, "{}");
    }

    #[test]
    fn managed_commit_errors_map_to_failures() {
        let error = map_commit_error(dx_setup::CommitError::NoCapability);
        assert!(
            error.message().contains("neither environment nor codegen"),
            "{error}"
        );
        assert_eq!(error.exit_code(), dx_error::EXIT_FAILURE);
        let error_2 = map_commit_error(dx_setup::CommitError::WorkspaceRoot {
            path: PathBuf::from("missing"),
        });
        assert_eq!(error_2.exit_code(), dx_error::EXIT_FAILURE);
    }
}
