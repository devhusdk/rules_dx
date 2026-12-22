#![deny(clippy::indexing_slicing, clippy::string_slice)]

use dx_lock::{
    Archive, Download, Error, HttpFetch, Lock, Package, Resolution, Resolver, Scratch, Spec,
};
use ruzstd::decoding::StreamingDecoder;
use serde_json::json;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::fs;
use std::io;
use std::io::Cursor;
use std::io::Read;
use std::io::Write;
use std::path::Path;

const MEMBER_LIMIT: u64 = 8 << 20i32;

const LIMITS: dx_archive::Limits = dx_archive::Limits {
    max_entries: 1 << 16i32,
    max_entry_bytes: MEMBER_LIMIT,
    max_total_bytes: 64 << 20i32,
};

const XZ_TAR_LIMIT: u64 = 2 * LIMITS.max_total_bytes;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Dependency {
    pub hash: String,
    pub name: String,
    pub url: String,
}

pub struct Zig<'a> {
    download: &'a dyn Download,
    manifest: String,
}

impl fmt::Debug for Zig<'_> {
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Zig")
            .field("manifest", &self.manifest)
            .finish_non_exhaustive()
    }
}

struct Described {
    dependency: Dependency,
    deps: Vec<String>,
    main: String,
    sha256: String,
    strip_prefix: String,
}

impl<'a> Zig<'a> {
    fn describe(
        &self,
        dependency: &Dependency,
        selected: &BTreeMap<String, Dependency>,
    ) -> Result<Described, Error> {
        let name = &dependency.name;
        let failed = |message: String| Error::new(format!("dependency {name}: {message}"));
        let url = &dependency.url;
        let kind = archive_kind(url).ok_or_else(|| {
            failed(format!(
                "{url} is not supported; supported archives are .tar.gz, .tgz, .tar.xz, .tar.zst and .zip"
            ))
        })?;
        let bytes = self
            .download
            .bytes(url)
            .map_err(|error| failed(format!("{url}: {error}")))?;
        let wanted = main_candidates(name)
            .into_iter()
            .chain([self.manifest.clone()])
            .collect::<Vec<_>>();
        let members = read_members(&bytes, kind, &wanted)
            .map_err(|error| failed(format!("{url}: {error}")))?;
        let strip_prefix = dx_archive::top_dir(&members.names)
            .unwrap_or_default()
            .to_owned();
        let path = |file: &str| {
            if strip_prefix.is_empty() {
                file.to_owned()
            } else {
                format!("{strip_prefix}/{file}")
            }
        };
        let main = main_candidates(name)
            .into_iter()
            .find(|candidate| members.names.contains(&path(candidate)))
            .ok_or_else(|| {
                failed(format!(
                    "no root source file; expected one of {}",
                    main_candidates(name).join(", ")
                ))
            })?;
        let deps = match members.files.get(&path(&self.manifest)) {
            Some(zon) => {
                nested_dependencies(&self.manifest, &String::from_utf8_lossy(zon), selected)
                    .map_err(failed)?
            }
            None => Vec::new(),
        };
        Ok(Described {
            dependency: dependency.clone(),
            deps,
            main,
            sha256: dx_digest::sha256_hex(&bytes),
            strip_prefix,
        })
    }

    #[must_use]
    #[inline]
    pub fn new(spec: &Spec, download: &'a dyn Download) -> Self {
        Self {
            download,
            manifest: spec.manifest.first().cloned().unwrap_or_default(),
        }
    }
}

#[derive(Clone, Copy)]
enum Kind {
    TarGz,
    TarXz,
    TarZst,
    Zip,
}

struct Members {
    files: BTreeMap<String, Vec<u8>>,
    names: BTreeSet<String>,
}

