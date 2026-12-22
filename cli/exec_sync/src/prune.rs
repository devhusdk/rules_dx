use std::io::Write;
use std::path::Path;

use dx_error::DxError;
use dx_output::{NoticeEvent, OutputMode, notice_event};
use dx_setup::prune::apply::apply_plan;
use dx_setup::prune::live::collect_inventory_with_scan_from;

use dx_error::notice::NoticeCode;
use dx_exec_core::common::{emit_built, flush_out};

fn prune(workspace: &Path, proc_root: &Path, previous: Option<&str>) -> Result<(), DxError> {
    let inventory = collect_inventory_with_scan_from(workspace, proc_root, previous)
        .map_err(|error| DxError::infra(error.to_string()))?;
    let plan = inventory.plan();
    drop(
        apply_plan(workspace, &plan, inventory.claims)
            .map_err(|error| DxError::infra(error.to_string()))?,
    );
    Ok(())
}

pub(crate) fn prune_and_warn(
    workspace: &Path,
    proc_root: &Path,
    previous: Option<&str>,
    output: OutputMode,
    out: &mut dyn Write,
    err: &mut dyn Write,
) {
    let Err(message) = prune(workspace, proc_root, previous) else {
        return;
    };
    let message_2 = format!("could not prune old setups: {message}");
    if output == OutputMode::Json {
        let event = notice_event(&NoticeEvent::warning(NoticeCode::PruneFailed, &message_2));
        if emit_built(out, event).is_ok()
            && let Err(code) = flush_out(out)
        {
            tracing::info!(code, "cannot flush the warning event");
        }
    } else {
        dx_output::write_stderr(
            err,
            format_args!("dx: {}: {message_2}\n", NoticeCode::PruneFailed.name()),
        );
    }
}
