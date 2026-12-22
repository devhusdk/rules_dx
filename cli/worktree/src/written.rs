use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::Path;

use dx_path::state;
use dx_tree_digest::digest_table::StatCache;

use super::git;

const COPIES: &str = "dx-copies";

pub(crate) type Copies = BTreeMap<String, String>;

pub(crate) fn copies(checkout: &Path) -> Copies {
    git::admin_dir(checkout)
        .and_then(|admin| fs::read_to_string(admin.join(COPIES)).ok())
        .unwrap_or_default()
        .lines()
        .filter_map(|line| line.split_once("  "))
        .map(|(digest, name)| (name.to_owned(), digest.to_owned()))
        .collect()
}

pub(crate) fn remember(checkout: &Path, names: &[&str]) -> io::Result<()> {
    let Some(admin) = git::admin_dir(checkout).filter(|_| !names.is_empty()) else {
        return Ok(());
    };
    let mut known = copies(checkout);
    for name in names {
        let digest = dx_digest::sha256_file_hex(&checkout.join(name))?;
        let _before = known.insert((*name).to_owned(), digest);
    }
    let text: String = known
        .iter()
        .map(|(name, digest)| dx_digest::sha256sum_line(digest, name))
        .collect();
    dx_atomic_fs::write_scratch(&admin.join(COPIES), text.as_bytes())
}

// Why: a dx from before `.cache/dx` still writes its state to `.dx/local`, where people may keep files too.
pub(crate) fn old_state(checkout: &Path, relative: &str) -> bool {
    let Some(inside) = relative
        .strip_prefix(state::KEPT_DIR)
        .and_then(|rest| rest.strip_prefix('/'))
    else {
        return false;
    };
    let file = checkout.join(relative);
    if !fs::symlink_metadata(&file).is_ok_and(|meta| meta.is_file()) {
        return false;
    }
    let Ok(bytes) = fs::read(&file) else {
        return false;
    };
    match inside {
        state::DX_BUILD => is_build_record(&bytes),
        state::DIGEST_STAT_CACHE | state::INPUT_STAT_CACHE | state::STAMP_STAT_CACHE => {
            StatCache::is_stored_form(&bytes)
        }
        state::QUALITY_SET => checkout
            .parent()
            .is_some_and(|pool| fs::read(pool.join(relative)).is_ok_and(|kept| kept == bytes)),
        _ => inside.split_once('/').is_some_and(|(dir, key)| {
            dir == state::OVERRIDE_STAT_CACHES
                && dx_digest::is_sha256_hex(key)
                && StatCache::is_stored_form(&bytes)
        }),
    }
}

fn is_build_record(bytes: &[u8]) -> bool {
    let Ok(text) = str::from_utf8(bytes) else {
        return false;
    };
    let mut lines = text.split('\n');
    let (Some(key), Some(binary), Some(stamp), None) =
        (lines.next(), lines.next(), lines.next(), lines.next())
    else {
        return false;
    };
    dx_digest::is_sha256_hex(key)
        && Path::new(binary).is_absolute()
        && stamp
            .split([' ', '.'])
            .all(|number| number.parse::<u128>().is_ok())
}
