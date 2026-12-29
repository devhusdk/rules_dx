use dx_error::stdio::counted;
use std::io::Write;
use std::path::Path;

use dx_exec_core::common::{emit_event, set_field};
use dx_output::OutputMode;
use dx_plan::args::Invocation;
use dx_worktree::host::Host;
use dx_worktree::ops::{self, PrunePlan, size};

use crate::event::{simple_event, start, warning_events, write_line};
use crate::invocation::quiet_text;
use crate::{Failed, open_pool};

pub(crate) fn prune_lines(plan: &PrunePlan) -> Vec<String> {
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
        let given_up = slot.reason.map_or_else(String::new, |reason| {
            format!(", with work that `release --force` gave up ({reason})")
        });
        lines.push(format!(
            "slot {} idle {} days, {}{given_up}: {}",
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
            "repository cache downloads unused for {} days, {}, {}: {}",
            downloads.age_days,
            counted(downloads.entries.len(), "entry", "entries"),
            size(downloads.bytes),
            downloads.cache.display()
        ));
    }
    lines
}

pub(crate) fn skipped_lines(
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

pub(crate) fn skipped_download_lines(downloads: &[ops::PruneSkippedDownloads]) -> Vec<String> {
    downloads
        .iter()
        .map(|skipped| {
            format!(
                "skipped repository cache downloads ({}), {}: {}",
                skipped.reason,
                counted(skipped.entries, "entry", "entries"),
                skipped.cache.display()
            )
        })
        .collect()
}

pub(crate) fn bazel_name(metadata: &Path) -> String {
    metadata.file_name().map_or_else(
        || metadata.display().to_string(),
        |name| name.to_string_lossy().into_owned(),
    )
}

pub(crate) fn kept_base_line(base: &ops::PruneKeptBase) -> String {
    if base.owner == ops::BaseOwner::Install {
        return format!(
            "kept install base ({}): {}",
            base.reason,
            base.dir.display()
        );
    }
    if base.owner == ops::BaseOwner::Bazel {
        return format!(
            "kept every Bazel version ({}): {}",
            base.reason,
            base.dir.display()
        );
    }
    if let ops::BaseOwner::Slot(slot) = base.owner {
        return format!(
            "kept output base of free slot {slot} ({}): {}",
            base.reason,
            base.dir.display()
        );
    }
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

pub(crate) fn prune(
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

pub(crate) fn prune_events(pruned: &ops::Pruned) -> Vec<serde_json::Value> {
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
        if let Some(reason) = slot.reason {
            set_field(&mut event, "reason", reason);
        }
        events.push(event);
    }
    for slot in skipped_slots {
        let mut event = simple_event("prune", Some(slot.slot), &slot.path, None, "skipped");
        set_field(&mut event, "reason", slot.reason.as_ref());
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
        set_field(&mut event, "reason", item.reason.as_ref());
        events.push(event);
    }
    for base in &plan.kept_bases {
        let mut event = simple_event("prune_base", base.owner.slot(), &base.dir, None, "kept");
        set_field(&mut event, "reason", base.reason.as_ref());
        events.push(event);
    }
    for base in skipped_bases {
        let mut event = simple_event("prune_base", base.owner.slot(), &base.dir, None, "skipped");
        set_field(&mut event, "reason", base.reason.as_ref());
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
        set_field(&mut event, "reason", cache.reason.as_ref());
        events.push(event);
    }
    for cache in &plan.caches {
        let mut event = simple_event("prune_cache", Some(cache.slot), &cache.path, None, "free");
        set_field(&mut event, "disk_bytes", cache.bytes);
        events.push(event);
    }
    for skipped in &pruned.skipped_downloads {
        let mut event = simple_event("prune_downloads", None, &skipped.cache, None, "skipped");
        set_field(&mut event, "reason", skipped.reason.as_ref());
        set_field(&mut event, "entries", skipped.entries);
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

pub(crate) fn prune_output(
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
    let code = if apply && pruned.delete_failed() {
        dx_error::EXIT_INFRA
    } else {
        prune_exit(apply, plan)
    };
    start(out, invocation, if apply { "default" } else { "check" })?;
    if invocation.output == OutputMode::Json {
        warning_events(out, invocation, &pruned.warnings)?;
        for event in prune_events(pruned) {
            emit_event(out, &event)?;
        }
        return Ok(code);
    }
    if quiet_text(invocation) {
        for line in failure_lines(pruned) {
            write_line(out, &line)?;
        }
        return Ok(code);
    }
    for warning in &pruned.warnings {
        write_line(out, &format!("dx clean: {}", warning.message))?;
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
        && pruned.skipped_downloads.is_empty()
    {
        write_line(out, "dx clean: nothing to prune")?;
    } else {
        for line in skipped_lines(skipped_slots, skipped_bases, skipped_caches) {
            write_line(out, &line)?;
        }
        for line in skipped_download_lines(&pruned.skipped_downloads) {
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
                format!("dx clean: pruned {}", size(plan.bytes()))
            } else {
                format!(
                    "dx clean: {} to reclaim; run `dx clean --disk --apply`",
                    size(plan.bytes())
                )
            },
        )?;
    }
    Ok(code)
}

fn failure_lines(pruned: &ops::Pruned) -> Vec<String> {
    let slots: Vec<_> = pruned
        .skipped_slots
        .iter()
        .filter(|item| ops::is_delete_failure(&item.reason))
        .cloned()
        .collect();
    let bases: Vec<_> = pruned
        .skipped_bases
        .iter()
        .filter(|item| ops::is_delete_failure(&item.reason))
        .cloned()
        .collect();
    let caches: Vec<_> = pruned
        .skipped_caches
        .iter()
        .filter(|item| ops::is_delete_failure(&item.reason))
        .cloned()
        .collect();
    let mut lines = skipped_lines(&slots, &bases, &caches);
    lines.extend(skipped_download_lines(&pruned.skipped_downloads));
    lines.extend(
        pruned
            .kept
            .iter()
            .filter(|item| ops::is_delete_failure(&item.reason))
            .map(kept_external_line),
    );
    lines
}

pub(crate) fn kept_external_line(item: &ops::PruneKept) -> String {
    format!(
        "kept external worktree {} ({}): {}",
        item.branch.as_deref().unwrap_or("(detached)"),
        item.reason,
        item.path.display()
    )
}

pub(crate) fn prune_exit(apply: bool, plan: &PrunePlan) -> i32 {
    i32::from(!(apply || plan.is_empty()))
}
