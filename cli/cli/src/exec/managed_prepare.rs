#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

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

use super::managed_codegen::{collect_managed_codegen, empty_generated_id, stage_codegen_side};
use super::managed_env::{collect_managed_env, empty_env_id, stage_env_side};
use dx_atomic_fs::lease::SharedLease;
use dx_exec_core::common::{
    CODE_INVALID_BEP, CODE_INVALID_RESULT, CODE_MANAGED_COMMIT_FAILED, CODE_UNREADABLE_BEP,
};
use std::path::{Path, PathBuf};

pub(crate) struct PreparedSync {
    pub sides: dx_setup::PreparedSides,
    pub leases: Vec<SharedLease>,
    pub artifacts: Vec<PathBuf>,
    pub sources: Vec<PathBuf>,
}

pub(crate) fn map_commit_error(error: dx_setup::CommitError) -> dx_error::DxError {
    match error {
        dx_setup::CommitError::NoCapability => dx_error::DxError::failure(
            "selected scope provides neither environment nor codegen capability",
        ),
        other @ (dx_setup::CommitError::WorkspaceRoot { path: _ }
        | dx_setup::CommitError::Busy { path: _, holder: _ }
        | dx_setup::CommitError::LockFailed { path: _, reason: _ }
        | dx_setup::CommitError::CurrentInvalid { reason: _ }
        | dx_setup::CommitError::RecordMismatch { reason: _ }
        | dx_setup::CommitError::Install { reason: _ }) => {
            dx_error::DxError::failure(other.to_string())
        }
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
        sides: dx_setup::PreparedSides {
            prepared_environment: Some(environment),
            prepared_generated: Some(generated),
            empty_environment: empty_env_id(),
            empty_generated: empty_generated_id(),
        },
        leases: vec![env_lease, codegen_lease],
        artifacts: codegen_plan
            .projection
            .iter()
            .map(|entry| PathBuf::from(&entry.artifact))
            .collect(),
        sources: codegen_plan.sources.iter().map(PathBuf::from).collect(),
    })
}
