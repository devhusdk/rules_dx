use std::collections::HashSet;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read as _, Write as _};
use std::path::Path;
use zip::ZipArchive;

const PREFIX: &str = "META-INF/semanticdb/";

#[derive(Debug, Clone, Copy)]
pub(crate) struct Limits {
    pub(crate) entries: usize,
    pub(crate) entry_bytes: u64,
    pub(crate) total_bytes: u64,
}

impl Limits {
    pub(crate) const DEFAULT: Self = Self {
        entries: 4096,
        entry_bytes: 512 << 20,
        total_bytes: 1 << 30,
    };
}

pub(crate) fn extract(jar: &Path, into: &Path, limits: Limits) -> Result<(), String> {
    let file = File::open(jar).map_err(|err| format!("open {}: {err}", jar.display()))?;
    let mut zip = ZipArchive::new(file).map_err(|err| format!("zip: {err}"))?;
    fs::create_dir_all(into).map_err(|err| format!("create {}: {err}", into.display()))?;
    let mut entries = 0usize;
    let mut total = 0u64;
    let mut seen = HashSet::new();
    for index in 0..zip.len() {
        let mut entry = zip.by_index(index).map_err(|err| format!("zip: {err}"))?;
        let raw = entry
            .name()
            .map_err(|err| format!("zip: {err}"))?
            .into_owned();
        if !raw.starts_with(PREFIX) {
            continue;
        }
        if entries >= limits.entries {
            return Err(format!("archive has more than {} entries", limits.entries));
        }
        entries = entries.saturating_add(1);
        let dir = entry.is_dir();
        let name = match raw.strip_suffix('/') {
            Some(trimmed) if dir => trimmed,
            _ => raw.as_str(),
        };
        if let Some(reason) = name_error(name) {
            return Err(reason);
        }
        if !seen.insert(name.to_lowercase()) {
            return Err(format!("archive has duplicate member {name:?}"));
        }
        let path = into.join(name);
        if dir {
            fs::create_dir_all(&path).map_err(|err| format!("create {name:?}: {err}"))?;
        } else if entry.is_file() && !entry.is_symlink() {
            let what = |err: io::Error| format!("write {name:?}: {err}");
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent).map_err(what)?;
            }
            let mut out = OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&path)
                .map_err(what)?;
            let cap = limits
                .entry_bytes
                .min(limits.total_bytes.saturating_sub(total));
            let written =
                io::copy(&mut (&mut entry).take(cap.saturating_add(1)), &mut out).map_err(what)?;
            if written > cap {
                return Err(format!(
                    "archive member {name:?} exceeds the extraction size cap"
                ));
            }
            out.flush().map_err(what)?;
            total = total.saturating_add(written);
        } else {
            return Err(format!(
                "archive member {name:?} is not a regular file, directory or symlink"
            ));
        }
    }
    Ok(())
}

fn name_error(name: &str) -> Option<String> {
    if name.contains('\0') {
        return Some(format!("archive member name {name:?} contains NUL"));
    }
    if name.starts_with('/') {
        return Some(format!("archive member name {name:?} must be relative"));
    }
    if name.contains('\\') {
        return Some(format!(
            "archive member name {name:?} must use '/' separators"
        ));
    }
    if name.contains(':') {
        return Some(format!("archive member name {name:?} must not contain ':'"));
    }
    for segment in name.split('/') {
        if segment.is_empty() {
            return Some(format!(
                "archive member name {name:?} must not contain empty segments"
            ));
        }
        if segment == "." || segment == ".." {
            return Some(format!(
                "archive member name {name:?} must not contain '.' or '..'"
            ));
        }
        if segment.ends_with(['.', ' ']) {
            return Some(format!(
                "archive member name {name:?} must not end a segment with '.' or ' '"
            ));
        }
        if is_device_name(segment) {
            return Some(format!(
                "archive member name {name:?} uses a Windows device name"
            ));
        }
    }
    None
}

fn is_device_name(segment: &str) -> bool {
    let stem = segment
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end_matches(' ')
        .to_ascii_uppercase();
    let numbered = stem
        .strip_prefix("COM")
        .or_else(|| stem.strip_prefix("LPT"));
    matches!(
        stem.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) || matches!(numbered, Some(digits) if digits.len() == 1 && digits.bytes().all(|byte| byte.is_ascii_digit()))
}
