extern crate alloc;

use alloc::borrow::Cow;
use core::fmt::Write as _;
use std::env;
use std::ffi::OsStr;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use dx_exec_core::common::{
    Env, Failure, check_stdout_write, emit_built, emit_event, report_failure, set_field,
};
use dx_output::{
    FinishedCounts, NoticeEvent, OutputMode, ServerRss, SlotEvent, SummaryEvent, command_finished,
    command_started, notice_event, slot_event, summary_event,
};
use dx_plan::args::Invocation;
use dx_plan::slots::{self, admit};
use dx_process::rc;
use dx_worktree::bazel;
use dx_worktree::hook::Kind;
use dx_worktree::host::{Host, SYSTEM};
use dx_worktree::ops::{
    self, AddRequest, Added, Capacity, Listing, PrunePlan, Released, Row, Warning, size,
};
use dx_worktree::pool::{Pool, Who, cache_base, lease_for_dir};
use dx_worktree::{WorktreeError, hook};

enum Failed {
    Error(WorktreeError),
    Exit(i32),
}

impl From<WorktreeError> for Failed {
    fn from(error: WorktreeError) -> Self {
        Self::Error(error)
    }
}

impl From<i32> for Failed {
    fn from(code: i32) -> Self {
        Self::Exit(code)
    }
}

fn env_var(name: &str) -> Option<String> {
    env::var(name).ok().filter(|value| !value.is_empty())
}

fn open_pool(dir: &Path) -> Result<Pool, WorktreeError> {
    let base = cache_base(&env_var)?;
    Pool::open(dir, &base)
}

fn row_event(action: &str, row: &Row) -> serde_json::Value {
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

fn simple_event(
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

fn write_line(out: &mut dyn Write, text: &str) -> Result<(), i32> {
    check_stdout_write(writeln!(out, "{text}"))
}

fn start(out: &mut dyn Write, invocation: &Invocation, mode: &str) -> Result<(), i32> {
    if invocation.output == OutputMode::Json {
        emit_built(out, command_started(invocation.command.name(), mode))?;
    }
    Ok(())
}

fn finish(out: &mut dyn Write, invocation: &Invocation, code: i32) -> i32 {
    if invocation.output == OutputMode::Json
        && let Err(exit) = emit_event(out, &command_finished(code, &FinishedCounts::default()))
    {
        return exit;
    }
    code
}

fn fail(
    invocation: &Invocation,
    out: &mut dyn Write,
    err: &mut dyn Write,
    error: &WorktreeError,
) -> i32 {
    report_failure(
        invocation.output,
        out,
        err,
        &Failure::new(error.code, &error.message, error.exit()),
    )
}

#[inline]
pub fn execute_worktree(requested: &Invocation, env: Env<'_>) -> i32 {
    let workspace = env.workspace;
    let out = env.out;
    let err = env.err;
    let host = SYSTEM;
    let who = Who::from_env(&env_var);
    let mut words: Vec<&str> = requested.targets.iter().map(String::as_str).collect();
    if words.is_empty() {
        words.push("list");
    }
    let verb = words.first().copied().unwrap_or("list");
    if let Some(flag) = misplaced_flag(requested, verb) {
        let error = WorktreeError::usage(
            "invalid_arguments",
            &format!("option {flag:?} is not supported by dx worktree {verb}"),
        );
        return fail(requested, out, err, &error);
    }
    let invocation = &*path_only_output(requested);
    if let ["hook", word] = *words.as_slice()
        && let Some(kind) = Kind::from_word(word)
    {
        if kind == Kind::Bazel {
            return bazel_hook(workspace, &[], err);
        }
        let stdin = read_stdin();
        return run_hook(kind, &stdin, workspace, &host, &who, out, err);
    }
    let result = match *words.as_slice() {
        ["add", branch] => add(invocation, workspace, &host, &who, branch, out, err),
        ["release"] => release(invocation, workspace, &host, &who, None, out),
        ["release", path] => release(invocation, workspace, &host, &who, Some(path), out),
        ["list"] => list(invocation, workspace, &host, out),
        ["path", branch] => path(invocation, workspace, branch, out),
        ["prune"] => prune(invocation, workspace, &host, out),
        _ => Err(Failed::Error(WorktreeError::usage(
            "invalid_arguments",
            "want one of: add, release, list, path, prune, hook",
        ))),
    };
    match result {
        Ok(code) => finish(out, invocation, code),
        Err(Failed::Exit(code)) => code,
        Err(Failed::Error(error)) => fail(invocation, out, err, &error),
    }
}

fn misplaced_flag(invocation: &Invocation, sub: &str) -> Option<&'static str> {
    if invocation.create.is_some() && sub != "add" {
        return Some("--create");
    }
    if invocation.force && sub != "release" && sub != "add" {
        return Some("--force");
    }
    if invocation.disk && sub != "list" {
        return Some("--disk");
    }
    if invocation.bases && sub != "prune" {
        return Some("--bases");
    }
    if invocation.download_age.is_some() && sub != "prune" {
        return Some("--download-age");
    }
    if invocation.apply && sub != "prune" {
        return Some("--apply");
    }
    if invocation.path_only && sub != "add" {
        return Some("--path-only");
    }
    None
}

fn path_only_output(invocation: &Invocation) -> Cow<'_, Invocation> {
    if !invocation.path_only || quiet_text(invocation) {
        return Cow::Borrowed(invocation);
    }
    let mut quiet = invocation.clone();
    quiet.output = OutputMode::Text { quiet: true };
    Cow::Owned(quiet)
}

