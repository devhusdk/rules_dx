#![deny(clippy::indexing_slicing, clippy::string_slice)]

extern crate alloc;

pub mod inventory;
pub mod runtimes;
mod tool;

use core::fmt;
use core::fmt::Write as _;
use dx_error::stdio::counted;
use std::path::{Path, PathBuf};

use dx_atomic_fs::path_io::{self, PathIoError};
use dx_error::DxError;

pub use dx_audit::notice_manifest::{
    NoticeEntry, notice_text_path_error, notice_text_sha256, parse_notice_manifest,
    render_notice_manifest,
};
pub use tool::notice_tool_run;

#[must_use]
#[inline]
pub fn bin_usage(prog: &str, usage: &str) -> i32 {
    eprintln!("usage: {prog} {usage}");
    1
}

#[inline]
pub fn bin_cannot_write(prog: &str, target: &Path, error: impl fmt::Display) -> i32 {
    eprintln!("{prog}: cannot write {}: {error}", target.display());
    1
}

#[inline]
pub fn bin_error(diagnostic: impl fmt::Display) -> i32 {
    eprintln!("{diagnostic}");
    1
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NoticeTextError {
    BodyDigest {
        entry: Box<NoticeEntry>,
        got: String,
    },
    EmptyBody {
        entry: Box<NoticeEntry>,
    },
    MissingHeader {
        header: String,
    },
    NoEntries,
    NoRoot,
    NoText {
        entry: Box<NoticeEntry>,
    },
    Outside,
    RepeatedHeader {
        header: String,
    },
}

impl fmt::Display for NoticeTextError {
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoEntries => {
                f.write_str("notice manifest lists no packages; refusing empty NOTICE")
            }
            Self::NoRoot => f.write_str("NOTICE missing 'NOTICE for <root>' header"),
            Self::NoText { entry } => write!(
                f,
                "missing-notice-text: {}@{} ({}) ships no LICENSE*/NOTICE* words; record the words in the audited inventory before bundling",
                entry.package, entry.version, entry.license
            ),
            Self::RepeatedHeader { header } => write!(
                f,
                "NOTICE repeats entry header '{header}' (fail closed before install)"
            ),
            Self::MissingHeader { header } => write!(
                f,
                "NOTICE missing entry header '{header}' (fail closed before install)"
            ),
            Self::EmptyBody { entry } => write!(
                f,
                "NOTICE missing words for {}@{} ({}): entry body is empty",
                entry.package, entry.version, entry.license
            ),
            Self::BodyDigest { entry, got } => write!(
                f,
                "NOTICE missing words for {}@{} ({}): body sha256 {got}, manifest records {}",
                entry.package, entry.version, entry.license, entry.text_sha256
            ),
            Self::Outside => f.write_str("NOTICE has content outside the audited entries"),
        }
    }
}

impl core::error::Error for NoticeTextError {}

#[derive(Debug)]
pub enum NoticeError {
    Ambiguous {
        entry: Box<NoticeEntry>,
        paths: Vec<PathBuf>,
    },
    Digest {
        entry: Box<NoticeEntry>,
        got: String,
    },
    EmptyText {
        path: PathBuf,
    },
    Io(PathIoError),
    Manifest(DxError),
    NoEntries,
    NoMatch {
        entry: Box<NoticeEntry>,
    },
    NoRoot,
    Read(PathIoError),
    Runtimes(runtimes::RuntimesError),
    Text(NoticeTextError),
    TextName {
        path: PathBuf,
    },
}

impl fmt::Display for NoticeError {
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TextName { path } => write!(
                f,
                "notice: text input {} has no UTF-8 basename",
                path.display()
            ),
            Self::Read(source) => write!(f, "notice: {source}"),
            Self::EmptyText { path } => write!(
                f,
                "notice: missing-notice-text: {} is empty",
                path.display()
            ),
            Self::Manifest(source) => write!(f, "{source}"),
            Self::NoEntries => {
                f.write_str("notice: manifest lists no packages; refusing empty NOTICE")
            }
            Self::NoMatch { entry } => write!(
                f,
                "notice: missing-notice-text: {}@{} ({}) names text '{}' with no matching input file (matched by whole path-component suffix)",
                entry.package, entry.version, entry.license, entry.text_path
            ),
            Self::Ambiguous { entry, paths } => {
                let paths: Vec<String> = paths
                    .iter()
                    .map(|path| path.display().to_string())
                    .collect();
                write!(
                    f,
                    "notice: ambiguous-notice-text: {}@{} ({}) [{}] text '{}' matches {} inputs: {}; lengthen the manifest path so it names exactly one input",
                    entry.package,
                    entry.version,
                    entry.license,
                    entry.set,
                    entry.text_path,
                    paths.len(),
                    paths.join(", ")
                )
            }
            Self::Digest { entry, got } => write!(
                f,
                "notice: notice-text-digest: {}@{} ({}) text '{}' sha256 {got}, manifest records {}",
                entry.package, entry.version, entry.license, entry.text_path, entry.text_sha256
            ),
            Self::NoRoot => f.write_str("notice: missing 'NOTICE for <root>' header"),
            Self::Text(source) => write!(f, "notice: {source}"),
            Self::Runtimes(source) => write!(f, "{source}"),
            Self::Io(source) => write!(f, "{source}"),
        }
    }
}

