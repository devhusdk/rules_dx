use dx_lock::Error;
use std::collections::BTreeSet;
use std::iter::successors;

const MAX_FIELD: usize = 32;

#[derive(Debug)]
pub(crate) struct Manifest {
    pub(crate) id: u32,
    pub(crate) name: String,
    pub(crate) paths: Paths,
    pub(crate) version: String,
}

impl Manifest {
    pub(crate) fn naked() -> Self {
        Self {
            id: 0xffff,
            name: "N".to_owned(),
            paths: Paths::default(),
            version: "V".to_owned(),
        }
    }

    pub(crate) fn parse(text: &str) -> Result<Self, Error> {
        let tokens = tokens(text);
        let mut depth = 0usize;
        let mut id = None;
        let mut name = None;
        let mut paths = Paths::default();
        let mut version = None;
        let mut rest = tokens.as_slice();
        while let [token, after @ ..] = rest {
            rest = after;
            match (*token, after) {
                ("{", _) => depth = depth.saturating_add(1),
                ("}", _) => depth = depth.saturating_sub(1),
                (field, ["=", value @ ..]) if depth == 1 => match field_name(field)?.as_str() {
                    "fingerprint" => id = Some(package_id(value)?),
                    "name" => name = Some(package_name(value)?),
                    "paths" => paths.add(value)?,
                    "version" => version = Some(package_version(value)?),
                    _ => {}
                },
                _ => {}
            }
        }
        let missing = |field: &str| Error::new(format!("missing top-level '{field}' field"));
        Ok(Self {
            id: id.ok_or_else(|| missing("fingerprint"))?,
            name: name.ok_or_else(|| missing("name"))?,
            paths,
            version: version.ok_or_else(|| missing("version"))?,
        })
    }

    pub(crate) fn prefix(&self) -> String {
        format!("{}-{}-", self.name, self.version)
    }
}

#[derive(Debug, Default)]
pub(crate) struct Paths(BTreeSet<String>);

impl Paths {
    fn add(&mut self, value: &[&str]) -> Result<(), Error> {
        let [".", "{", items @ ..] = value else {
            return Err(Error::new("expected .paths to be a list of strings"));
        };
        for item in items.iter().take_while(|item| **item != "}") {
            if *item != "," {
                let _new = self.0.insert(normalized(&string(item)?));
            }
        }
        Ok(())
    }

    pub(crate) fn include(&self, path: &str) -> bool {
        self.0.is_empty()
            || self.0.contains("")
            || successors(Some(path), |below| {
                below.rsplit_once('/').map(|(parent, _)| parent)
            })
            .any(|parent| self.0.contains(parent))
    }
}

fn normalized(path: &str) -> String {
    let absolute = path.starts_with('/');
    let mut parts: Vec<&str> = Vec::new();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." if parts.last().is_some_and(|last| *last != "..") => {
                let _parent = parts.pop();
            }
            ".." if absolute => {}
            _ => parts.push(part),
        }
    }
    let joined = parts.join("/");
    if absolute {
        format!("/{joined}")
    } else {
        joined
    }
}

fn field_name(token: &str) -> Result<String, Error> {
    token
        .strip_prefix('@')
        .map_or_else(|| Ok(token.to_owned()), string)
}

fn string(token: &str) -> Result<String, Error> {
    let invalid = || Error::new(format!("expected a string, found {token}"));
    let mut rest = token
        .strip_prefix('"')
        .and_then(|open| open.strip_suffix('"'))
        .ok_or_else(invalid)?;
    let mut bytes = Vec::new();
    while let Some((plain, escape)) = rest.split_once('\\') {
        bytes.extend_from_slice(plain.as_bytes());
        rest = unescaped(escape, &mut bytes).ok_or_else(invalid)?;
    }
    bytes.extend_from_slice(rest.as_bytes());
    String::from_utf8(bytes).map_err(|_error| invalid())
}

fn unescaped<'text>(escape: &'text str, bytes: &mut Vec<u8>) -> Option<&'text str> {
    let (kind, rest) = escape.split_at_checked(1)?;
    match kind {
        "n" => bytes.push(b'\n'),
        "r" => bytes.push(b'\r'),
        "t" => bytes.push(b'\t'),
        "\\" | "'" | "\"" => bytes.extend_from_slice(kind.as_bytes()),
        "x" => {
            let (digits, after) = rest.split_at_checked(2)?;
            bytes.push(u8::from_str_radix(digits, 16).ok()?);
            return Some(after);
        }
        "u" => {
            let (digits, after) = rest.strip_prefix('{')?.split_once('}')?;
            let char = char::from_u32(u32::from_str_radix(digits, 16).ok()?)?;
            bytes.extend_from_slice(char.encode_utf8(&mut [0; 4]).as_bytes());
            return Some(after);
        }
        _ => return None,
    }
    Some(rest)
}

fn package_name(value: &[&str]) -> Result<String, Error> {
    match *value {
        [".", name, ..] if is_word(name) && name.len() <= MAX_FIELD => Ok(name.to_owned()),
        _ => Err(Error::new(format!(
            "expected .name to be an enum literal of at most {MAX_FIELD} bytes, such as .name = .foo"
        ))),
    }
}

fn package_version(value: &[&str]) -> Result<String, Error> {
    let version = string(value.first().copied().unwrap_or_default())?;
    if version.len() > MAX_FIELD {
        return Err(Error::new(format!(
            "expected .version to have at most {MAX_FIELD} bytes"
        )));
    }
    Ok(version)
}

fn package_id(value: &[&str]) -> Result<u32, Error> {
    let digits = value.first().copied().unwrap_or_default().replace('_', "");
    let parsed = match digits.split_at_checked(2) {
        Some(("0x", hex)) => u64::from_str_radix(hex, 16),
        Some(("0o", octal)) => u64::from_str_radix(octal, 8),
        Some(("0b", binary)) => u64::from_str_radix(binary, 2),
        _ => digits.parse(),
    };
    parsed
        .ok()
        .and_then(|fingerprint| u32::try_from(fingerprint & u64::from(u32::MAX)).ok())
        .ok_or_else(|| Error::new("expected .fingerprint to be a u64 integer literal"))
}

fn is_word(token: &str) -> bool {
    token
        .chars()
        .all(|char| char.is_ascii_alphanumeric() || char == '_')
}

fn tokens(text: &str) -> Vec<&str> {
    let mut found = Vec::new();
    let mut rest = text;
    while let Some(first) = rest.chars().next() {
        let is_line = rest.starts_with("//") || rest.starts_with(r"\\");
        let length = if is_line {
            rest.find('\n').unwrap_or(rest.len())
        } else if first == '"' || first == '\'' {
            quoted_length(rest, first)
        } else if rest.starts_with("@\"") {
            quoted_length(rest.get(1..).unwrap_or_default(), '"').saturating_add(1)
        } else {
            rest.find(|char: char| !char.is_ascii_alphanumeric() && char != '_')
                .filter(|length| *length > 0)
                .unwrap_or_else(|| {
                    if is_word(rest) {
                        rest.len()
                    } else {
                        first.len_utf8()
                    }
                })
        };
        let (token, after) = rest.split_at(length);
        if !first.is_whitespace() && !token.starts_with("//") {
            found.push(token);
        }
        rest = after;
    }
    found
}

fn quoted_length(text: &str, quote: char) -> usize {
    let mut escaped = false;
    for (at, char) in text.char_indices().skip(1) {
        if escaped {
            escaped = false;
        } else if char == '\\' {
            escaped = true;
        } else if char == quote {
            return at.saturating_add(quote.len_utf8());
        }
    }
    text.len()
}