fn add(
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
    let added = ops::add(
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
    let slots = u64::try_from(pool.records().len()).unwrap_or(u64::MAX);
    let totals = summary(
        slots,
        &ops::capacity(&pool, host, host.servers()),
        None,
        None,
    );
    add_output(out, err, invocation, branch, &added, &totals)?;
    Ok(0)
}

fn summary(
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

fn warning_events(out: &mut dyn Write, warnings: &[Warning]) -> Result<(), i32> {
    for warning in warnings {
        let notice = NoticeEvent {
            related_command: Some("worktree".to_owned()),
            ..NoticeEvent::warning(warning.code, warning.message.clone())
        };
        emit_built(out, notice_event(&notice))?;
    }
    Ok(())
}

fn quiet_text(invocation: &Invocation) -> bool {
    invocation.output == OutputMode::Text { quiet: true }
}

fn add_output(
    out: &mut dyn Write,
    err: &mut dyn Write,
    invocation: &Invocation,
    branch: &str,
    added: &Added,
    summary: &SummaryEvent,
) -> Result<(), i32> {
    start(out, invocation, "default")?;
    if invocation.output == OutputMode::Json {
        warning_events(out, &added.warnings)?;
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

fn release_target(path: Option<&str>, workspace: &Path, run_dir: &Path) -> PathBuf {
    path.map_or_else(
        || workspace.to_path_buf(),
        |given| {
            let candidate = PathBuf::from(given);
            if candidate.is_absolute() {
                candidate
            } else {
                run_dir.join(candidate)
            }
        },
    )
}

fn release_pool(workspace: &Path, target: &Path) -> Result<Pool, WorktreeError> {
    if !workspace.exists()
        && let Some(pool) = Pool::open_slot(target)
    {
        return Ok(pool);
    }
    open_pool(workspace)
}

fn slot_number(path: &str, target: &Path) -> Option<u32> {
    if path.is_empty() || !path.bytes().all(|byte| byte.is_ascii_digit()) || target.exists() {
        return None;
    }
    path.parse().ok()
}

fn slot_target(path: Option<&str>, target: PathBuf, slot_path: impl Fn(u32) -> PathBuf) -> PathBuf {
    path.and_then(|text| slot_number(text, &target))
        .map_or(target, slot_path)
}

fn release(
    invocation: &Invocation,
    workspace: &Path,
    host: &dyn Host,
    who: &Who,
    path: Option<&str>,
    out: &mut dyn Write,
) -> Result<i32, Failed> {
    let cwd = dx_process::current_directory().unwrap_or_else(|_| workspace.to_path_buf());
    let mut target = release_target(path, workspace, &cwd);
    let gone = !workspace.exists();
    let pool = release_pool(workspace, &target)?;
    target = slot_target(path, target, |slot| pool.slot_path(slot));
    if !gone {
        let _claim = ops::claim(&pool, host, who, workspace)?;
    }
    let released = ops::release(&pool, host, who, &target, invocation.force)?;
    release_output(out, invocation, &released)?;
    Ok(0)
}

fn release_output(
    out: &mut dyn Write,
    invocation: &Invocation,
    released: &Released,
) -> Result<(), i32> {
    start(out, invocation, "default")?;
    if invocation.output == OutputMode::Json {
        warning_events(out, &released.warnings)?;
        emit_event(
            out,
            &simple_event(
                "release",
                released.slot,
                &released.path,
                released.branch.clone(),
                if released.removed { "removed" } else { "free" },
            ),
        )?;
        return Ok(());
    }
    if quiet_text(invocation) {
        return Ok(());
    }
    for warning in &released.warnings {
        write_line(out, &format!("dx worktree: {}", warning.message))?;
    }
    match (released.removed, released.slot) {
        (true, _) => write_line(
            out,
            &format!("dx worktree: removed {}", released.path.display()),
        )?,
        (false, Some(slot)) if released.already_free => {
            write_line(out, &format!("dx worktree: slot {slot} is already free"))?;
        }
        (false, Some(slot)) => write_line(
            out,
            &format!(
                "dx worktree: released slot {slot} at {}",
                released.path.display()
            ),
        )?,
        (false, None) => {}
    }
    Ok(())
}

fn list_lines(listing: &Listing) -> Vec<String> {
    let mut lines = Vec::new();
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

fn list(
    invocation: &Invocation,
    workspace: &Path,
    host: &dyn Host,
    out: &mut dyn Write,
) -> Result<i32, Failed> {
    let pool = open_pool(workspace)?;
    let listing = ops::list(&pool, host, invocation.disk)?;
    start(out, invocation, "default")?;
    if invocation.output == OutputMode::Json {
        list_events(out, &listing)?;
    } else {
        for line in list_lines(&listing) {
            write_line(out, &line)?;
        }
    }
    Ok(0)
}

fn list_events(out: &mut dyn Write, listing: &Listing) -> Result<(), Failed> {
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

fn path(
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

fn prune_lines(plan: &PrunePlan) -> Vec<String> {
    let mut lines = Vec::new();
    for slot in &plan.releases {
        lines.push(format!(
            "release slot {} idle {} hours, {}: {}",
            slot.slot,
            slot.idle_hours,
            size(slot.bytes),
            slot.path.display()
        ));
    }
    for slot in &plan.slots {
        lines.push(format!(
            "slot {} idle {} days, {}: {}",
            slot.slot,
            slot.idle_days,
            size(slot.bytes),
            slot.path.display()
        ));
    }
    for external in &plan.externals {
        lines.push(format!(
            "external worktree {}, {}: {}",
            external.branch.as_deref().unwrap_or("(detached)"),
            size(external.bytes),
            external.path.display()
        ));
    }
    for base in &plan.bases {
        lines.push(if let ops::BaseOwner::Slot(slot) = base.owner {
            format!(
                "output base of free slot {slot}, {}: {}",
                size(base.bytes),
                base.dir.display()
            )
        } else if let ops::BaseOwner::Config(slot) = base.owner {
            format!(
                "stale config of slot {slot}, {}: {}",
                size(base.bytes),
                base.dir.display()
            )
        } else if base.owner == ops::BaseOwner::Bazel {
            format!(
                "Bazel {} named by no checkout, {}: {}",
                bazel_name(&base.workspace),
                size(base.bytes),
                base.dir.display()
            )
        } else if base.owner == ops::BaseOwner::Install {
            format!(
                "install base used by no server, {}: {}",
                size(base.bytes),
                base.dir.display()
            )
        } else if base.owner == ops::BaseOwner::Source {
            format!(
                "dx source build of {}, {}: {}",
                base.workspace.display(),
                size(base.bytes),
                base.dir.display()
            )
        } else {
            format!(
                "output base of removed {}, {}: {}",
                base.workspace.display(),
                size(base.bytes),
                base.dir.display()
            )
        });
    }
    for cache in &plan.caches {
        lines.push(format!(
            "cache of free slot {}, {}: {}",
            cache.slot,
            size(cache.bytes),
            cache.path.display()
        ));
    }
    for downloads in &plan.downloads {
        lines.push(format!(
            "repository cache downloads unused for 30 days, {} entries, {}: {}",
            downloads.entries.len(),
            size(downloads.bytes),
            downloads.cache.display()
        ));
    }
    lines
}

fn skipped_lines(
    slots: &[ops::PruneSkippedSlot],
    bases: &[ops::PruneKeptBase],
    caches: &[ops::PruneSkippedCache],
) -> Vec<String> {
    let mut lines: Vec<String> = slots
        .iter()
        .map(|slot| {
            format!(
                "skipped slot {} ({}): {}",
                slot.slot,
                slot.reason,
                slot.path.display()
            )
        })
        .collect();
    lines.extend(bases.iter().map(|base| {
        if let ops::BaseOwner::Slot(slot) = base.owner {
            format!(
                "skipped output base of free slot {slot} ({}): {}",
                base.reason,
                base.dir.display()
            )
        } else if let ops::BaseOwner::Config(slot) = base.owner {
            format!(
                "skipped stale config of slot {slot} ({}): {}",
                base.reason,
                base.dir.display()
            )
        } else if base.owner == ops::BaseOwner::Bazel {
            format!(
                "skipped Bazel {} ({}): {}",
                bazel_name(&base.workspace),
                base.reason,
                base.dir.display()
            )
        } else if base.owner == ops::BaseOwner::Install {
            format!(
                "skipped install base ({}): {}",
                base.reason,
                base.dir.display()
            )
        } else if base.owner == ops::BaseOwner::Source {
            format!(
                "skipped dx source build of {} ({}): {}",
                base.workspace.display(),
                base.reason,
                base.dir.display()
            )
        } else {
            format!(
                "skipped output base of removed {} ({}): {}",
                base.workspace.display(),
                base.reason,
                base.dir.display()
            )
        }
    }));
    lines.extend(caches.iter().map(|cache| {
        format!(
            "skipped cache of free slot {} ({}): {}",
            cache.slot,
            cache.reason,
            cache.path.display()
        )
    }));
    lines
}

fn bazel_name(metadata: &Path) -> String {
    metadata.file_name().map_or_else(
        || metadata.display().to_string(),
        |name| name.to_string_lossy().into_owned(),
    )
}

fn kept_base_line(base: &ops::PruneKeptBase) -> String {
    let owner = if base.owner == ops::BaseOwner::Source {
        "dx source build of"
    } else {
        "output base of removed"
    };
    format!(
        "kept {owner} {} ({}): {}",
        base.workspace.display(),
        base.reason,
        base.dir.display()
    )
}

fn prune(
    invocation: &Invocation,
    workspace: &Path,
    host: &dyn Host,
    out: &mut dyn Write,
) -> Result<i32, Failed> {
    let pool = open_pool(workspace)?;
    let pruned = ops::prune(
        &pool,
        host,
        invocation.applies(),
        invocation.bases,
        invocation.download_age,
    )?;
    Ok(prune_output(out, invocation, &pruned)?)
}

fn prune_events(pruned: &ops::Pruned) -> Vec<serde_json::Value> {
    let plan = &pruned.plan;
    let kept = &pruned.kept;
    let skipped_slots = &pruned.skipped_slots;
    let skipped_bases = &pruned.skipped_bases;
    let skipped_caches = &pruned.skipped_caches;
    let mut events = Vec::new();
    for slot in &plan.releases {
        let mut event = simple_event("prune", Some(slot.slot), &slot.path, None, "release");
        set_field(&mut event, "disk_bytes", slot.bytes);
        events.push(event);
    }
    for slot in &plan.slots {
        let mut event = simple_event("prune", Some(slot.slot), &slot.path, None, "free");
        set_field(&mut event, "disk_bytes", slot.bytes);
        events.push(event);
    }
    for slot in skipped_slots {
        let mut event = simple_event("prune", Some(slot.slot), &slot.path, None, "skipped");
        set_field(&mut event, "reason", slot.reason);
        events.push(event);
    }
    for external in &plan.externals {
        let mut event = simple_event(
            "prune",
            None,
            &external.path,
            external.branch.clone(),
            "external",
        );
        set_field(&mut event, "disk_bytes", external.bytes);
        events.push(event);
    }
    for item in plan.kept_externals.iter().chain(kept) {
        let mut event = simple_event("prune", None, &item.path, item.branch.clone(), "kept");
        set_field(&mut event, "reason", item.reason);
        events.push(event);
    }
    for base in &plan.kept_bases {
        let mut event = simple_event("prune_base", None, &base.dir, None, "kept");
        set_field(&mut event, "reason", base.reason);
        events.push(event);
    }
    for base in skipped_bases {
        let mut event = simple_event("prune_base", base.owner.slot(), &base.dir, None, "skipped");
        set_field(&mut event, "reason", base.reason);
        events.push(event);
    }
    for base in &plan.bases {
        let state = if matches!(base.owner, ops::BaseOwner::Slot(_)) {
            "free"
        } else if matches!(base.owner, ops::BaseOwner::Config(_)) {
            "config"
        } else if base.owner == ops::BaseOwner::Install {
            "unused"
        } else if base.owner == ops::BaseOwner::Bazel {
            "unpinned"
        } else if base.owner == ops::BaseOwner::Source {
            "source"
        } else {
            "orphaned"
        };
        let mut event = simple_event("prune_base", base.owner.slot(), &base.dir, None, state);
        set_field(&mut event, "disk_bytes", base.bytes);
        events.push(event);
    }
    for cache in skipped_caches {
        let mut event = simple_event(
            "prune_cache",
            Some(cache.slot),
            &cache.path,
            None,
            "skipped",
        );
        set_field(&mut event, "reason", cache.reason);
        events.push(event);
    }
    for cache in &plan.caches {
        let mut event = simple_event("prune_cache", Some(cache.slot), &cache.path, None, "free");
        set_field(&mut event, "disk_bytes", cache.bytes);
        events.push(event);
    }
    for downloads in &plan.downloads {
        let mut event = simple_event("prune_downloads", None, &downloads.cache, None, "stale");
        set_field(&mut event, "disk_bytes", downloads.bytes);
        set_field(&mut event, "entries", downloads.entries.len());
        events.push(event);
    }
    events
}

fn prune_output(
    out: &mut dyn Write,
    invocation: &Invocation,
    pruned: &ops::Pruned,
) -> Result<i32, i32> {
    let apply = invocation.applies();
    let plan = &pruned.plan;
    let kept = &pruned.kept;
    let skipped_slots = &pruned.skipped_slots;
    let skipped_bases = &pruned.skipped_bases;
    let skipped_caches = &pruned.skipped_caches;
    start(out, invocation, if apply { "default" } else { "check" })?;
    if invocation.output == OutputMode::Json {
        for event in prune_events(pruned) {
            emit_event(out, &event)?;
        }
        return Ok(prune_exit(apply, plan));
    }
    if quiet_text(invocation) {
        return Ok(prune_exit(apply, plan));
    }
    for base in &plan.kept_bases {
        write_line(out, &kept_base_line(base))?;
    }
    for item in &plan.kept_externals {
        write_line(out, &kept_external_line(item))?;
    }
    if plan.is_empty()
        && kept.is_empty()
        && skipped_slots.is_empty()
        && skipped_bases.is_empty()
        && skipped_caches.is_empty()
    {
        write_line(out, "dx worktree: nothing to prune")?;
    } else {
        for line in skipped_lines(skipped_slots, skipped_bases, skipped_caches) {
            write_line(out, &line)?;
        }
        for item in kept {
            write_line(out, &kept_external_line(item))?;
        }
        for line in prune_lines(plan) {
            write_line(out, &line)?;
        }
        write_line(
            out,
            &if apply {
                format!("dx worktree: pruned {}", size(plan.bytes()))
            } else {
                format!(
                    "dx worktree: {} to reclaim; run `dx worktree prune --apply`",
                    size(plan.bytes())
                )
            },
        )?;
    }
    Ok(prune_exit(apply, plan))
}

fn kept_external_line(item: &ops::PruneKept) -> String {
    format!(
        "kept external worktree {} ({}): {}",
        item.branch.as_deref().unwrap_or("(detached)"),
        item.reason,
        item.path.display()
    )
}

fn prune_exit(apply: bool, plan: &PrunePlan) -> i32 {
    i32::from(!(apply || plan.is_empty()))
}

fn read_stdin() -> String {
    io::read_to_string(io::stdin()).unwrap_or_default()
}

#[must_use]
#[inline]
pub fn hook_kind<S>(args: &[S]) -> Option<(Kind, Vec<String>)>
where
    S: AsRef<OsStr>,
{
    let (Some(command), Some(sub), Some(word)) = (args.first(), args.get(1), args.get(2)) else {
        return None;
    };
    let rest = args.get(3..).unwrap_or_default();
    if command.as_ref() != "worktree" || sub.as_ref() != "hook" {
        return None;
    }
    let kind = word.as_ref().to_str().and_then(Kind::from_word)?;
    match rest.split_first() {
        None => Some((kind, Vec::new())),
        Some((dashes, tail)) if kind == Kind::Bazel && dashes.as_ref() == "--" => {
            let owned = tail
                .iter()
                .map(|arg| arg.as_ref().to_string_lossy().into_owned())
                .collect();
            Some((kind, owned))
        }
        Some(_) => None,
    }
}

#[inline]
pub fn run_worktree_hook(
    kind: Kind,
    bazel_args: &[String],
    workspace: &Path,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> i32 {
    if kind == Kind::Bazel {
        return bazel_hook(workspace, bazel_args, err);
    }
    let stdin = read_stdin();
    if kind == Kind::Guard {
        return guard_hook(&stdin, &Who::from_env(&env_var), out, err);
    }
    rc::configure_real(workspace);
    let who = Who::from_env(&env_var);
    run_hook(kind, &stdin, workspace, &SYSTEM, &who, out, err)
}

fn bazel_hook(dir: &Path, bazel_args: &[String], err: &mut dyn Write) -> i32 {
    if let Some(reason) = bazel::refusal(dir, bazel_args) {
        dx_output::write_stderr(err, format_args!("dx: refused: {reason}\n"));
        return bazel::REFUSED_EXIT;
    }
    if matches!(bazel::command(bazel_args), None | Some("shutdown")) {
        return 0;
    }
    let Ok(workspace) = dx_process::discover_real(dir, None) else {
        return 0;
    };
    let set = admit::env_setting(&env_var, dx_process::is_ci());
    let setting = slots::effective_setting(set, &workspace);
    match admit::admit_here(&workspace, setting, &env_var, err) {
        Ok(()) => 0,
        Err(signo) => dx_process::interrupted_code(signo),
    }
}

fn warn_lines(err: &mut dyn Write, warnings: &[Warning]) {
    for warning in warnings {
        dx_output::write_stderr(err, format_args!("dx worktree: {}\n", warning.message));
    }
}

fn create_output(out: &mut dyn Write, err: &mut dyn Write, added: &Added) -> i32 {
    warn_lines(err, &added.warnings);
    match write_line(out, &added.path.to_string_lossy()) {
        Ok(()) => 0,
        Err(exit) => exit,
    }
}

fn remove_output(err: &mut dyn Write, released: Option<&Released>) -> i32 {
    if let Some(slot) = released {
        warn_lines(err, &slot.warnings);
    }
    0
}

fn run_hook(
    kind: Kind,
    stdin: &str,
    workspace: &Path,
    host: &dyn Host,
    who: &Who,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> i32 {
    if kind == Kind::Guard {
        guard_hook(stdin, who, out, err)
    } else if kind == Kind::Create {
        pool_hook(kind, stdin, workspace, err, |pool, input, sink| {
            hook::create(pool, host, who, input).map(|added| create_output(out, sink, &added))
        })
    } else if kind == Kind::Stop {
        pool_hook(kind, stdin, workspace, err, |pool, input, _| {
            hook::stop(pool, host, who, input).map(|_| 0i32)
        })
    } else if kind == Kind::Remove {
        pool_hook(kind, stdin, workspace, err, |pool, input, sink| {
            hook::remove(pool, host, who, input)
                .map(|released| remove_output(sink, released.as_ref()))
        })
    } else {
        bazel_hook(workspace, &[], err)
    }
}

fn guard_hook(stdin: &str, who: &Who, out: &mut dyn Write, err: &mut dyn Write) -> i32 {
    let input = match hook::parse(stdin) {
        Ok(input) => input,
        Err(error) => {
            dx_output::write_stderr(
                err,
                format_args!("dx worktree: hook guard: {error}; command not checked\n"),
            );
            return 0;
        }
    };
    let verdict = hook::guard(&input, who, &lease_for_dir);
    if let hook::Guard::Block(line) = verdict {
        dx_output::write_stderr(err, format_args!("{line}\n"));
        dx_process::pre_exec_code()
    } else if let hook::Guard::Rewrite(output) = verdict {
        write_line(out, &output.to_string()).map_or_else(|exit| exit, |()| 0i32)
    } else {
        0
    }
}

fn pool_hook(
    kind: Kind,
    stdin: &str,
    workspace: &Path,
    err: &mut dyn Write,
    op: impl FnOnce(&Pool, &serde_json::Value, &mut dyn Write) -> Result<i32, WorktreeError>,
) -> i32 {
    let input = match hook::parse(stdin) {
        Ok(input) => input,
        Err(error) => return hook_error(err, &error),
    };
    if hook::ignored(kind, &input) {
        return 0;
    }
    let dir = hook::cwd(&input).unwrap_or_else(|| workspace.to_path_buf());
    match open_pool(&dir).and_then(|pool| op(&pool, &input, &mut *err)) {
        Ok(code) => code,
        Err(error) if kind != Kind::Create && hook::bypass(&input) => {
            dx_output::write_stderr(
                err,
                format_args!(
                    "dx worktree: warning: {error}
"
                ),
            );
            0
        }
        Err(error) => hook_error(err, &error),
    }
}

fn hook_error(err: &mut dyn Write, error: &WorktreeError) -> i32 {
    dx_output::write_stderr(err, format_args!("dx worktree: {error}\n"));
    dx_process::operational_code()
}

#[cfg(test)]
mod tests {
    use super::*;
    use dx_plan::args;
    use dx_testing::cli;
    use dx_worktree::host::{Download, Server};
    use dx_worktree::ops::State;
    use dx_worktree::setup;
    use std::fs;

    type PruneRow<'a> = (
        &'a str,
        Option<u64>,
        Option<&'a str>,
        Option<u64>,
        Option<&'a str>,
    );

    fn with<T>(mut value: T, init: impl FnOnce(&mut T)) -> T {
        init(&mut value);
        value
    }

    fn built<T>(init: impl FnOnce(&mut T)) -> T
    where
        T: Default,
    {
        with(T::default(), init)
    }

    fn parsed(words: &[&str]) -> Invocation {
        args::parse(&cli::strings(words)).expect("parse")
    }

    fn capacity() -> Capacity {
        Capacity::new(
            Some(40 << 30i32),
            Some(12 << 30i32),
            Some(30 << 30i32),
            vec![Server::new(
                9,
                1024,
                Some(PathBuf::from("/path")),
                None,
                None,
            )],
        )
    }

    fn listing(disk: Option<u64>) -> Listing {
        Listing::new(
            capacity(),
            disk,
            None,
            vec![built(|item1: &mut Row| {
                item1.slot = Some(1);
                item1.path = PathBuf::from("/path");
                item1.branch = Some("b".to_owned());
                item1.holder = None;
                item1.state = State::Free;
                item1.reason = None;
                item1.server = false;
                item1.busy = false;
                item1.disk_bytes = disk;
                item1.prunable = false;
            })],
        )
    }

    #[test]
    fn download_age_is_rejected_on_every_subcommand_but_prune() {
        for words in [
            &["worktree", "add", "x", "--download-age=7"][..],
            &["worktree", "list", "--download-age=7"],
        ] {
            assert_eq!(
                misplaced_flag(&parsed(words), words[1]),
                Some("--download-age"),
                "{words:?}"
            );
        }
        assert_eq!(
            misplaced_flag(&parsed(&["worktree", "prune", "--download-age=7"]), "prune"),
            None
        );
    }

    #[test]
    fn bases_is_rejected_on_every_subcommand_but_prune() {
        for words in [
            &["worktree", "add", "x", "--bases"][..],
            &["worktree", "release", "--bases"],
            &["worktree", "list", "--bases"],
            &["worktree", "path", "x", "--bases"],
        ] {
            assert_eq!(
                misplaced_flag(&parsed(words), words[1]),
                Some("--bases"),
                "{words:?}"
            );
        }
        assert_eq!(
            misplaced_flag(&parsed(&["worktree", "prune", "--bases"]), "prune"),
            None
        );
    }

    #[test]
    fn disk_is_rejected_on_every_subcommand_but_list() {
        for words in [
            &["worktree", "prune", "--disk"][..],
            &["worktree", "release", "--disk"],
            &["worktree", "path", "x", "--disk"],
            &["worktree", "add", "x", "--disk"],
        ] {
            assert_eq!(
                misplaced_flag(&parsed(words), words[1]),
                Some("--disk"),
                "{words:?}"
            );
        }
        assert_eq!(
            misplaced_flag(&parsed(&["worktree", "list", "--disk"]), "list"),
            None
        );
        assert_eq!(
            misplaced_flag(&parsed(&["worktree", "--disk"]), "list"),
            None
        );
    }

    #[test]
    fn list_json_measures_the_disk_cache_only_with_disk() {
        let measured = |disk: Option<u64>| {
            let mut out = Vec::new();
            let listing = Listing::new(Capacity::default(), disk, disk, Vec::new());
            assert!(list_events(&mut out, &listing).is_ok());
            let text = String::from_utf8(out).expect("utf8");
            serde_json::from_str::<serde_json::Value>(text.lines().last().expect("summary"))
                .expect("json")
        };
        assert!(measured(None).get("disk_cache_bytes").is_none());
        assert_eq!(measured(Some(8192))["disk_cache_bytes"], 8192u64);
    }

    #[test]
    fn list_json_summary_reports_capacity() {
        let mut out = Vec::new();
        assert!(list_events(&mut out, &listing(None)).is_ok());
        let text = String::from_utf8(out).expect("utf8");
        let event: serde_json::Value =
            serde_json::from_str(text.lines().last().expect("summary")).expect("json");
        assert_eq!(event["event"], "summary");
        assert_eq!(event["slots"], 1u64);
        assert_eq!(event["servers"], 1u64);
        assert_eq!(event["servers_rss_bytes"], 1024u64);
        assert_eq!(event["memory_total_bytes"], 30u64 << 30i32);
        assert_eq!(event["memory_available_bytes"], 12u64 << 30i32);
        assert_eq!(event["cache_free_bytes"], 40u64 << 30i32);
        assert_eq!(
            event["server_rss"],
            serde_json::json!([{"pid": 9, "rss_bytes": 1024, "workspace": "/path"}])
        );
    }

    #[test]
    fn list_lines_show_a_dash_and_no_disk_total_without_disk() {
        let lines = list_lines(&listing(None));
        assert_eq!(lines.len(), 2);
        assert!(lines[0].contains("\t-\t/path"), "{}", lines[0]);
        assert_eq!(lines[1], "1 bazel server(s) running, 1.0 KiB resident");
    }

    #[test]
    fn list_lines_show_sizes_and_the_disk_total_with_disk() {
        let lines = list_lines(&listing(Some(8192)));
        assert!(lines[0].contains("\t8.0 KiB\t/path"), "{}", lines[0]);
        assert_eq!(
            lines[1],
            "1 bazel server(s) running, 1.0 KiB resident, 8.0 KiB across slots"
        );
    }

    #[test]
    fn stopped_error_reports_cancelled_with_128_plus_signal() {
        let invocation = parsed(&["worktree", "list", "--disk"]);
        let mut out = Vec::new();
        let mut err = Vec::new();
        let code = fail(&invocation, &mut out, &mut err, &WorktreeError::stopped(15));
        assert_eq!(code, 143i32);
        assert_eq!(
            String::from_utf8(err).expect("utf8"),
            "dx: cancelled: stopped by signal 15\n"
        );
    }

    #[test]
    fn failures_report_the_code_of_the_worktree_error() {
        let invocation = parsed(&["worktree", "list"]);
        for (error, want_code, want_err) in [
            (
                WorktreeError::from(io::Error::other("disk gone")),
                1i32,
                "dx: io_failed: disk gone\n",
            ),
            (
                WorktreeError::usage("not_a_slot", "/tmp/x is not a slot"),
                2i32,
                "dx: not_a_slot: /tmp/x is not a slot\n",
            ),
        ] {
            let mut out = Vec::new();
            let mut err = Vec::new();
            let code = fail(&invocation, &mut out, &mut err, &error);
            assert_eq!(code, want_code);
            assert_eq!(String::from_utf8(err).expect("utf8"), want_err);
        }
    }

    fn added() -> Added {
        Added::new(
            Some("origin/main".to_owned()),
            PathBuf::from("/cache/slots/3"),
            false,
            3,
            vec![Warning::new(
                "fetch_failed",
                "cannot fetch origin, using local refs: offline".to_owned(),
            )],
        )
    }

    fn add_summary() -> SummaryEvent {
        summary(2, &capacity(), None, None)
    }

    fn render(words: &[&str]) -> (String, String) {
        let invocation = parsed(words);
        let mut out = Vec::new();
        let mut err = Vec::new();
        add_output(
            &mut out,
            &mut err,
            &invocation,
            "x",
            &added(),
            &add_summary(),
        )
        .expect("output");
        (
            String::from_utf8(out).expect("utf8"),
            String::from_utf8(err).expect("utf8"),
        )
    }

    #[test]
    fn add_json_emits_a_warning_notice_before_the_slot() {
        let (text, stderr) = render(&["worktree", "add", "x", "--output=json"]);
        assert_eq!(stderr, "");
        let events: Vec<serde_json::Value> = text
            .lines()
            .map(|line| serde_json::from_str(line).expect("json"))
            .collect();
        let kinds: Vec<&str> = events
            .iter()
            .map(|event| event["event"].as_str().expect("event"))
            .collect();
        assert_eq!(
            kinds,
            ["command_started", "notice", "slot", "summary"],
            "{text}"
        );
        assert_eq!(events[1]["severity"], "warning");
        assert_eq!(events[1]["code"], "fetch_failed");
        assert_eq!(
            events[1]["message"],
            "cannot fetch origin, using local refs: offline"
        );
        assert_eq!(events[2]["action"], "add");
        assert_eq!(events[2]["state"], "held");
        assert_eq!(events[2]["base"], "origin/main");
        assert_eq!(events[3]["slots"], 2u64);
        assert_eq!(events[3]["servers"], 1u64);
        assert_eq!(events[3]["servers_rss_bytes"], 1024u64);
        assert_eq!(events[3]["memory_total_bytes"], 30u64 << 30i32);
        assert_eq!(events[3]["memory_available_bytes"], 12u64 << 30i32);
        assert_eq!(events[3]["cache_free_bytes"], 40u64 << 30i32);
        assert_eq!(
            events[3]["server_rss"],
            serde_json::json!([{"pid": 9, "rss_bytes": 1024, "workspace": "/path"}])
        );
    }

    #[test]
    fn add_without_a_new_branch_shows_no_base() {
        let reused = with(added(), |item0: &mut Added| {
            item0.reused = true;
            item0.base = None;
            item0.warnings = Vec::new();
        });
        let mut out = Vec::new();
        let mut err = Vec::new();
        let invocation = parsed(&["worktree", "add", "x"]);
        add_output(
            &mut out,
            &mut err,
            &invocation,
            "x",
            &reused,
            &add_summary(),
        )
        .expect("output");
        assert_eq!(
            String::from_utf8(out).expect("utf8"),
            "dx worktree: x is in slot 3 at /cache/slots/3\n"
        );
        let mut json_out = Vec::new();
        let json_invocation = parsed(&["worktree", "add", "x", "--output=json"]);
        add_output(
            &mut json_out,
            &mut err,
            &json_invocation,
            "x",
            &reused,
            &add_summary(),
        )
        .expect("output");
        let text = String::from_utf8(json_out).expect("utf8");
        let slot: serde_json::Value = text
            .lines()
            .map(|line| serde_json::from_str::<serde_json::Value>(line).expect("json"))
            .find(|event| event["event"] == "slot")
            .expect("slot");
        assert_eq!(slot["event"], "slot");
        assert!(slot.get("base").is_none(), "{text}");
        let mut path_out = Vec::new();
        let path_invocation = parsed(&["worktree", "add", "x", "--path-only"]);
        add_output(
            &mut path_out,
            &mut err,
            &path_invocation,
            "x",
            &reused,
            &add_summary(),
        )
        .expect("output");
        assert_eq!(
            String::from_utf8(path_out).expect("utf8"),
            "/cache/slots/3\n"
        );
        assert_eq!(String::from_utf8(err).expect("utf8"), "");
    }

    #[test]
    fn add_path_only_under_json_prints_only_the_path() {
        let json = parsed(&["worktree", "add", "x", "--path-only", "--output=json"]);
        let invocation = path_only_output(&json);
        let mut out = Vec::new();
        let mut err = Vec::new();
        start(&mut out, &invocation, "default").expect("start");
        add_output(
            &mut out,
            &mut err,
            &invocation,
            "x",
            &added(),
            &add_summary(),
        )
        .expect("output");
        assert_eq!(finish(&mut out, &invocation, 0i32), 0i32);
        assert_eq!(String::from_utf8(out).expect("utf8"), "/cache/slots/3\n");
        assert_eq!(
            String::from_utf8(err).expect("utf8"),
            "dx worktree: cannot fetch origin, using local refs: offline\n\
             dx worktree: started x from origin/main\n"
        );
    }

    #[test]
    fn add_text_prints_the_warning_before_the_slot_line() {
        let (text, stderr) = render(&["worktree", "add", "x"]);
        assert_eq!(stderr, "");
        assert_eq!(
            text,
            "dx worktree: cannot fetch origin, using local refs: offline\n\
             dx worktree: started x from origin/main\n\
             dx worktree: x is in slot 3 at /cache/slots/3\n"
        );
    }

    #[test]
    fn add_path_prints_the_path_and_warns_on_stderr() {
        let (text, stderr) = render(&["worktree", "add", "x", "--path-only"]);
        assert_eq!(text, "/cache/slots/3\n");
        assert_eq!(
            stderr,
            "dx worktree: cannot fetch origin, using local refs: offline\n\
             dx worktree: started x from origin/main\n"
        );
    }

    #[test]
    fn add_path_writes_every_warning_to_stderr_in_order() {
        let invocation = parsed(&["worktree", "add", "x", "--path-only"]);
        let mut added = added();
        added.warnings.push(Warning::new(
            "disk_low",
            "low disk: 1 GiB free; removed 2 output bases; 9 GiB free now".to_owned(),
        ));
        let mut out = Vec::new();
        let mut err = Vec::new();
        add_output(&mut out, &mut err, &invocation, "x", &added, &add_summary()).expect("output");
        assert_eq!(String::from_utf8(out).expect("utf8"), "/cache/slots/3\n");
        assert_eq!(
            String::from_utf8(err).expect("utf8"),
            "dx worktree: cannot fetch origin, using local refs: offline\n\
             dx worktree: low disk: 1 GiB free; removed 2 output bases; 9 GiB free now\n\
             dx worktree: started x from origin/main\n"
        );
    }

    fn render_create(added: &Added) -> (i32, String, String) {
        let mut out = Vec::new();
        let mut err = Vec::new();
        let code = create_output(&mut out, &mut err, added);
        (
            code,
            String::from_utf8(out).expect("utf8"),
            String::from_utf8(err).expect("utf8"),
        )
    }

    #[test]
    fn hook_create_prints_only_the_path_and_warns_on_stderr() {
        let (code, text, stderr) = render_create(&added());
        assert_eq!(code, 0i32);
        assert_eq!(text, "/cache/slots/3\n");
        assert_eq!(
            stderr,
            "dx worktree: cannot fetch origin, using local refs: offline\n"
        );
    }

    fn render_remove(released: Option<&Released>) -> (i32, String) {
        let mut err = Vec::new();
        let code = remove_output(&mut err, released);
        (code, String::from_utf8(err).expect("utf8"))
    }

    #[test]
    fn hook_remove_writes_every_warning_in_order_and_none_without_warnings() {
        let mut released = Released::new(
            false,
            Some("x".to_owned()),
            PathBuf::from("/cache/slots/4"),
            false,
            Some(4),
            vec![
                Warning::new("disk_low", "low disk: 1 GiB free".to_owned()),
                Warning::new("disk_low", "second".to_owned()),
            ],
        );
        let (code, stderr) = render_remove(Some(&released));
        assert_eq!(code, 0i32);
        assert_eq!(
            stderr,
            "dx worktree: low disk: 1 GiB free\ndx worktree: second\n"
        );
        released.warnings.clear();
        assert_eq!(render_remove(Some(&released)), (0i32, String::new()));
        assert_eq!(render_remove(None), (0i32, String::new()));
    }

    #[test]
    fn hook_create_writes_every_warning_in_order_and_none_without_warnings() {
        let mut warned = added();
        warned.warnings.push(Warning::new(
            "disk_low",
            "low disk: 1 GiB free; removed 2 output bases; 9 GiB free now".to_owned(),
        ));
        let (code, text, stderr) = render_create(&warned);
        assert_eq!(code, 0i32);
        assert_eq!(text, "/cache/slots/3\n");
        assert_eq!(
            stderr,
            "dx worktree: cannot fetch origin, using local refs: offline\n\
             dx worktree: low disk: 1 GiB free; removed 2 output bases; 9 GiB free now\n"
        );
        let quiet = with(added(), |item0: &mut Added| {
            item0.warnings = Vec::new();
        });
        let (quiet_code, quiet_out, quiet_err) = render_create(&quiet);
        assert_eq!(quiet_code, 0i32);
        assert_eq!(quiet_out, "/cache/slots/3\n");
        assert_eq!(quiet_err, "");
    }

    #[test]
    fn release_target_joins_a_relative_path_onto_the_run_dir() {
        let target = release_target(
            Some("../slots/4"),
            Path::new("/ws"),
            Path::new("/home/u/proj"),
        );
        assert_eq!(target, PathBuf::from("/home/u/proj/../slots/4"));
    }

    #[test]
    fn a_digit_only_release_path_names_a_slot() {
        assert_eq!(slot_number("28", Path::new("/nonexistent/dx/28")), Some(28));
        assert_eq!(slot_number("x28", Path::new("/nonexistent/dx/x28")), None);
        assert_eq!(slot_number("", Path::new("/nonexistent")), None);
    }

    #[test]
    fn release_28_drives_to_the_slot_path() {
        let slot_path = |slot: u32| PathBuf::from(format!("/cache/slots/{slot}"));
        let target = slot_target(Some("28"), PathBuf::from("/nonexistent/cwd/28"), slot_path);
        assert_eq!(target, PathBuf::from("/cache/slots/28"));
        let kept = slot_target(
            Some("x28"),
            PathBuf::from("/nonexistent/cwd/x28"),
            slot_path,
        );
        assert_eq!(kept, PathBuf::from("/nonexistent/cwd/x28"));
        let none = slot_target(None, PathBuf::from("/ws"), slot_path);
        assert_eq!(none, PathBuf::from("/ws"));
    }

    #[test]
    fn a_digit_only_release_path_that_exists_stays_a_path() {
        let dir = tempfile::tempdir().expect("dir");
        assert_eq!(slot_number("28", dir.path()), None);
    }

    #[test]
    fn release_target_keeps_an_absolute_path() {
        let target = release_target(
            Some("/cache/slots/4"),
            Path::new("/ws"),
            Path::new("/home/u/proj"),
        );
        assert_eq!(target, PathBuf::from("/cache/slots/4"));
    }

    #[test]
    fn release_target_defaults_to_the_workspace() {
        let target = release_target(None, Path::new("/ws"), Path::new("/home/u/proj"));
        assert_eq!(target, PathBuf::from("/ws"));
    }

    #[test]
    fn release_target_reads_relative_paths_from_the_bazel_run_directory() {
        let dir = tempfile::tempdir().expect("tempdir");
        let run_dir =
            dx_process::bazel_run_dir(Some(dir.path().as_os_str()), Path::new("/runfiles"));
        let target = release_target(Some("slots/4"), Path::new("/ws"), &run_dir);
        let base = dir.path().canonicalize().expect("canonical");
        assert_eq!(target, base.join("slots/4"));
        assert!(!target.starts_with("/runfiles"), "{}", target.display());
    }

    fn render_release(words: &[&str]) -> String {
        let invocation = parsed(words);
        let released = Released::new(false, Some("x".to_owned()), PathBuf::from("/cache/slots/4"), false, Some(4), vec![Warning::new("disk_low", "low disk: 5.0 GiB free; removed the output bases of free slot(s) 2; 30.0 GiB free now".to_owned())]);
        let mut out = Vec::new();
        release_output(&mut out, &invocation, &released).expect("output");
        String::from_utf8(out).expect("utf8")
    }

    #[test]
    fn release_pool_of_a_gone_workspace_comes_from_the_marker() {
        let dir = tempfile::tempdir().expect("tempdir");
        let root = fs::canonicalize(dir.path()).expect("canonical");
        let main = root.join("repo");
        fs::create_dir_all(&main).expect("main");
        fs::create_dir_all(root.join("pool/.dx")).expect("dx");
        fs::write(
            root.join("pool/.dx/repo"),
            main.to_string_lossy().as_bytes(),
        )
        .expect("marker");
        let gone = root.join("pool/3");
        let pool = release_pool(&gone, &gone).expect("pool from marker");
        assert_eq!(pool.slot_of(&gone), Some(3));
        fs::remove_file(root.join("pool/.dx/repo")).expect("remove marker");
        let _error = release_pool(&gone, &gone).expect_err("the marker is gone");
    }

    #[test]
    fn release_json_emits_the_disk_low_notice_before_the_release_event() {
        let text = render_release(&["worktree", "release", "--output=json"]);
        let events: Vec<serde_json::Value> = text
            .lines()
            .map(|line| serde_json::from_str(line).expect("json"))
            .collect();
        let kinds: Vec<&str> = events
            .iter()
            .map(|event| event["event"].as_str().expect("event"))
            .collect();
        assert_eq!(kinds, ["command_started", "notice", "slot"], "{text}");
        assert_eq!(events[1]["severity"], "warning");
        assert_eq!(events[1]["code"], "disk_low");
        assert_eq!(events[2]["action"], "release");
        assert_eq!(events[2]["state"], "free");
    }

    #[test]
    fn release_text_prints_the_disk_low_line_before_the_release_line() {
        let text = render_release(&["worktree", "release"]);
        assert_eq!(
            text,
            "dx worktree: low disk: 5.0 GiB free; removed the output bases of free slot(s) 2; 30.0 GiB free now\n\
             dx worktree: released slot 4 at /cache/slots/4\n"
        );
    }

    #[test]
    fn prune_lines_name_free_slot_and_orphaned_output_bases() {
        let plan = built(|item0: &mut PrunePlan| {
            item0.bases = vec![
                ops::PruneBase::new(
                    2048,
                    PathBuf::from("/bazel/aaa"),
                    ops::BaseOwner::Orphan,
                    PathBuf::from("/gone"),
                ),
                ops::PruneBase::new(
                    1024,
                    PathBuf::from("/bazel/bbb"),
                    ops::BaseOwner::Slot(2),
                    PathBuf::from("/cache/slots/2"),
                ),
            ];
        });
        assert_eq!(
            prune_lines(&plan),
            [
                "output base of removed /gone, 2.0 KiB: /bazel/aaa",
                "output base of free slot 2, 1.0 KiB: /bazel/bbb",
            ]
        );
    }

    #[test]
    fn prune_lines_name_unpinned_bazel_versions() {
        let plan = built(|item0: &mut PrunePlan| {
            item0.bases = vec![ops::PruneBase::new(
                1024,
                PathBuf::from("/bazelisk/downloads/sha256/abc"),
                ops::BaseOwner::Bazel,
                PathBuf::from("/bazelisk/downloads/metadata/bazelbuild/bazel-8.1.0-linux-x86_64"),
            )];
        });
        assert_eq!(
            prune_lines(&plan),
            [
                "Bazel bazel-8.1.0-linux-x86_64 named by no checkout, 1.0 KiB: /bazelisk/downloads/sha256/abc"
            ]
        );
        let skipped = [ops::PruneKeptBase::new(
            PathBuf::from("/bazelisk/downloads/sha256/abc"),
            ops::BaseOwner::Bazel,
            "pinned",
            PathBuf::from("/bazelisk/downloads/metadata/bazelbuild/bazel-8.1.0-linux-x86_64"),
        )];
        assert_eq!(
            skipped_lines(&[], &skipped, &[]),
            ["skipped Bazel bazel-8.1.0-linux-x86_64 (pinned): /bazelisk/downloads/sha256/abc"]
        );
    }

    #[test]
    fn stale_configs_print_slot_size_and_skip_reason() {
        let config = PathBuf::from("/bazel/bbb/execroot/_main/bazel-out/k8-fastbuild-ST-1");
        let plan = built(|item0: &mut PrunePlan| {
            item0.bases = vec![ops::PruneBase::new(
                1024,
                config.clone(),
                ops::BaseOwner::Config(2),
                PathBuf::from("/cache/slots/2"),
            )];
        });
        assert_eq!(
            prune_lines(&plan),
            [
                "stale config of slot 2, 1.0 KiB: /bazel/bbb/execroot/_main/bazel-out/k8-fastbuild-ST-1"
            ]
        );
        let skipped = [ops::PruneKeptBase::new(
            config,
            ops::BaseOwner::Config(2),
            "server",
            PathBuf::from("/cache/slots/2"),
        )];
        assert_eq!(
            skipped_lines(&[], &skipped, &[]),
            [
                "skipped stale config of slot 2 (server): /bazel/bbb/execroot/_main/bazel-out/k8-fastbuild-ST-1"
            ]
        );
    }

    #[test]
    fn caches_print_slot_size_and_skip_reason() {
        let plan = built(|item0: &mut PrunePlan| {
            item0.caches = vec![ops::PruneCache::new(
                1024,
                PathBuf::from("/cache/slots/2/.dx/c"),
                2,
            )];
        });
        assert_eq!(
            prune_lines(&plan),
            ["cache of free slot 2, 1.0 KiB: /cache/slots/2/.dx/c"]
        );
        let skipped = [ops::PruneSkippedCache::new(
            PathBuf::from("/cache/slots/2/.dx/c"),
            "held",
            2,
        )];
        assert_eq!(
            skipped_lines(&[], &[], &skipped),
            ["skipped cache of free slot 2 (held): /cache/slots/2/.dx/c"]
        );
    }

    #[test]
    fn skipped_bases_print_slot_and_reason() {
        let skipped = [ops::PruneKeptBase::new(
            PathBuf::from("/bazel/bbb"),
            ops::BaseOwner::Slot(2),
            "server",
            PathBuf::from("/cache/slots/2"),
        )];
        assert_eq!(
            skipped_lines(&[], &skipped, &[]),
            ["skipped output base of free slot 2 (server): /bazel/bbb",]
        );
    }

    #[test]
    fn skipped_slots_and_orphaned_bases_print_reason() {
        let slots = [ops::PruneSkippedSlot::new(
            PathBuf::from("/cache/slots/4"),
            "busy",
            4,
        )];
        let bases = [ops::PruneKeptBase::new(
            PathBuf::from("/bazel/ooo"),
            ops::BaseOwner::Orphan,
            "busy",
            PathBuf::from("/gone"),
        )];
        assert_eq!(
            skipped_lines(&slots, &bases, &[]),
            [
                "skipped slot 4 (busy): /cache/slots/4",
                "skipped output base of removed /gone (busy): /bazel/ooo"
            ]
        );
    }

    fn pruned() -> ops::Pruned {
        ops::Pruned::new(
            vec![ops::PruneKept::new(
                Some("k".to_owned()),
                PathBuf::from("/kept"),
                "server",
            )],
            built(|item1: &mut PrunePlan| {
                item1.slots = vec![ops::PruneSlot::new(
                    100,
                    40,
                    PathBuf::from("/cache/slots/3"),
                    3,
                )];
                item1.caches = Vec::new();
                item1.releases = Vec::new();
                item1.externals = vec![ops::PruneExternal::new(
                    Some("e".to_owned()),
                    200,
                    PathBuf::from("/ext"),
                )];
                item1.bases = vec![
                    ops::PruneBase::new(
                        1024,
                        PathBuf::from("/bazel/bbb"),
                        ops::BaseOwner::Slot(2),
                        PathBuf::from("/cache/slots/2"),
                    ),
                    ops::PruneBase::new(
                        2048,
                        PathBuf::from("/bazel/aaa"),
                        ops::BaseOwner::Orphan,
                        PathBuf::from("/gone"),
                    ),
                ];
                item1.kept_bases = vec![ops::PruneKeptBase::new(
                    PathBuf::from("/bazel/kkk"),
                    ops::BaseOwner::Orphan,
                    "locked",
                    PathBuf::from("/moved"),
                )];
                item1.kept_externals = vec![
                    ops::PruneKept::new(None, PathBuf::from("/agent"), "recent"),
                    ops::PruneKept::new(Some("o".to_owned()), PathBuf::from("/open"), "unmerged"),
                ];
                item1.downloads = vec![ops::PruneDownloads::new(
                    1024,
                    PathBuf::from("/bazel/cache/repos/v1/content_addressable"),
                    ["aaa", "bbb"]
                        .iter()
                        .map(|key| {
                            Download::new(
                                512,
                                PathBuf::from("/bazel/cache/repos/v1/content_addressable"),
                                PathBuf::from(format!(
                                    "/bazel/cache/repos/v1/content_addressable/sha256/{key}"
                                )),
                                0,
                            )
                        })
                        .collect(),
                )];
            }),
            vec![ops::PruneKeptBase::new(
                PathBuf::from("/bazel/sss"),
                ops::BaseOwner::Slot(2),
                "server",
                PathBuf::from("/cache/slots/2"),
            )],
            Vec::new(),
            vec![ops::PruneSkippedSlot::new(
                PathBuf::from("/cache/slots/4"),
                "busy",
                4,
            )],
        )
    }

    #[test]
    fn prune_exit_is_1_only_for_pending_work_without_apply() {
        let full = pruned().plan;
        let empty = PrunePlan::default();
        assert_eq!(prune_exit(false, &full), 1i32);
        assert_eq!(prune_exit(false, &empty), 0i32);
        assert_eq!(prune_exit(true, &full), 0i32);
        assert_eq!(prune_exit(true, &empty), 0i32);
        let only_kept = built(|item0: &mut PrunePlan| {
            item0.kept_bases = full.kept_bases.clone();
            item0.kept_externals = full.kept_externals.clone();
        });
        assert_eq!(prune_exit(false, &only_kept), 0i32);
        let only_downloads = built(|item0: &mut PrunePlan| {
            item0.downloads = full.downloads;
        });
        assert_eq!(prune_exit(false, &only_downloads), 1i32);
        assert_eq!(prune_exit(true, &only_downloads), 0i32);
    }

    #[test]
    fn cache_events_carry_slot_state_and_bytes() {
        let mut pruned = ops::Pruned::default();
        pruned.plan.caches.push(ops::PruneCache::new(
            7,
            PathBuf::from("/cache/slots/2/.dx/c"),
            2,
        ));
        pruned.skipped_caches.push(ops::PruneSkippedCache::new(
            PathBuf::from("/cache/slots/3/.dx/c"),
            "busy",
            3,
        ));
        let events = prune_events(&pruned);
        assert_eq!(events[0]["action"], "prune_cache");
        assert_eq!(events[0]["state"], "skipped");
        assert_eq!(events[0]["reason"], "busy");
        assert_eq!(events[1]["state"], "free");
        assert_eq!(events[1]["disk_bytes"], 7u64);
        assert_eq!(events[1]["slot"], 2u64);
    }

    #[test]
    fn prune_events_carry_action_state_reason_and_disk_bytes() {
        let events = prune_events(&pruned());
        let pairs: Vec<(&str, &str)> = events
            .iter()
            .map(|event| {
                (
                    event["action"].as_str().expect("action"),
                    event["state"].as_str().expect("state"),
                )
            })
            .collect();
        assert_eq!(
            pairs,
            [
                ("prune", "free"),
                ("prune", "skipped"),
                ("prune", "external"),
                ("prune", "kept"),
                ("prune", "kept"),
                ("prune", "kept"),
                ("prune_base", "kept"),
                ("prune_base", "skipped"),
                ("prune_base", "free"),
                ("prune_base", "orphaned"),
                ("prune_downloads", "stale"),
            ]
        );
        assert_eq!(events[10]["entries"], 2u64);
        let expected: [PruneRow<'_>; 11] = [
            ("/cache/slots/3", Some(3), None, Some(100), None),
            ("/cache/slots/4", Some(4), None, None, Some("busy")),
            ("/ext", None, Some("e"), Some(200), None),
            ("/agent", None, None, None, Some("recent")),
            ("/open", None, Some("o"), None, Some("unmerged")),
            ("/kept", None, Some("k"), None, Some("server")),
            ("/bazel/kkk", None, None, None, Some("locked")),
            ("/bazel/sss", Some(2), None, None, Some("server")),
            ("/bazel/bbb", Some(2), None, Some(1024), None),
            ("/bazel/aaa", None, None, Some(2048), None),
            (
                "/bazel/cache/repos/v1/content_addressable",
                None,
                None,
                Some(1024),
                None,
            ),
        ];
        for (event, (path, slot, branch, bytes, reason)) in events.iter().zip(expected) {
            let object = event.as_object().expect("object");
            assert_eq!(event["event"], "slot", "{event}");
            assert_eq!(event["path"], path, "{event}");
            assert_eq!(
                object.get("slot").and_then(serde_json::Value::as_u64),
                slot,
                "{event}"
            );
            assert_eq!(
                object.get("branch").and_then(|value| value.as_str()),
                branch,
                "{event}"
            );
            assert_eq!(
                object.get("disk_bytes").and_then(serde_json::Value::as_u64),
                bytes,
                "{event}"
            );
            assert_eq!(
                object.get("reason").and_then(|value| value.as_str()),
                reason,
                "{event}"
            );
            assert_eq!(object.contains_key("slot"), slot.is_some(), "{event}");
            assert_eq!(object.contains_key("branch"), branch.is_some(), "{event}");
            assert_eq!(
                object.contains_key("disk_bytes"),
                bytes.is_some(),
                "{event}"
            );
            assert_eq!(object.contains_key("reason"), reason.is_some(), "{event}");
        }
    }

    fn run_prune_output(words: &[&str], pruned: &ops::Pruned) -> (i32, String) {
        let mut out = Vec::new();
        let code = prune_output(&mut out, &parsed(words), pruned).expect("written");
        (code, String::from_utf8(out).expect("utf8"))
    }

    #[test]
    fn prune_output_exit_follows_apply_in_text_and_json() {
        let full = pruned();
        for (flags, code) in [
            (&[][..], 1i32),
            (&["--apply"], 0i32),
            (&["--output=json"], 1i32),
            (&["--output=json", "--apply"], 0i32),
        ] {
            let words: Vec<&str> = ["worktree", "prune"].iter().chain(flags).copied().collect();
            assert_eq!(run_prune_output(&words, &full).0, code, "{flags:?}");
        }
        let (code, text) = run_prune_output(&["worktree", "prune"], &full);
        assert_eq!(code, 1i32);
        assert_eq!(
            text,
            "kept output base of removed /moved (locked): /bazel/kkk\n\
             kept external worktree (detached) (recent): /agent\n\
             kept external worktree o (unmerged): /open\n\
             skipped slot 4 (busy): /cache/slots/4\n\
             skipped output base of free slot 2 (server): /bazel/sss\n\
             kept external worktree k (server): /kept\n\
             slot 3 idle 40 days, 100 B: /cache/slots/3\n\
             external worktree e, 200 B: /ext\n\
             output base of free slot 2, 1.0 KiB: /bazel/bbb\n\
             output base of removed /gone, 2.0 KiB: /bazel/aaa\n\
             repository cache downloads unused for 30 days, 2 entries, 1.0 KiB: /bazel/cache/repos/v1/content_addressable\n\
             dx worktree: 4.3 KiB to reclaim; run `dx worktree prune --apply`\n"
        );
        let (applied_code, applied_text) =
            run_prune_output(&["worktree", "prune", "--apply"], &full);
        assert_eq!(applied_code, 0i32);
        assert!(
            applied_text.ends_with("dx worktree: pruned 4.3 KiB\n"),
            "{applied_text}"
        );
        for words in [
            &["worktree", "prune"][..],
            &["worktree", "prune", "--apply"],
        ] {
            let (empty_code, empty_text) = run_prune_output(words, &ops::Pruned::default());
            assert_eq!(empty_code, 0i32, "{words:?}");
            assert_eq!(empty_text, "dx worktree: nothing to prune\n", "{words:?}");
        }
        for (words, mode) in [
            (&["worktree", "prune", "--output=json"][..], "check"),
            (
                &["worktree", "prune", "--output=json", "--apply"],
                "default",
            ),
        ] {
            let (_, json) = run_prune_output(words, &full);
            let lines: Vec<serde_json::Value> = json
                .lines()
                .map(|line| serde_json::from_str(line).expect("json line"))
                .collect();
            assert_eq!(lines[0]["event"], "command_started", "{json}");
            assert_eq!(lines[0]["command"], "worktree", "{json}");
            assert_eq!(lines[0]["mode"], mode, "{json}");
            assert_eq!(lines[1..], prune_events(&full)[..], "{json}");
        }
    }

    #[test]
    fn quiet_add_prints_only_the_path() {
        let (out, err) = render(&["worktree", "add", "x", "-q"]);
        assert_eq!(out, "/cache/slots/3\n");
        assert!(err.contains("cannot fetch origin"), "{err}");
    }

    #[test]
    fn quiet_release_prints_nothing() {
        assert_eq!(render_release(&["worktree", "release", "-q"]), "");
    }

    #[test]
    fn quiet_prune_prints_nothing_and_keeps_the_exit_code() {
        let (code, text) = run_prune_output(&["worktree", "prune", "-q"], &pruned());
        assert_eq!(text, "");
        assert_eq!(code, 1i32);
        let (quiet_code, quiet_text) =
            run_prune_output(&["worktree", "prune", "--apply", "-q"], &pruned());
        assert_eq!((quiet_code, quiet_text.as_str()), (0i32, ""));
    }

    #[test]
    fn prune_output_prints_kept_externals_with_nothing_to_prune() {
        let only_kept = built(|item0: &mut ops::Pruned| {
            item0.plan = built(|item1: &mut PrunePlan| {
                item1.kept_externals = pruned().plan.kept_externals;
            });
        });
        for words in [
            &["worktree", "prune"][..],
            &["worktree", "prune", "--apply"],
        ] {
            let (code, text) = run_prune_output(words, &only_kept);
            assert_eq!(code, 0i32, "{words:?}");
            assert_eq!(
                text,
                "kept external worktree (detached) (recent): /agent\n\
                 kept external worktree o (unmerged): /open\n\
                 dx worktree: nothing to prune\n",
                "{words:?}"
            );
        }
    }

    fn who() -> Who {
        Who::from_env(&|name: &str| (name == "CLAUDE_CODE_SESSION_ID").then(|| "s1".to_owned()))
    }

    fn hook(kind: Kind, stdin: &str, workspace: &Path) -> (i32, String, String) {
        let mut out = Vec::new();
        let mut err = Vec::new();
        let code = run_hook(kind, stdin, workspace, &SYSTEM, &who(), &mut out, &mut err);
        (
            code,
            String::from_utf8(out).expect("utf8"),
            String::from_utf8(err).expect("utf8"),
        )
    }

    #[test]
    fn hook_kind_matches_only_the_bare_hook_argv() {
        for kind in Kind::ALL {
            assert_eq!(
                hook_kind(&["worktree", "hook", kind.word()]),
                Some((kind, Vec::new()))
            );
        }
        assert_eq!(
            hook_kind(&["worktree", "hook", "bazel", "--", "clean", "--async"]),
            Some((Kind::Bazel, vec!["clean".to_owned(), "--async".to_owned()]))
        );
        assert_eq!(hook_kind(&["worktree", "hook", "bazel", "clean"]), None);
        assert_eq!(hook_kind(&["worktree", "hook", "guard", "--", "x"]), None);
        assert_eq!(hook_kind(&["worktree", "hook", "bogus"]), None);
        assert_eq!(hook_kind(&["worktree", "hook", "guard", "x"]), None);
        assert_eq!(hook_kind(&["--verbose", "worktree", "hook", "guard"]), None);
        assert_eq!(hook_kind(&["worktree", "add", "x"]), None);
        assert_eq!(hook_kind(&["worktree", "hook"]), None);
    }

    #[test]
    fn every_generated_hook_command_parses_back_to_its_kind() {
        const LAUNCHER: &str = "dx ";
        for file in setup::HOOK_FILES {
            let settings: serde_json::Value =
                serde_json::from_str(&setup::settings_text(file)).expect("settings json");
            let mut kinds: Vec<Kind> = settings["hooks"]
                .as_object()
                .expect("hooks object")
                .values()
                .flat_map(|groups| groups.as_array().into_iter().flatten())
                .flat_map(|group| {
                    group["hooks"]
                        .as_array()
                        .map_or_else(|| vec![group.clone()], Clone::clone)
                })
                .filter_map(|hook| {
                    hook["command"]
                        .as_str()
                        .or_else(|| hook["bash"].as_str())
                        .map(str::to_owned)
                })
                .collect::<Vec<_>>()
                .iter()
                .map(|command| {
                    let argv: Vec<&str> = command
                        .strip_prefix(LAUNCHER)
                        .expect("launcher prefix")
                        .split_whitespace()
                        .collect();
                    hook_kind(&argv)
                        .unwrap_or_else(|| panic!("{command} is not a hook argv"))
                        .0
                })
                .collect();
            kinds.sort_by_key(|kind| kind.word());
            let mut want: Vec<Kind> = file.hooks.iter().map(|item| item.0).collect();
            want.sort_by_key(|kind| kind.word());
            assert_eq!(kinds, want, "{}", file.path);
        }
    }

    #[test]
    fn guard_lets_unreadable_input_through_with_a_note() {
        let dir = tempfile::tempdir().expect("tempdir");
        for stdin in ["", "not json"] {
            let (code, out, err) = hook(Kind::Guard, stdin, dir.path());
            assert_eq!(code, 0i32, "{stdin:?}: {err}");
            assert_eq!(out, "");
            assert!(err.contains("command not checked"), "{err}");
        }
    }

    #[test]
    fn guard_blocks_only_git_worktree_commands() {
        let dir = tempfile::tempdir().expect("tempdir");
        let blocked = r#"{"tool_input":{"command":"git worktree add ../x"}}"#;
        let (code, _, err) = hook(Kind::Guard, blocked, dir.path());
        assert_eq!(code, 2i32, "{err}");
        assert!(!err.is_empty(), "expected non-empty");
        let (ls_code, ls_out, ls_err) = hook(
            Kind::Guard,
            r#"{"tool_input":{"command":"ls"}}"#,
            dir.path(),
        );
        assert_eq!((ls_code, ls_out.as_str(), ls_err.as_str()), (0i32, "", ""));
    }

    #[test]
    fn guard_exits_0_for_git_worktree_commands_in_bypass_mode() {
        let dir = tempfile::tempdir().expect("tempdir");
        for command in [
            "git worktree add ../x",
            "git worktree remove ../x",
            "git worktree prune",
        ] {
            let stdin = serde_json::json!({
                "permission_mode": "bypassPermissions",
                "tool_input": {"command": command},
            })
            .to_string();
            let (code, out, err) = hook(Kind::Guard, &stdin, dir.path());
            assert_eq!(
                (code, out.as_str(), err.as_str()),
                (0i32, "", ""),
                "{command}"
            );
        }
    }

    #[test]
    fn guard_tells_the_agent_about_slots_in_the_main_checkout() {
        let dir = tempfile::tempdir().expect("tempdir");
        fs::create_dir_all(dir.path().join(".git")).expect("git dir");
        let stdin = serde_json::json!({
            "cwd": dir.path(),
            "tool_input": {"command": "git commit -m x"},
        })
        .to_string();
        let (code, out, err) = hook(Kind::Guard, &stdin, dir.path());
        assert_eq!((code, err.as_str()), (0i32, ""), "{out}");
        let output: serde_json::Value = serde_json::from_str(&out).expect("json");
        assert_eq!(
            output,
            serde_json::json!({
                "hookSpecificOutput": {
                    "hookEventName": "PreToolUse",
                    "additionalContext": hook::MAIN_CHECKOUT_TIP,
                }
            })
        );
    }

    #[test]
    fn copilot_pre_tool_use_payload_is_blocked_like_claudes() {
        let dir = tempfile::tempdir().expect("tempdir");
        let payload = r#"{"hook_event_name":"PreToolUse","session_id":"c1","timestamp":"2026-11-05T00:00:00.000Z","cwd":"/r","tool_name":"Bash","tool_input":{"command":"git worktree remove ../x"}}"#;
        let (code, _, err) = hook(Kind::Guard, payload, dir.path());
        assert_eq!(code, 2i32, "{err}");
        assert!(!err.is_empty(), "expected non-empty");
    }

    #[test]
    fn gemini_and_cursor_hooks_exit_with_the_codes_they_read() {
        let dir = tempfile::tempdir().expect("tempdir");
        let gemini = r#"{"session_id":"m1","hook_event_name":"BeforeTool","tool_name":"run_shell_command","tool_input":{"command":"git worktree add ../x"}}"#;
        let (code, out, err) = hook(Kind::Guard, gemini, dir.path());
        assert_eq!((code, out.as_str()), (2i32, ""), "{err}");
        assert!(err.contains("dx worktree add"), "{err}");
        let cursor = r#"{"conversation_id":"k1","cursor_version":"2.0","hook_event_name":"subagentStop","subagent_type":"explore","status":"completed"}"#;
        let (stop_code, stop_out, stop_err) = hook(Kind::Stop, cursor, dir.path());
        assert_eq!(
            (stop_code, stop_out.as_str(), stop_err.as_str()),
            (0i32, "", "")
        );
    }

    #[test]
    fn stop_and_remove_hooks_warn_instead_of_failing_in_bypass_mode() {
        let dir = tempfile::tempdir().expect("tempdir");
        for (kind, mode, code) in [
            (Kind::Remove, "default", 1i32),
            (Kind::Remove, "bypassPermissions", 0i32),
            (Kind::Stop, "default", 1i32),
            (Kind::Stop, "bypassPermissions", 0i32),
        ] {
            let stdin =
                serde_json::json!({ "permission_mode": mode, "cwd": dir.path() }).to_string();
            let (got, out, err) = hook(kind, &stdin, dir.path());
            assert_eq!(got, code, "{kind:?} {mode}: {err}");
            assert_eq!(out, "", "{kind:?} {mode}");
            assert!(err.starts_with("dx worktree: "), "{err}");
        }
    }

    #[test]
    fn pool_hooks_fail_with_exit_1() {
        let dir = tempfile::tempdir().expect("tempdir");
        let named = serde_json::json!({ "name": "x", "cwd": dir.path() }).to_string();
        for (kind, stdin) in [
            (Kind::Create, ""),
            (Kind::Create, "not json"),
            (Kind::Create, named.as_str()),
            (Kind::Remove, "{}"),
            (Kind::Remove, ""),
            (Kind::Stop, "{}"),
            (Kind::Stop, ""),
        ] {
            let (code, out, err) = hook(kind, stdin, dir.path());
            assert_eq!(code, 1i32, "{kind:?} {stdin:?}: {err}");
            assert_eq!(out, "", "{kind:?} {stdin:?}");
            assert!(err.starts_with("dx worktree: "), "{err}");
            if matches!(stdin, "" | "not json") {
                assert!(err.contains("on stdin"), "{err}");
            }
        }
    }

    #[test]
    fn hook_names_list_every_kind() {
        assert_eq!(Kind::names(), "create, remove, stop, guard, bazel");
        for kind in Kind::ALL {
            assert_eq!(Kind::from_word(kind.word()), Some(kind));
        }
        assert_eq!(Kind::from_word("Guard"), None);
    }
}
