#![deny(clippy::indexing_slicing, clippy::string_slice)]

extern crate alloc;

mod engine;
pub mod env_key;
pub mod launcher;
pub mod oci;
pub mod schema;
pub mod scratch;
mod semanticdb;
mod spawn;
#[cfg(test)]
mod tests;
pub mod wrapper;

use core::cmp::Reverse;
use core::fmt::Write as _;
pub use engine::{ExecError, crash_line};
use engine::{TIMEOUT, execute};
use std::env;
use std::fs;
use std::io::{self, Write as _};
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Os {
    Linux,
    Macos,
    Windows,
}

impl Os {
    pub(crate) const HOST: Self = if cfg!(windows) {
        Self::Windows
    } else if cfg!(target_os = "macos") {
        Self::Macos
    } else {
        Self::Linux
    };

    pub(crate) const fn is_windows(self) -> bool {
        matches!(self, Self::Windows)
    }

    pub(crate) const fn is_unix(self) -> bool {
        !self.is_windows()
    }
}

const USAGE: &str = "usage: quality_exec --plan PLAN.json --capture CAPTURE.json";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Root<'path> {
    name: &'static str,
    path: &'path str,
}

impl<'path> Root<'path> {
    #[inline]
    #[must_use]
    pub const fn execroot(path: &'path str) -> Self {
        Self {
            name: "execroot",
            path,
        }
    }

    #[inline]
    #[must_use]
    pub const fn scratch(path: &'path str) -> Self {
        Self {
            name: "scratch",
            path,
        }
    }

    #[inline]
    #[must_use]
    pub const fn short_tmp(path: &'path str) -> Self {
        Self {
            name: "short_tmp",
            path,
        }
    }

    fn spellings(self) -> Vec<(String, String)> {
        let [raw, json, slashes, fwd] = self.tokens();
        let mut plain = vec![self.path.to_owned()];
        let forward = self.path.replace('\\', "/");
        if forward != self.path {
            plain.push(forward);
        }
        if let Some((drive, rest)) = drive_split(self.path) {
            let swapped = if drive.is_ascii_uppercase() {
                drive.to_ascii_lowercase()
            } else {
                drive.to_ascii_uppercase()
            };
            let other: Vec<String> = plain
                .iter()
                .map(|path| format!("{swapped}{}", path.get(1..).unwrap_or_default()))
                .collect();
            plain.extend(other);
            for letter in [drive.to_ascii_uppercase(), drive.to_ascii_lowercase()] {
                plain.push(format!(r"\\?\{letter}{rest}"));
            }
        }
        let mut out = Vec::with_capacity(plain.len().saturating_mul(3));
        let windows = self.path.contains('\\');
        for path in plain {
            let json_form = json_escaped(&path);
            let slash_form = slash_escaped(&path);
            let token = if windows && !path.contains('\\') {
                &fwd
            } else {
                &raw
            };
            out.push((path, token.clone()));
            out.push((json_form, json.clone()));
            out.push((slash_form, slashes.clone()));
        }
        out
    }

    fn tokens(self) -> [String; 4] {
        [
            format!("${{{}}}", self.name),
            format!("${{{}_json}}", self.name),
            format!("${{{}_json_slashes}}", self.name),
            format!("${{{}_fwd}}", self.name),
        ]
    }
}

#[inline]
#[must_use]
pub fn quoted_parent_dirs<'path, I>(files: I) -> Option<String>
where
    I: IntoIterator<Item = &'path Path>,
{
    let mut dirs: Vec<String> = files
        .into_iter()
        .filter_map(Path::parent)
        .map(|dir| dir.to_string_lossy().into_owned())
        .filter(|dir| !dir.is_empty())
        .collect();
    dirs.sort();
    dirs.dedup();
    if dirs.is_empty() {
        return None;
    }
    let quoted: Vec<String> = dirs
        .iter()
        .map(|dir| {
            if dir.contains('\'') {
                format!("\"{}\"", dir.replace('\\', "\\\\").replace('"', "\\\""))
            } else {
                format!("'{dir}'")
            }
        })
        .collect();
    Some(quoted.join(", "))
}