impl core::error::Error for NoticeError {
    #[inline]
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            Self::Read(source) | Self::Io(source) => Some(source),
            Self::Manifest(source) => Some(source),
            Self::Text(source) => Some(source),
            Self::Runtimes(source) => Some(source),
            Self::TextName { .. }
            | Self::EmptyText { .. }
            | Self::NoEntries
            | Self::NoMatch { .. }
            | Self::Ambiguous { .. }
            | Self::Digest { .. }
            | Self::NoRoot => None,
        }
    }
}

impl From<PathIoError> for NoticeError {
    #[inline]
    fn from(source: PathIoError) -> Self {
        Self::Io(source)
    }
}

#[must_use]
#[inline]
pub fn notice_entry_header(entry: &NoticeEntry) -> String {
    format!(
        "=== {} {} ({}) [{}] ===",
        entry.package, entry.version, entry.license, entry.set
    )
}

#[must_use]
#[inline]
pub fn notice_header_count(text: &str, header: &str) -> usize {
    text.lines()
        .filter(|line| line.trim_end_matches('\r') == header)
        .count()
}

#[must_use]
#[inline]
pub fn notice_entry_body<'a>(
    notice_text: &'a str,
    header: &str,
    headers: &[String],
) -> Option<&'a str> {
    let mut offset = 0;
    let mut start = None;
    for line in notice_text.split_inclusive('\n') {
        let bare = line.trim_end_matches('\n').trim_end_matches('\r');
        match start {
            None if bare == header => start = Some(offset + line.len()),
            Some(begin) if headers.iter().any(|known| known == bare) => {
                return notice_text.get(begin..offset);
            }
            _ => {}
        }
        offset += line.len();
    }
    let begin = start?;
    notice_text.get(begin..)
}

#[inline]
pub fn verify_notice_text(
    notice_text: &str,
    entries: &[NoticeEntry],
) -> Result<usize, NoticeTextError> {
    let notice_text = runtimes::strip_section(notice_text);
    if entries.is_empty() {
        return Err(NoticeTextError::NoEntries);
    }
    let first = notice_text.lines().next().unwrap_or("");
    let Some(root) = first.strip_prefix("NOTICE for ") else {
        return Err(NoticeTextError::NoRoot);
    };
    let root = root.trim_end_matches('\r');
    if let Some(entry) = entries.iter().find(|entry| entry.text_path.is_empty()) {
        return Err(NoticeTextError::NoText {
            entry: Box::new(entry.clone()),
        });
    }
    let headers: Vec<String> = entries.iter().map(notice_entry_header).collect();
    for header in &headers {
        if notice_header_count(notice_text, header) > 1 {
            return Err(NoticeTextError::RepeatedHeader {
                header: header.clone(),
            });
        }
        if notice_entry_body(notice_text, header, &headers).is_none() {
            return Err(NoticeTextError::MissingHeader {
                header: header.clone(),
            });
        }
    }
    let mut bodies = Vec::with_capacity(entries.len());
    for (entry, header) in entries.iter().zip(&headers) {
        let body = notice_entry_body(notice_text, header, &headers).ok_or_else(|| {
            NoticeTextError::MissingHeader {
                header: header.clone(),
            }
        })?;
        if body.trim().is_empty() {
            return Err(NoticeTextError::EmptyBody {
                entry: Box::new(entry.clone()),
            });
        }
        let got = dx_digest::sha256_hex(body.as_bytes());
        if got != entry.text_sha256 {
            return Err(NoticeTextError::BodyDigest {
                entry: Box::new(entry.clone()),
                got,
            });
        }
        bodies.push((entry.clone(), body.to_owned()));
    }
    if render_notice(root, &bodies) != notice_text {
        return Err(NoticeTextError::Outside);
    }
    Ok(entries.len())
}