impl Members {
    fn add(
        &mut self,
        wanted: &[String],
    ) -> impl FnMut(&str, dx_archive::EntryKind, &mut dyn Read) -> io::Result<()> {
        |name, kind, body| {
            if kind != dx_archive::EntryKind::File {
                return Ok(());
            }
            let is_wanted = wanted.iter().any(|file| {
                name == file || name.split_once('/').is_some_and(|(_, rest)| rest == file)
            });
            if is_wanted {
                let mut bytes = Vec::new();
                let _unused2 = body.read_to_end(&mut bytes)?;
                let _unused3 = self.files.insert(name.to_owned(), bytes);
            }
            let _unused4 = self.names.insert(name.to_owned());
            Ok(())
        }
    }
}

struct CappedTar {
    bytes: Vec<u8>,
    exceeded: bool,
}

impl Write for CappedTar {
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }

    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let total = u64::try_from(self.bytes.len() + buf.len()).unwrap_or(u64::MAX);
        if total > XZ_TAR_LIMIT {
            self.exceeded = true;
            return Err(io::Error::other(format!(
                "xz stream exceeds {XZ_TAR_LIMIT} bytes"
            )));
        }
        self.bytes.extend_from_slice(buf);
        Ok(buf.len())
    }
}

impl Resolver for Zig<'_> {
    #[inline]
    fn resolve(&self, scratch: &Scratch, old: Option<&Lock>) -> Result<Resolution, Error> {
        let text = fs::read_to_string(scratch.set().join(&self.manifest))
            .map_err(|error| Error::new(format!("{}: {error}", self.manifest)))?;
        let selected = parse_dependencies(&text)
            .map_err(|error| Error::new(format!("{}: {error}", self.manifest)))?;
        let mut kept: BTreeMap<&str, &Package> = selected
            .values()
            .filter_map(|dependency| {
                Some((
                    dependency.name.as_str(),
                    old.and_then(|lock| unchanged(lock, dependency))?,
                ))
            })
            .collect();
        loop {
            let stale: Vec<&str> = kept
                .iter()
                .filter(|entry| {
                    entry
                        .1
                        .deps
                        .iter()
                        .any(|dep| !kept.contains_key(dep.as_str()))
                })
                .map(|(name, _)| *name)
                .collect();
            if stale.is_empty() {
                break;
            }
            for name in stale {
                let _unused5 = kept.remove(name);
            }
        }
        let mut packages = Vec::new();
        for dependency in selected.values() {
            if let Some(package) = kept.get(dependency.name.as_str()) {
                packages.push((*package).clone());
                continue;
            }
            let described = self.describe(dependency, &selected)?;
            let mut extra = BTreeMap::new();
            let _unused6 = extra.insert("zig_main".to_owned(), json!(described.main));
            packages.push(Package {
                archives: vec![Archive {
                    kind: String::new(),
                    platform: String::new(),
                    sha256: described.sha256,
                    strip_prefix: described.strip_prefix,
                    urls: vec![described.dependency.url.clone()],
                }],
                deps: described.deps,
                dev: false,
                extra,
                name: described.dependency.name.clone(),
                provides: vec![described.dependency.name.clone()],
                version: described.dependency.hash.clone(),
            });
        }
        Ok(Resolution {
            groups: BTreeMap::new(),
            packages,
        })
    }
}

#[must_use]
#[inline]
pub fn main_candidates(name: &str) -> Vec<String> {
    vec![
        format!("src/{name}.zig"),
        "src/root.zig".to_owned(),
        format!("{name}.zig"),
        "src/main.zig".to_owned(),
        "root.zig".to_owned(),
        "main.zig".to_owned(),
    ]
}

