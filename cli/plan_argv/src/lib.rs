use dx_error::DxError;
use dx_process::{ArgvPolicy, WorkflowArgv};

#[inline]
pub fn workflow_argv(
    policy: ArgvPolicy<'_>,
    request: WorkflowArgv<'_>,
) -> Result<Vec<String>, DxError> {
    dx_process::build_workflow_argv_with(policy, request)
}
