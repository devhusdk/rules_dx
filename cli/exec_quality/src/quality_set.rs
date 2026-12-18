use std::path::{Path, PathBuf};

use dx_path::state::{quality_set_option, quality_set_path, read_quality_set};
use dx_plan::args::Invocation;
use dx_plan::plan::known_families;
use dx_worktree::pool::Pool;

fn pool_path(workspace: &Path) -> Option<PathBuf> {
    Pool::open_slot(workspace).map(|pool| quality_set_path(&pool.base))
}

fn write_set(file: &Path, families: &str) {
    drop(dx_atomic_fs::write_scratch(
        file,
        format!("{families}\n").as_bytes(),
    ));
}

#[inline]
pub fn carry_remembered(invocation: &mut Invocation, workspace: &Path) {
    let record = quality_set_path(workspace);
    let own = read_quality_set(&record);
    let Some(recorded) = own
        .clone()
        .or_else(|| read_quality_set(&pool_path(workspace)?))
    else {
        return;
    };
    let families = known_families(&recorded).join(",");
    if own.as_deref() != Some(families.as_str()) {
        write_set(&record, &families);
    }
    if families.is_empty() {
        return;
    }
    invocation
        .bazel_options
        .insert(0, quality_set_option(&families));
}

pub(crate) fn remember(workspace: &Path, argv: &[String]) {
    let prefix = quality_set_option("");
    let Some(families) = argv.iter().rev().find_map(|arg| arg.strip_prefix(&prefix)) else {
        return;
    };
    for file in [Some(quality_set_path(workspace)), pool_path(workspace)]
        .into_iter()
        .flatten()
    {
        write_set(&file, families);
    }
}

#[cfg(test)]
#[path = "quality_set_tests.rs"]
mod tests;