#[must_use]
#[inline]
pub fn render_notice(root: &str, entries: &[(NoticeEntry, String)]) -> String {
    let mut sorted = entries.to_vec();
    sorted.sort_by(|item, right| {
        (
            &item.0.package,
            &item.0.set,
            &item.0.version,
            &item.0.license,
        )
            .cmp(&(
                &right.0.package,
                &right.0.set,
                &right.0.version,
                &right.0.license,
            ))
    });
    let mut out = String::new();
    writeln!(out, "NOTICE for {root}").unwrap_or_default();
    out.push_str(
        "Generated by rules_dx notice_bundle from the audited license inventory; do not edit.\n",
    );
    out.push('\n');
    for (entry, words) in &sorted {
        writeln!(out, "{}", notice_entry_header(entry)).unwrap_or_default();
        let trimmed = words.trim_end_matches('\n');
        out.push_str(trimmed);
        out.push('\n');
    }
    out
}

fn read_texts(text_files: &[PathBuf]) -> Result<Vec<(PathBuf, String)>, NoticeError> {
    let mut texts: Vec<(PathBuf, String)> = Vec::with_capacity(text_files.len());
    for path in text_files {
        let name = path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("")
            .to_owned();
        if name.is_empty() {
            return Err(NoticeError::TextName { path: path.clone() });
        }
        if texts.iter().any(|(seen, _)| seen == path) {
            continue;
        }
        let words = path_io::read_to_string(path).map_err(NoticeError::Read)?;
        if words.trim().is_empty() {
            return Err(NoticeError::EmptyText { path: path.clone() });
        }
        texts.push((path.clone(), words));
    }
    texts.sort_by(|item, right| item.0.cmp(&right.0));
    Ok(texts)
}

#[inline]
pub fn notice_text_matches<'a, T>(
    text_path: &str,
    inputs: &'a [(PathBuf, T)],
) -> Vec<&'a (PathBuf, T)> {
    let wanted = Path::new(text_path);
    let mut found: Vec<_> = inputs
        .iter()
        .filter(|(path, _)| path.ends_with(wanted))
        .collect();
    found.sort_by(|item, right| item.0.cmp(&right.0));
    found
}

#[inline]
pub fn join_notice_entries(
    manifest_text: &str,
    text_files: &[PathBuf],
) -> Result<Vec<(NoticeEntry, String)>, NoticeError> {
    let entries = parse_notice_manifest(manifest_text).map_err(NoticeError::Manifest)?;
    if entries.is_empty() {
        return Err(NoticeError::NoEntries);
    }
    let texts = read_texts(text_files)?;
    let mut joined = Vec::with_capacity(entries.len());
    for entry in entries {
        if entry.text_path.is_empty() {
            return Err(NoticeError::Text(NoticeTextError::NoText {
                entry: Box::new(entry),
            }));
        }
        let found = notice_text_matches(&entry.text_path, &texts);
        let words = match found.as_slice() {
            [] => {
                return Err(NoticeError::NoMatch {
                    entry: Box::new(entry),
                });
            }
            [(_, words)] => words.clone(),
            many => {
                let paths = many.iter().map(|(path, _)| path.clone()).collect();
                return Err(NoticeError::Ambiguous {
                    entry: Box::new(entry),
                    paths,
                });
            }
        };
        let got = notice_text_sha256(&words);
        if got != entry.text_sha256 {
            return Err(NoticeError::Digest {
                entry: Box::new(entry),
                got,
            });
        }
        joined.push((entry, words));
    }
    Ok(joined)
}

#[inline]
pub fn write_notice(
    manifest: &Path,
    dst: &Path,
    root: &str,
    text_files: &[PathBuf],
    runtimes: Option<&Path>,
) -> Result<(), NoticeError> {
    let manifest_text = path_io::read_to_string(manifest)?;
    let joined = join_notice_entries(&manifest_text, text_files)?;
    let mut notice = render_notice(root, &joined);
    if let Some(path) = runtimes {
        let records = runtimes::read_records(path).map_err(NoticeError::Runtimes)?;
        notice.push_str(&runtimes::render_section(&records));
    }
    path_io::write_scratch(dst, notice.as_bytes())?;
    Ok(())
}

#[inline]
pub fn notice_verify_files(
    notice: &Path,
    manifest: &Path,
    text_files: &[PathBuf],
) -> Result<String, NoticeError> {
    let notice_text = path_io::read_to_string(notice)?;
    let manifest_text = path_io::read_to_string(manifest)?;
    let entries = parse_notice_manifest(&manifest_text).map_err(NoticeError::Manifest)?;
    if entries.is_empty() {
        return Err(NoticeError::NoEntries);
    }
    if !notice_text.starts_with("NOTICE for ") {
        return Err(NoticeError::NoRoot);
    }
    let _unused = join_notice_entries(&manifest_text, text_files)?;
    let _unused2 = verify_notice_text(&notice_text, &entries).map_err(NoticeError::Text)?;
    Ok(format!(
        "notice OK: {} bundled\n",
        counted(entries.len(), "entry", "entries")
    ))
}

#[cfg(test)]
mod tests;