fn strip_comments(text: &str) -> String {
    text.lines()
        .map(|line| {
            let mut quoted = false;
            let mut escaped = false;
            let mut previous = '\0';
            for (at, ch) in line.char_indices() {
                if !quoted && ch == '/' && previous == '/' {
                    return line.get(..at.saturating_sub(1)).unwrap_or(line);
                }
                if escaped {
                    escaped = false;
                } else if quoted && ch == '\\' {
                    escaped = true;
                } else if ch == '"' {
                    quoted = !quoted;
                }
                previous = if quoted { '\0' } else { ch };
            }
            line
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn matching_brace(text: &str, start: usize) -> usize {
    let mut depth = 1i32;
    let mut quoted = false;
    let mut escaped = false;
    let Some(rest) = text.get(start..) else {
        return text.len();
    };
    for (at, ch) in rest.char_indices() {
        if escaped {
            escaped = false;
        } else if quoted && ch == '\\' {
            escaped = true;
        } else if ch == '"' {
            quoted = !quoted;
        } else if !quoted && ch == '{' {
            depth += 1i32;
        } else if !quoted && ch == '}' {
            depth -= 1i32;
            if depth == 0i32 {
                return start + at;
            }
        }
    }
    text.len()
}

fn string_field(body: &str, field: &str) -> String {
    let key = format!(".{field}");
    let mut from = 0;
    while let Some(found) = body.get(from..).and_then(|rest| rest.find(&key)) {
        let after = from + found + key.len();
        from = after;
        let Some(after_eq) = body
            .get(after..)
            .and_then(|rest| rest.trim_start().strip_prefix('='))
        else {
            continue;
        };
        let Some(quoted) = after_eq.trim_start().strip_prefix('"') else {
            return String::new();
        };
        return quoted
            .split_once('"')
            .map_or_else(String::new, |(value, _)| value.to_owned());
    }
    String::new()
}

fn dependency_name(head: &str) -> String {
    let trimmed = head.trim().trim_start_matches('.');
    trimmed
        .strip_prefix("@\"")
        .and_then(|rest| rest.split_once('"').map(|(name, _)| name.to_owned()))
        .unwrap_or_else(|| trimmed.to_owned())
}

#[inline]
pub fn parse_dependencies(text: &str) -> Result<BTreeMap<String, Dependency>, Error> {
    let code = strip_comments(text);
    let mut deps = BTreeMap::new();
    let Some(marker) = code.find(".dependencies") else {
        return Ok(deps);
    };
    let Some(open) = code.get(marker..).and_then(|rest| rest.find(".{")) else {
        return Ok(deps);
    };
    let start = marker + open + 2;
    let block = code
        .get(start..matching_brace(&code, start))
        .ok_or_else(|| Error::new("has an unterminated .dependencies block"))?;
    let mut at = 0;
    while let Some(found) = block.get(at..).and_then(|rest| rest.find("= .{")) {
        let entry = at + found;
        let head = block
            .get(at..entry)
            .ok_or_else(|| Error::new("has a dependency name out of range"))?;
        let name = dependency_name(head.trim().trim_matches(',').trim());
        let body_start = entry + 4;
        let body_end = matching_brace(block, body_start);
        let body = block
            .get(body_start..body_end)
            .ok_or_else(|| Error::new(format!("dependency {name} has an unterminated body")))?;
        at = body_end + 1;
        if body.contains(".path") && !body.contains(".url") {
            continue;
        }
        let url = string_field(body, "url");
        let hash = string_field(body, "hash");
        if url.is_empty() {
            return Err(Error::new(format!("dependency {name} has no .url")));
        }
        if !url.starts_with("https://") {
            return Err(Error::new(format!(
                "dependency {name} uses {url}; only https archive URLs are supported"
            )));
        }
        if hash.is_empty() {
            return Err(Error::new(format!("dependency {name} has no .hash")));
        }
        let _unused1 = deps.insert(name.clone(), Dependency { hash, name, url });
    }
    Ok(deps)
}

fn has_extension(path: &str, extension: &str) -> bool {
    Path::new(path)
        .extension()
        .is_some_and(|found| found == extension)
}

fn archive_kind(url: &str) -> Option<Kind> {
    let path = url.split(['?', '#']).next().unwrap_or(url);
    if path.ends_with(".tar.gz") || has_extension(path, "tgz") {
        Some(Kind::TarGz)
    } else if path.ends_with(".tar.xz") {
        Some(Kind::TarXz)
    } else if path.ends_with(".tar.zst") {
        Some(Kind::TarZst)
    } else if has_extension(path, "zip") {
        Some(Kind::Zip)
    } else {
        None
    }
}

// Why: lzma_rs decodes a whole block before it writes any of it, so CappedTar
// alone stops a bomb only after the bomb is in memory. The headers of the LZMA2
// chunks state how much each one unpacks to.
fn declared_xz_size(bytes: &[u8]) -> u64 {
    let byte = |at: usize| bytes.get(at).copied().unwrap_or(0);
    let size = |at: usize| u16::from_be_bytes([byte(at), byte(at + 1)]);
    let check = match byte(7) {
        1 => 4,
        4 => 8,
        10 => 32,
        _ => 0,
    };
    let mut total = 0;
    let mut at = 12;
    while byte(at) != 0 {
        at += (usize::from(byte(at)) + 1) * 4;
        loop {
            let control = byte(at);
            match control {
                0 => break,
                1 | 2 => {
                    total += u64::from(size(at + 1)) + 1;
                    at += 4 + usize::from(size(at + 1));
                }
                0x80.. => {
                    total += (u64::from(control & 0x1F) << 16i32) + u64::from(size(at + 1)) + 1;
                    at += 6 + usize::from(control >= 0xC0) + usize::from(size(at + 3));
                }
                _ => return total,
            }
        }
        at = (at + 1).next_multiple_of(4) + check;
    }
    total
}

fn read_members(bytes: &[u8], kind: Kind, wanted: &[String]) -> Result<Members, String> {
    let mut members = Members {
        files: BTreeMap::new(),
        names: BTreeSet::new(),
    };
    let cursor = Cursor::new(bytes);
    match kind {
        Kind::TarGz => dx_archive::visit(
            cursor,
            dx_archive::Format::TarGz,
            LIMITS,
            members.add(wanted),
        ),
        Kind::Zip => {
            dx_archive::visit(cursor, dx_archive::Format::Zip, LIMITS, members.add(wanted))
        }
        Kind::TarXz => {
            if declared_xz_size(bytes) > XZ_TAR_LIMIT {
                return Err(format!("xz stream exceeds {XZ_TAR_LIMIT} bytes"));
            }
            let mut tar = CappedTar {
                bytes: Vec::new(),
                exceeded: false,
            };
            lzma_rs::xz_decompress(&mut Cursor::new(bytes), &mut tar).map_err(|error| {
                if tar.exceeded {
                    format!("xz stream exceeds {XZ_TAR_LIMIT} bytes")
                } else {
                    error.to_string()
                }
            })?;
            dx_archive::visit_tar(tar.bytes.as_slice(), LIMITS, members.add(wanted))
        }
        Kind::TarZst => {
            let decoder = StreamingDecoder::new(bytes).map_err(|error| error.to_string())?;
            dx_archive::visit_tar(decoder, LIMITS, members.add(wanted))
        }
    }
    .map_err(|error| error.to_string())?;
    Ok(members)
}

fn nested_dependencies(
    manifest: &str,
    text: &str,
    selected: &BTreeMap<String, Dependency>,
) -> Result<Vec<String>, String> {
    let nested = parse_dependencies(text).map_err(|error| format!("{manifest}: {error}"))?;
    let mut names = Vec::new();
    for (name, dep) in nested {
        match selected.get(&name) {
            None => {
                return Err(format!(
                    "depends on {name}, which the root {manifest} does not list; add it there"
                ));
            }
            Some(root) if root.hash != dep.hash => {
                return Err(format!(
                    "depends on {name} with hash {:?} but the root {manifest} has {:?}",
                    dep.hash, root.hash
                ));
            }
            Some(_) => names.push(name),
        }
    }
    Ok(names)
}

fn unchanged<'l>(old: &'l Lock, dependency: &Dependency) -> Option<&'l Package> {
    old.packages.iter().find(|package| {
        package.name == dependency.name
            && package.version == dependency.hash
            && matches!(package.archives.as_slice(), [archive] if archive.urls == [dependency.url.as_str()])
            && package.extra.contains_key("zig_main")
    })
}

#[inline]
#[must_use]
pub fn run_process(args: &[String]) -> i32 {
    let Some(hub) = dx_families::hub("zig") else {
        return dx_lock::missing_hub("zig");
    };
    let spec = Spec::from(hub);
    dx_lock::run_process(&spec, &Zig::new(&spec, &HttpFetch::new()), args)
}
