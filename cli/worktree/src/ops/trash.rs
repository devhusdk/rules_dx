use core::sync::atomic::{AtomicU64, Ordering};
use dx_path::state;
use std::fs;
use std::path::{Path, PathBuf};
use std::process;

use crate::host::Host;
use crate::pool::Pool;

const TRASH_DIR: &str = "trash";

static TAKEN: AtomicU64 = AtomicU64::new(0);

pub(super) struct Trash {
    dir: PathBuf,
}

impl Trash {
    pub(super) fn of(pool: &Pool) -> Self {
        Self {
            dir: state::dx_dir(&pool.base).join(TRASH_DIR),
        }
    }

    pub(super) fn take(&self, host: &dyn Host, path: &Path) -> bool {
        let entry = format!(
            "{}.{}",
            process::id(),
            TAKEN.fetch_add(1, Ordering::Relaxed)
        );
        fs::create_dir_all(&self.dir).is_ok() && host.move_tree(path, &self.dir.join(entry)).is_ok()
    }

    pub(super) fn empty(&self, host: &dyn Host) {
        let Ok(entries) = fs::read_dir(&self.dir) else {
            return;
        };
        for entry in entries.flatten() {
            let _removed = host.remove_tree(&entry.path());
        }
    }
}
