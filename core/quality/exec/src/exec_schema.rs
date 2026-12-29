extern crate alloc;

pub mod env_key;
pub mod launcher;
pub mod oci;
pub mod paths;
pub mod schema;
pub mod scratch;
pub mod spawn;
pub mod wrapper;

use core::cmp::Reverse;
use core::fmt::Write as _;
use dx_tool_sys::text::strip_ansi;
use serde_json::Value;
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Os {
    Linux,
    Macos,
    Windows,
}

impl Os {
    pub const HOST: Self = if cfg!(windows) {
        Self::Windows
    } else if cfg!(target_os = "macos") {
        Self::Macos
    } else {
        Self::Linux
    };

    #[inline]
    #[must_use]
    pub const fn is_windows(self) -> bool {
        matches!(self, Self::Windows)
    }

    #[inline]
    #[must_use]
    pub const fn is_unix(self) -> bool {
        !self.is_windows()
    }
}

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
        let [
            raw,
            json,
            slashes,
            fwd,
            fwd_slashes,
            uri,
            fwd_uri,
            json_twice,
        ] = self.tokens();
        let mut plain = vec![self.path.to_owned()];
        let forward = self.path.replace('\\', "/");
        if forward != self.path {
            plain.push(forward);
        }
        // Why: macOS Foundation drops the leading /private from paths, so Swift tools print the short spelling.
        if let Some(short) = self.path.strip_prefix("/private")
            && short.starts_with('/')
        {
            plain.push(short.to_owned());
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
        let mut out = Vec::with_capacity(plain.len().saturating_mul(5));
        let windows = self.path.contains('\\');
        for path in plain {
            let json_form = json_escaped(&path);
            let slash_form = slash_escaped(&path);
            let (plain_token, slash_token) = if windows && !path.contains('\\') {
                (&fwd, &fwd_slashes)
            } else {
                (&raw, &slashes)
            };
            let uri_forms = (!path.contains('\\')).then(|| {
                [
                    (percent_encoded(&path, uri_safe), uri.clone()),
                    (percent_encoded(&path, url_safe), fwd_uri.clone()),
                ]
            });
            out.push((path, plain_token.clone()));
            out.extend(uri_forms.into_iter().flatten());
            out.push((json_escaped(&json_form), json_twice.clone()));
            out.push((json_form, json.clone()));
            out.push((slash_form, slash_token.clone()));
        }
        out
    }

    fn tokens(self) -> [String; 8] {
        [
            format!("${{{}}}", self.name),
            format!("${{{}_json}}", self.name),
            format!("${{{}_json_slashes}}", self.name),
            format!("${{{}_fwd}}", self.name),
            format!("${{{}_fwd_json_slashes}}", self.name),
            format!("${{{}_uri}}", self.name),
            format!("${{{}_fwd_uri}}", self.name),
            format!("${{{}_json_json}}", self.name),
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
        url.push_str(&percent_encoded(segment, url_safe));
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

const fn uri_safe(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~' | b'/')
}

fn percent_encoded(path: &str, safe: fn(u8) -> bool) -> String {
    let mut escaped = String::with_capacity(path.len());
    for byte in path.bytes() {
        if safe(byte) {
            escaped.push(char::from(byte));
        } else {
            write!(escaped, "%{byte:02X}").unwrap_or_default();
        }
    }
    escaped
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
        let [
            raw,
            json,
            slashes,
            fwd,
            fwd_slashes,
            uri,
            fwd_uri,
            json_twice,
        ] = root.tokens();
        let forward = root.path.replace('\\', "/");
        let uri_restored = replaced(&text, &uri, &percent_encoded(&forward, uri_safe));
        let fwd_uri_restored = replaced(
            &uri_restored,
            &fwd_uri,
            &percent_encoded(&forward, url_safe),
        );
        let forward_slashed = replaced(&fwd_uri_restored, &fwd_slashes, &slash_escaped(&forward));
        let slash_restored = replaced(&forward_slashed, &slashes, &slash_escaped(root.path));
        let json_restored = replaced(&slash_restored, &json, &json_escaped(root.path));
        let json_twice_restored = replaced(
            &json_restored,
            &json_twice,
            &json_escaped(&json_escaped(root.path)),
        );
        let forward_restored = replaced(&json_twice_restored, &fwd, &forward);
        replaced(&forward_restored, &raw, root.path)
    })
}

#[inline]
#[must_use]
pub fn scrubbed(bytes: &[u8], patterns: &[String]) -> Vec<u8> {
    patterns.iter().fold(bytes.to_vec(), |text, pattern| {
        scrubbed_by(&text, pattern.as_bytes())
    })
}

#[inline]
#[must_use]
pub fn sorted_json(bytes: &[u8]) -> Vec<u8> {
    let documents: Result<Vec<Value>, _> = serde_json::Deserializer::from_slice(bytes)
        .into_iter::<Value>()
        .map(|document| document.map(sorted_value))
        .collect();
    match documents.as_deref() {
        Err(_) | Ok([]) => bytes.to_vec(),
        Ok([document]) => document.to_string().into_bytes(),
        Ok(documents) => {
            let mut lines: Vec<String> = documents.iter().map(Value::to_string).collect();
            lines.sort_unstable();
            lines.join("\n").into_bytes()
        }
    }
}

fn sorted_value(value: Value) -> Value {
    match value {
        Value::Array(items) => {
            let mut sorted: Vec<Value> = items.into_iter().map(sorted_value).collect();
            sorted.sort_by_cached_key(Value::to_string);
            Value::Array(sorted)
        }
        Value::Object(fields) => Value::Object(
            fields
                .into_iter()
                .map(|(key, field)| (key, sorted_value(field)))
                .collect(),
        ),
        other => other,
    }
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

#[inline]
#[must_use]
pub fn crash_line<P>(patterns: &[P], stderr: &[u8]) -> Option<String>
where
    P: AsRef<str>,
{
    let lines: Vec<Vec<char>> = String::from_utf8_lossy(stderr)
        .lines()
        .map(|line| strip_ansi(line).trim().chars().collect())
        .collect();
    patterns.iter().find_map(|pattern| {
        let pattern: Vec<char> = pattern.as_ref().chars().collect();
        lines
            .iter()
            .find(|line| glob(&pattern, line))
            .map(|line| line.iter().collect())
    })
}

fn glob(pattern: &[char], text: &[char]) -> bool {
    match pattern.split_first() {
        None => text.is_empty(),
        Some((&'*', rest)) => {
            (0..=text.len()).any(|skip| text.get(skip..).is_some_and(|tail| glob(rest, tail)))
        }
        Some((&'#', rest)) => {
            let digits = text.iter().take_while(|ch| ch.is_ascii_digit()).count();
            (1..=digits).any(|take| text.get(take..).is_some_and(|tail| glob(rest, tail)))
        }
        Some((want, rest)) => text
            .split_first()
            .is_some_and(|(have, tail)| have == want && glob(rest, tail)),
    }
}
