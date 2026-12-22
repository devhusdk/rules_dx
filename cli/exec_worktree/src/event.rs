use std::io::Write;
use std::path::Path;

use dx_error::code::ErrorCode;
use dx_exec_core::common::{Failure, check_stdout_write, emit_built, emit_event, report_failure};
use dx_output::{
    FinishedCounts, NoticeEvent, OutputMode, ServerRss, SlotEvent, SummaryEvent, command_finished,
    command_started, notice_event, slot_event,
};
use dx_plan::args::Invocation;
use dx_worktree::WorktreeError;
use dx_worktree::ops::{Capacity, Row, Warning};

pub(crate) fn row_event(action: &str, row: &Row) -> serde_json::Value {
    let mut event = slot_event(&SlotEvent {
        action: action.to_owned(),
        path: row.path.to_string_lossy().into_owned(),
        slot: row.slot,
        branch: row.branch.clone(),
        holder: row.holder.clone(),
        state: row.state.name().to_owned(),
        reason: row.reason.map(str::to_owned),
        base: None,
        server: row.server,
        disk_bytes: row.disk_bytes,
    })
    .unwrap_or(serde_json::Value::Null);
    if let Some(map) = event.as_object_mut() {
        let _busy = map.insert("busy".to_owned(), serde_json::Value::Bool(row.busy));
        let _prunable = map.insert("prunable".to_owned(), serde_json::Value::Bool(row.prunable));
    }
    event
}

pub(crate) fn simple_event(
    action: &str,
    slot: Option<u32>,
    path: &Path,
    branch: Option<String>,
    state: &str,
) -> serde_json::Value {
    slot_event(&SlotEvent {
        action: action.to_owned(),
        path: path.to_string_lossy().into_owned(),
        slot,
        branch,
        holder: None,
        state: state.to_owned(),
        reason: None,
        base: None,
        server: false,
        disk_bytes: None,
    })
    .unwrap_or(serde_json::Value::Null)
}

pub(crate) fn write_line(out: &mut dyn Write, text: &str) -> Result<(), i32> {
    check_stdout_write(writeln!(out, "{text}"))
}

pub(crate) fn start(out: &mut dyn Write, invocation: &Invocation, mode: &str) -> Result<(), i32> {
    if invocation.output == OutputMode::Json {
        emit_built(out, command_started(invocation.command.name(), mode))?;
    }
    Ok(())
}

pub(crate) fn finish(out: &mut dyn Write, invocation: &Invocation, code: i32) -> i32 {
    if invocation.output == OutputMode::Json
        && let Err(exit) = emit_event(out, &command_finished(code, &FinishedCounts::default()))
    {
        return exit;
    }
    code
}

pub(crate) fn fail(
    invocation: &Invocation,
    out: &mut dyn Write,
    err: &mut dyn Write,
    error: &WorktreeError,
) -> i32 {
    report_failure(
        invocation.output,
        out,
        err,
        &Failure::new(
            ErrorCode::parse(error.code).unwrap_or(ErrorCode::InternalError),
            &error.message,
            error.exit(),
        ),
    )
}

pub(crate) fn summary(
    slots: u64,
    capacity: &Capacity,
    disk_bytes: Option<u64>,
    disk_cache_bytes: Option<u64>,
) -> SummaryEvent {
    SummaryEvent {
        cache_free_bytes: capacity.cache_free_bytes,
        disk_bytes,
        disk_cache_bytes,
        memory_available_bytes: capacity.memory_available_bytes,
        memory_total_bytes: capacity.memory_total_bytes,
        server_rss: capacity
            .servers
            .iter()
            .map(|server| ServerRss {
                pid: server.pid,
                rss_bytes: server.rss_bytes,
                workspace: server
                    .workspace
                    .as_ref()
                    .map(|dir| dir.to_string_lossy().into_owned()),
            })
            .collect(),
        servers: u64::try_from(capacity.servers.len()).unwrap_or(u64::MAX),
        servers_rss_bytes: capacity.servers_rss_bytes(),
        slots,
    }
}

pub(crate) fn warning_events(out: &mut dyn Write, warnings: &[Warning]) -> Result<(), i32> {
    for warning in warnings {
        let notice = NoticeEvent {
            related_command: Some("worktree".to_owned()),
            ..NoticeEvent::warning(warning.code, warning.message.clone())
        };
        emit_built(out, notice_event(&notice))?;
    }
    Ok(())
}
