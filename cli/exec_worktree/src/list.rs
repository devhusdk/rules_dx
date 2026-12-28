use core::fmt::Write as _;
use std::io::Write;
use std::path::Path;

use dx_exec_core::common::emit_event;
use dx_output::{OutputMode, summary_event};
use dx_plan::args::Invocation;
use dx_worktree::host::Host;
use dx_worktree::ops::{self, Listing, size};

use crate::event::{row_event, simple_event, start, summary, warning_events, write_line};
use crate::{Failed, open_pool};

pub(crate) fn list_lines(listing: &Listing) -> Vec<String> {
    let mut lines: Vec<String> = listing
        .warnings
        .iter()
        .map(|warning| format!("dx worktree: {}", warning.message))
        .collect();
    for row in &listing.rows {
        let slot = row
            .slot
            .map_or_else(|| "-".to_owned(), |slot| slot.to_string());
        let mut state = row.reason.map_or_else(
            || row.state.name().to_owned(),
            |reason| format!("{} ({reason})", row.state.name()),
        );
        if row.busy {
            state.push_str(" busy");
        }
        if row.prunable {
            state.push_str(" prunable");
        }
        lines.push(format!(
            "{slot}\t{}\t{}\t{}\t{}\t{}\t{}",
            row.branch.as_deref().unwrap_or("(detached)"),
            row.holder.as_deref().unwrap_or("-"),
            state,
            if row.server { "server" } else { "no server" },
            row.disk_bytes.map_or_else(|| "-".to_owned(), size),
            row.path.display()
        ));
    }
    let mut totals = format!(
        "{} bazel server(s) running, {} resident",
        listing.capacity.servers.len(),
        size(listing.capacity.servers_rss_bytes())
    );
    if let Some(bytes) = listing.disk_bytes {
        let _written = write!(totals, ", {} across slots", size(bytes));
    }
    if let Some(bytes) = listing.disk_cache_bytes {
        let _written = write!(totals, ", {} disk cache", size(bytes));
    }
    lines.push(totals);
    lines
}

pub(crate) fn list(
    invocation: &Invocation,
    workspace: &Path,
    host: &dyn Host,
    out: &mut dyn Write,
) -> Result<i32, Failed> {
    let pool = open_pool(workspace)?;
    let listing = ops::list(&pool, host, invocation.disk)?;
    start(out, invocation, "default")?;
    if invocation.output == OutputMode::Json {
        list_events(out, invocation, &listing)?;
    } else {
        for line in list_lines(&listing) {
            write_line(out, &line)?;
        }
    }
    Ok(0)
}

pub(crate) fn list_events(
    out: &mut dyn Write,
    invocation: &Invocation,
    listing: &Listing,
) -> Result<(), Failed> {
    warning_events(out, invocation, &listing.warnings)?;
    for row in &listing.rows {
        emit_event(out, &row_event("list", row))?;
    }
    let slots = u64::try_from(listing.rows.iter().filter(|row| row.slot.is_some()).count())
        .unwrap_or(u64::MAX);
    emit_event(
        out,
        &summary_event(&summary(
            slots,
            &listing.capacity,
            listing.disk_bytes,
            listing.disk_cache_bytes,
        )),
    )?;
    Ok(())
}

pub(crate) fn path(
    invocation: &Invocation,
    workspace: &Path,
    branch: &str,
    out: &mut dyn Write,
) -> Result<i32, Failed> {
    let pool = open_pool(workspace)?;
    let found = ops::path_of(&pool, branch)?;
    start(out, invocation, "default")?;
    if invocation.output == OutputMode::Json {
        emit_event(
            out,
            &simple_event(
                "path",
                pool.slot_of(&found),
                &found,
                Some(branch.to_owned()),
                "held",
            ),
        )?;
    } else {
        write_line(out, &found.to_string_lossy())?;
    }
    Ok(0)
}