#[inline]
#[must_use]
pub fn expanded(template: &str, scratch: &str, exec_root: &str) -> String {
    let parent = Path::new(scratch)
        .parent()
        .map_or("", |dir| dir.to_str().unwrap_or(""));
    template
        .replace(schema::SCRATCH_PARENT, parent)
        .replace(schema::SCRATCH_JSON, &json_escaped(scratch))
        .replace(schema::SCRATCH_URL, &file_url(scratch))
        .replace(schema::SCRATCH, scratch)
        .replace(schema::EXECROOT, exec_root)
}

#[inline]
#[must_use]
pub fn file_url(path: &str) -> String {
    let mut url = String::from("file://");
    for segment in path
        .split(['/', '\\'])
        .filter(|segment| !segment.is_empty())
    {
        url.push('/');
        for byte in segment.bytes() {
            if url_safe(byte) {
                url.push(char::from(byte));
            } else {
                write!(url, "%{byte:02X}").unwrap_or_default();
            }
        }
    }
    if url.len() == "file://".len() {
        url.push('/');
    }
    url
}

const fn url_safe(byte: u8) -> bool {
    byte.is_ascii_graphic()
        && !matches!(
            byte,
            b'"' | b'#' | b'%' | b'<' | b'>' | b'?' | b'`' | b'{' | b'}'
        )
}

fn slash_escaped(text: &str) -> String {
    json_escaped(text).replace('/', "\\/")
}

fn json_escaped(text: &str) -> String {
    text.replace('\\', "\\\\").replace('"', "\\\"")
}

fn drive_split(path: &str) -> Option<(char, &str)> {
    let mut chars = path.chars();
    let drive = chars.next().filter(char::is_ascii_alphabetic)?;
    let rest = chars.as_str();
    rest.starts_with(":\\").then_some((drive, rest))
}

