use std::io::Write;
use std::path::Path;

use dx_exec_core::common::emit_event;
use dx_output::{OutputMode, SlotEvent, SummaryEvent, slot_event, summary_event};
use dx_plan::args::Invocation;
use dx_worktree::hook::cloud_slot_warning;
use dx_worktree::host::Host;
use dx_worktree::ops::{self, AddRequest, Added};
use dx_worktree::pool::Who;

use crate::event::{start, summary, warning_events, write_line};
use crate::hook::warn_lines;
use crate::invocation::quiet_text;
use crate::{Failed, env_var, open_pool};

pub(crate) fn add(
    invocation: &Invocation,
    workspace: &Path,
    host: &dyn Host,
    who: &Who,
    branch: &str,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> Result<i32, Failed> {
    let pool = open_pool(workspace)?;
    let _claim = ops::claim(&pool, host, who, workspace)?;
    let mut added = ops::add(
        &pool,
        host,
        who,
        &AddRequest::new(
            branch.to_owned(),
            invocation.create.clone(),
            invocation.force,
            false,
        ),
    )?;
    added.warnings.extend(cloud_slot_warning(&env_var));
    let slots = u64::try_from(pool.slot_count()?).unwrap_or(u64::MAX);
    let totals = summary(
        slots,
        &ops::capacity(&pool, host, host.servers()),
        None,
        None,
    );
    add_output(out, err, invocation, branch, &added, &totals)?;
    Ok(0)
}

pub(crate) fn add_output(
    out: &mut dyn Write,
    err: &mut dyn Write,
    invocation: &Invocation,
    branch: &str,
    added: &Added,
    summary: &SummaryEvent,
) -> Result<(), i32> {
    start(out, invocation, "default")?;
    if invocation.output == OutputMode::Json {
        warning_events(out, invocation, &added.warnings)?;
        let event = slot_event(&SlotEvent {
            action: "add".to_owned(),
            path: added.path.to_string_lossy().into_owned(),
            slot: Some(added.slot),
            branch: Some(branch.to_owned()),
            holder: None,
            state: "held".to_owned(),
            reason: None,
            base: added.base.clone(),
            server: false,
            disk_bytes: None,
        })
        .unwrap_or(serde_json::Value::Null);
        emit_event(out, &event)?;
        emit_event(out, &summary_event(summary))?;
    } else if invocation.path_only || quiet_text(invocation) {
        warn_lines(err, &added.warnings);
        if let Some(base) = added.base.as_deref() {
            dx_output::write_stderr(
                err,
                format_args!("dx worktree: started {branch} from {base}\n"),
            );
        }
        write_line(out, &added.path.to_string_lossy())?;
    } else {
        for warning in &added.warnings {
            write_line(out, &format!("dx worktree: {}", warning.message))?;
        }
        if let Some(base) = added.base.as_deref() {
            write_line(out, &format!("dx worktree: started {branch} from {base}"))?;
        }
        write_line(
            out,
            &format!(
                "dx worktree: {branch} is in slot {} at {}",
                added.slot,
                added.path.display()
            ),
        )?;
    }
    Ok(())
}