#[inline]
#[must_use]
pub fn tokenized(bytes: &[u8], roots: &[Root<'_>]) -> Vec<u8> {
    let mut pairs: Vec<(String, String)> = Vec::new();
    for root in roots.iter().filter(|root| !root.path.is_empty()) {
        for pair in root.spellings() {
            if !pairs.iter().any(|known| known.0 == pair.0) {
                pairs.push(pair);
            }
        }
    }
    pairs.sort_by_key(|pair| Reverse(pair.0.len()));
    pairs.iter().fold(bytes.to_vec(), |text, pair| {
        root_replaced(&text, pair.0.as_bytes(), pair.1.as_bytes())
    })
}

fn root_replaced(bytes: &[u8], root: &[u8], token: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(bytes.len());
    let mut rest = bytes;
    while let Some((first, tail)) = rest.split_first() {
        match rest.strip_prefix(root) {
            Some(after) if after.first().is_none_or(|&next| ends_root(next)) => {
                out.extend_from_slice(token);
                rest = after;
            }
            _ => {
                out.push(*first);
                rest = tail;
            }
        }
    }
    out
}

const fn ends_root(next: u8) -> bool {
    matches!(
        next,
        b'/' | b'\\' | b'"' | b'\'' | b'`' | b':' | b';' | b',' | b')' | b']' | b'>' | b'|'
    ) || next.is_ascii_whitespace()
}

#[inline]
#[must_use]
pub fn detokenized(bytes: &[u8], roots: &[Root<'_>]) -> Vec<u8> {
    roots.iter().fold(bytes.to_vec(), |text, root| {
        let [raw, json, slashes, fwd] = root.tokens();
        let once = replaced(&text, &slashes, &slash_escaped(root.path));
        let twice = replaced(&once, &json, &json_escaped(root.path));
        let thrice = replaced(&twice, &fwd, &root.path.replace('\\', "/"));
        replaced(&thrice, &raw, root.path)
    })
}

#[inline]
#[must_use]
pub fn scrubbed(bytes: &[u8], patterns: &[String]) -> Vec<u8> {
    patterns.iter().fold(bytes.to_vec(), |text, pattern| {
        scrubbed_by(&text, pattern.as_bytes())
    })
}

fn scrubbed_by(text: &[u8], pattern: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(text.len());
    let mut rest = text;
    while let Some((&first, tail)) = rest.split_first() {
        match matched(rest, pattern) {
            Some((length, fixed)) if length > 0 => {
                out.extend(fixed);
                rest = rest.get(length..).unwrap_or_default();
            }
            _ => {
                out.push(first);
                rest = tail;
            }
        }
    }
    out
}

fn matched(text: &[u8], pattern: &[u8]) -> Option<(usize, Vec<u8>)> {
    let mut fixed = Vec::new();
    let mut at = 0usize;
    for (index, &symbol) in pattern.iter().enumerate() {
        let rest = text.get(at..)?;
        match symbol {
            b'#' => {
                let digits = rest.iter().take_while(|byte| byte.is_ascii_digit()).count();
                if digits == 0 {
                    return None;
                }
                at = at.saturating_add(digits);
                fixed.push(b'0');
            }
            b'*' => {
                let stop = pattern.get(index.saturating_add(1));
                let skipped = rest
                    .iter()
                    .take_while(|&byte| *byte != b'\n' && Some(byte) != stop)
                    .count();
                at = at.saturating_add(skipped);
            }
            literal => {
                if rest.first() != Some(&literal) {
                    return None;
                }
                at = at.saturating_add(1);
                fixed.push(literal);
            }
        }
    }
    Some((at, fixed))
}

#[inline]
#[must_use]
pub fn replaced(bytes: &[u8], from: &str, to: &str) -> Vec<u8> {
    let needle = from.as_bytes();
    if needle.is_empty() {
        return bytes.to_vec();
    }
    let mut out = Vec::with_capacity(bytes.len());
    let mut rest = bytes;
    while let Some((first, tail)) = rest.split_first() {
        if let Some(after) = rest.strip_prefix(needle) {
            out.extend_from_slice(to.as_bytes());
            rest = after;
        } else {
            out.push(*first);
            rest = tail;
        }
    }
    out
}

fn parse(args: &[String]) -> Result<(String, String), String> {
    let mut plan = None;
    let mut capture = None;
    let mut remaining = args.iter();
    while let Some(arg) = remaining.next() {
        let slot = match arg.as_str() {
            "--plan" => &mut plan,
            "--capture" => &mut capture,
            other => return Err(format!("unknown argument {other}\n{USAGE}")),
        };
        *slot = Some(
            remaining
                .next()
                .cloned()
                .ok_or_else(|| format!("{arg} needs a value\n{USAGE}"))?,
        );
    }
    match (plan, capture) {
        (Some(plan_path), Some(capture_path)) => Ok((plan_path, capture_path)),
        _ => Err(USAGE.to_owned()),
    }
}

#[inline]
pub fn run_files(
    plan_path: &Path,
    capture_path: &Path,
    exec_root: &Path,
    scratch_parent: &Path,
) -> Result<(), ExecError> {
    let bytes = fs::read(plan_path)
        .map_err(|err| ExecError(format!("cannot read {}: {err}", plan_path.display())))?;
    let plan = schema::Plan::from_json(&bytes).map_err(|err| ExecError(err.to_string()))?;
    let capture = execute(&plan, exec_root, scratch_parent, TIMEOUT)?;
    fs::write(capture_path, capture.to_json())
        .map_err(|err| ExecError(format!("cannot write {}: {err}", capture_path.display())))
}

fn run(args: &[String]) -> Result<(), String> {
    let (plan_path, capture_path) = parse(args)?;
    let exec_root = env::current_dir().map_err(|err| format!("current dir: {err}"))?;
    run_files(
        Path::new(&plan_path),
        Path::new(&capture_path),
        &exec_root,
        &env::temp_dir(),
    )
    .map_err(|err| err.to_string())
}

#[inline]
#[must_use]
pub fn run_cli(args: &[String]) -> i32 {
    match run(args) {
        Ok(()) => 0,
        Err(message) => {
            drop(writeln!(io::stderr(), "quality_exec: {message}"));
            1
        }
    }
}
