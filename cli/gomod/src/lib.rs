extern crate alloc;

#[cfg(test)]
mod tests;

use alloc::collections::{BTreeMap, VecDeque};
use core::cmp::Ordering;
use core::str::FromStr as _;

use gomod_parser::{GoMod, ModuleReplacement, Replacement};

const DIRECTIVES: [&str; 10] = [
    "exclude",
    "godebug",
    "go",
    "ignore",
    "module",
    "replace",
    "require",
    "retract",
    "tool",
    "toolchain",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GoEditError {
    Ambiguous(usize),
    Invalid(String),
    NotFound,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct GoModFile {
    pub go: Option<String>,
    pub module: String,
    pub replace: Vec<GoReplacement>,
    pub require: Vec<GoRequirement>,
}

impl GoModFile {
    #[inline]
    #[must_use]
    pub fn replacement_for(&self, module: &str, version: &str) -> Option<&GoReplacement> {
        let mut wildcard = None;
        for entry in self.replace.iter().filter(|entry| entry.module == module) {
            match entry.version.as_deref() {
                Some(old) if old == version => return Some(entry),
                Some(_) => {}
                None => wildcard = Some(entry),
            }
        }
        wildcard
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct GoReplacement {
    pub module: String,
    pub target: GoReplacementTarget,
    pub version: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GoReplacementTarget {
    FilePath(String),
    Module { module: String, version: String },
}

const PRIVATE_MODULE_SETTINGS: [&str; 3] = ["GONOPROXY", "GONOSUMDB", "GOPRIVATE"];
const PROXY: &str = "GOPROXY";
const PUBLIC_PROXIES: [&str; 3] = [
    "https://goproxy.cn",
    "https://goproxy.io",
    "https://proxy.golang.org",
];
const PUBLIC_SUM_DATABASES: [&str; 2] = ["sum.golang.google.cn", "sum.golang.org"];
const SUM_DATABASE: &str = "GOSUMDB";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GoSetting {
    pub name: String,
    pub value: Option<String>,
}

impl GoSetting {
    #[must_use]
    #[inline]
    pub fn hides_registry(&self) -> bool {
        let name = self.name.as_str();
        match self.value.as_deref() {
            None => self.lists_private_modules() || matches!(name, PROXY | SUM_DATABASE),
            Some(value) if name == SUM_DATABASE => value
                .split([' ', '+'])
                .next()
                .is_some_and(|host| !host.is_empty() && !PUBLIC_SUM_DATABASES.contains(&host)),
            Some(_) => false,
        }
    }

    #[must_use]
    #[inline]
    pub fn lists_private_modules(&self) -> bool {
        PRIVATE_MODULE_SETTINGS.contains(&self.name.as_str())
    }

    #[must_use]
    #[inline]
    pub fn proxies(&self) -> Vec<&str> {
        self.value
            .as_deref()
            .filter(|_| self.name == PROXY)
            .into_iter()
            .flat_map(|value| value.split([',', '|']))
            .map(str::trim)
            .filter(|proxy| !proxy.is_empty())
            .collect()
    }

    #[must_use]
    #[inline]
    pub fn needs_more_than_the_public_proxy(&self) -> bool {
        let proxies = self.proxies();
        let mut servers = proxies.iter().filter(|proxy| is_server(proxy)).peekable();
        self.lists_private_modules()
            || self.hides_registry()
            || (!proxies.is_empty() && servers.peek().is_none())
            || servers.any(|proxy| !is_public_proxy(proxy))
    }
}

#[must_use]
#[inline]
pub fn is_server(proxy: &str) -> bool {
    !matches!(proxy, "direct" | "off")
}

#[must_use]
#[inline]
pub fn is_public_proxy(proxy: &str) -> bool {
    let address = proxy.trim_end_matches('/');
    PUBLIC_PROXIES
        .iter()
        .any(|public| address.eq_ignore_ascii_case(public))
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct GoRequirement {
    pub indirect: bool,
    pub marker: Option<String>,
    pub module: String,
    pub version: String,
}

struct GoVersion<'ver> {
    numbers: [u64; 3],
    pre: Vec<&'ver str>,
}

#[derive(Clone, Copy)]
enum Quote {
    Bare,
    Double,
    Raw,
}

impl Quote {
    fn render(self, version: &str) -> String {
        match self {
            Self::Bare => version.to_owned(),
            Self::Double => format!("\"{version}\""),
            Self::Raw => format!("`{version}`"),
        }
    }
}

struct RequireBlock {
    close: usize,
    entries: Vec<(usize, String)>,
    indent: String,
}

struct Token {
    end: usize,
    quote: Quote,
    start: usize,
    value: String,
}

struct VersionSpan {
    end: usize,
    quote: Quote,
    start: usize,
}

#[inline]
#[must_use]
pub fn compare_go_versions(left: &str, right: &str) -> Ordering {
    match (parse_go_version(left), parse_go_version(right)) {
        (None, None) => left.cmp(right),
        (None, Some(_)) => Ordering::Less,
        (Some(_), None) => Ordering::Greater,
        (Some(lhs), Some(rhs)) => lhs.numbers.cmp(&rhs.numbers).then_with(|| {
            match (lhs.pre.is_empty(), rhs.pre.is_empty()) {
                (true, true) => Ordering::Equal,
                (true, false) => Ordering::Greater,
                (false, true) => Ordering::Less,
                (false, false) => {
                    for (left_part, right_part) in lhs.pre.iter().zip(&rhs.pre) {
                        let order = compare_pre_part(left_part, right_part);
                        if order != Ordering::Equal {
                            return order;
                        }
                    }
                    lhs.pre.len().cmp(&rhs.pre.len())
                }
            }
        }),
    }
}

fn compare_pre_part(left: &str, right: &str) -> Ordering {
    match (left.parse::<u64>(), right.parse::<u64>()) {
        (Ok(left_num), Ok(right_num)) => left_num.cmp(&right_num),
        (Ok(_), Err(_)) => Ordering::Less,
        (Err(_), Ok(_)) => Ordering::Greater,
        (Err(_), Err(_)) => left.cmp(right),
    }
}

fn direct_require_block(text: &str) -> Option<RequireBlock> {
    let mut base = 0usize;
    let mut current: Option<(RequireBlock, bool)> = None;
    let mut other_block = false;
    for line in text.split_inclusive('\n') {
        let start = base;
        base = base.saturating_add(line.len());
        let tokens = tokenize(line, start);
        let Some(first) = tokens.first() else {
            continue;
        };
        if other_block {
            if first.value == ")" {
                other_block = false;
            }
            continue;
        }
        if let Some(&mut (ref mut block, ref mut direct)) = current.as_mut() {
            if first.value == ")" {
                block.close = start;
                if *direct {
                    return current.map(|(done, _)| done);
                }
                current = None;
                continue;
            }
            let indirect = line
                .split_once("//")
                .is_some_and(|(_, comment)| comment.trim().starts_with("indirect"));
            if !indirect {
                *direct = true;
            }
            if block.entries.is_empty() {
                line.strip_suffix(line.trim_start())
                    .unwrap_or_default()
                    .clone_into(&mut block.indent);
            }
            block.entries.push((start, first.value.clone()));
            continue;
        }
        if tokens.get(1).map(|token| token.value.as_str()) == Some("(") {
            if first.value == "require" && tokens.len() == 2 {
                current = Some((
                    RequireBlock {
                        close: 0,
                        entries: Vec::new(),
                        indent: "\t".to_owned(),
                    },
                    false,
                ));
            } else {
                other_block = true;
            }
        }
    }
    None
}

#[inline]
pub fn insert_require(text: &str, module: &str, version: &str) -> Result<String, GoEditError> {
    let before = parse_mod(text).map_err(GoEditError::Invalid)?;
    let count = before
        .require
        .iter()
        .filter(|requirement| requirement.module == module)
        .count();
    if count > 0 {
        return Err(GoEditError::Ambiguous(count));
    }
    if module.is_empty()
        || version.is_empty()
        || [module, version].iter().any(|part| {
            part.chars()
                .any(|ch| ch.is_whitespace() || matches!(ch, '"' | '`' | '(' | ')'))
                || part.contains("//")
        })
    {
        return Err(GoEditError::Invalid(format!(
            "{module:?} {version:?} is not a plain requirement"
        )));
    }
    let eol = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let out = if let Some(block) = direct_require_block(text) {
        let at = block
            .entries
            .iter()
            .find(|entry| entry.1.as_str() > module)
            .map_or(block.close, |entry| entry.0);
        let (head, tail) = text.split_at_checked(at).ok_or_else(|| {
            GoEditError::Invalid(format!("cannot locate the require block for {module:?}"))
        })?;
        let entry = format!("{}{module} {version}{eol}", block.indent);
        format!("{head}{entry}{tail}")
    } else {
        let mut appended = text.to_owned();
        if !appended.is_empty() && !appended.ends_with('\n') {
            appended.push_str(eol);
        }
        if !appended.trim().is_empty() {
            appended.push_str(eol);
        }
        appended.extend(["require (", eol, "\t", module, " ", version, eol, ")", eol]);
        appended
    };
    let after = parse_mod(&out).map_err(GoEditError::Invalid)?;
    let mut expected = before.require.clone();
    expected.push(GoRequirement {
        module: module.to_owned(),
        version: version.to_owned(),
        indirect: false,
        marker: None,
    });
    let mut got = after.require;
    let key = |req: &GoRequirement| (req.module.clone(), req.version.clone(), req.indirect);
    expected.sort_by_key(key);
    got.sort_by_key(key);
    if got != expected || after.replace != before.replace || after.module != before.module {
        return Err(GoEditError::Invalid(format!(
            "version {version:?} does not produce a valid requirement"
        )));
    }
    Ok(out)
}

fn locate_require_version(text: &str, module: &str) -> Option<VersionSpan> {
    let mut found = None;
    for (name, version) in require_entries(text) {
        if name.value == module {
            if found.is_some() {
                return None;
            }
            found = Some(VersionSpan {
                start: version.start,
                end: version.end,
                quote: version.quote,
            });
        }
    }
    found
}

fn manifest() -> Result<&'static str, String> {
    dx_families::hub("go")
        .map(|hub| hub.manifest.as_str())
        .ok_or_else(|| "setup.hubs has no go entry".to_owned())
}

fn parse_go_version(text: &str) -> Option<GoVersion<'_>> {
    let trimmed = text.strip_prefix('v')?;
    let stripped = trimmed.split('+').next().unwrap_or(trimmed);
    let (core, pre) = match stripped.split_once('-') {
        Some((core, pre)) => (core, pre.split('.').collect()),
        None => (stripped, Vec::new()),
    };
    let mut numbers = [0u64; 3];
    let mut parts = core.split('.');
    for (index, slot) in numbers.iter_mut().enumerate() {
        match parts.next() {
            Some(part) => *slot = part.parse().ok()?,
            None if index > 0 => break,
            None => return None,
        }
    }
    if parts.next().is_some() {
        return None;
    }
    Some(GoVersion { numbers, pre })
}

#[inline]
pub fn parse_mod(text: &str) -> Result<GoModFile, String> {
    let manifest = manifest()?;
    let parsed = GoMod::from_str(text).map_err(|detail| format!("invalid {manifest}: {detail}"))?;
    let mut markers = requirement_markers(text);
    let require = parsed
        .require
        .into_iter()
        .map(|entry| {
            let module = unquote(&entry.module.module_path);
            let marker = markers.get_mut(&module).and_then(VecDeque::pop_front);
            GoRequirement {
                marker,
                module,
                version: unquote(&entry.module.version),
                indirect: entry.indirect,
            }
        })
        .collect();
    let replace: Vec<GoReplacement> = parsed.replace.into_iter().map(replacement).collect();
    for (index, entry) in replace.iter().enumerate() {
        if replace
            .iter()
            .take(index)
            .any(|earlier| earlier.module == entry.module && earlier.version == entry.version)
        {
            return Err(entry.version.as_ref().map_or_else(
                || {
                    format!(
                        "invalid {manifest}: multiple replacements for {}",
                        entry.module
                    )
                },
                |version| {
                    format!(
                        "invalid {manifest}: multiple replacements for {} {version}",
                        entry.module
                    )
                },
            ));
        }
    }
    Ok(GoModFile {
        module: parsed.module,
        go: parsed.go,
        require,
        replace,
    })
}

#[inline]
pub fn parse_sum(text: &str) -> Result<BTreeMap<String, String>, String> {
    let manifest = manifest()?;
    let mut hashed: BTreeMap<String, String> = BTreeMap::new();
    let mut manifest_only: BTreeMap<String, String> = BTreeMap::new();
    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let mut tokens = line.split_whitespace();
        let (Some(module), Some(raw_version)) = (tokens.next(), tokens.next()) else {
            continue;
        };
        let (version, map) = raw_version
            .strip_suffix(&format!("/{manifest}"))
            .map_or((raw_version, &mut hashed), |stripped| {
                (stripped, &mut manifest_only)
            });
        match map.get_mut(module) {
            Some(best) => {
                if compare_go_versions(version, best) == Ordering::Greater {
                    version.clone_into(best);
                }
            }
            None => drop(map.insert(module.to_owned(), version.to_owned())),
        }
    }
    manifest_only.retain(|module, _| !hashed.contains_key(module));
    hashed.extend(manifest_only);
    Ok(hashed)
}

fn record_marker(markers: &mut BTreeMap<String, VecDeque<String>>, module: &str, comment: &str) {
    if comment.is_empty() {
        return;
    }
    markers
        .entry(unquote(module))
        .or_default()
        .push_back(comment.to_owned());
}

fn replacement(entry: ModuleReplacement) -> GoReplacement {
    let target = match entry.replacement {
        Replacement::FilePath(path) => GoReplacementTarget::FilePath(path),
        Replacement::Module(module) => GoReplacementTarget::Module {
            module: module.module_path,
            version: module.version,
        },
    };
    GoReplacement {
        module: entry.module_path,
        version: entry.version,
        target,
    }
}

fn require_entries(text: &str) -> Vec<(Token, Token)> {
    let mut block: Option<String> = None;
    let mut found = Vec::new();
    let mut base = 0usize;
    for line in text.split_inclusive('\n') {
        let tokens = tokenize(line, base);
        base = base.saturating_add(line.len());
        let Some(first) = tokens.first() else {
            continue;
        };
        let is_require = if let Some(keyword) = block.as_deref() {
            if first.value == ")" {
                block = None;
                continue;
            }
            keyword == "require"
        } else {
            if tokens.get(1).map(|token| token.value.as_str()) == Some("(") {
                block = Some(first.value.clone());
                continue;
            }
            first.value == "require"
        };
        if !is_require {
            continue;
        }
        let skip = usize::from(block.is_none());
        let mut entry = tokens.into_iter().skip(skip);
        if let (Some(name), Some(version)) = (entry.next(), entry.next()) {
            found.push((name, version));
        }
    }
    found
}

fn requirement_markers(text: &str) -> BTreeMap<String, VecDeque<String>> {
    let mut markers: BTreeMap<String, VecDeque<String>> = BTreeMap::new();
    let mut block: Option<&str> = None;
    for line in text.lines() {
        let (code, raw_comment) = line.split_once("//").unwrap_or((line, ""));
        let comment = raw_comment.trim();
        let tokens = code.split_whitespace().collect::<Vec<_>>();
        let Some(keyword) = tokens.first().copied() else {
            continue;
        };
        if keyword == ")" {
            block = None;
            continue;
        }
        if DIRECTIVES.contains(&keyword) {
            block = (tokens.get(1) == Some(&"(")).then_some(keyword);
            if let ("require", [_, name, _, ..]) = (keyword, tokens.as_slice()) {
                record_marker(&mut markers, name, comment);
            }
            continue;
        }
        if let (Some("require"), [name, _]) = (block, tokens.as_slice()) {
            record_marker(&mut markers, name, comment);
        }
    }
    markers
}

#[inline]
pub fn set_require_version(text: &str, module: &str, version: &str) -> Result<String, GoEditError> {
    let before = parse_mod(text).map_err(GoEditError::Invalid)?;
    let count = before
        .require
        .iter()
        .filter(|requirement| requirement.module == module)
        .count();
    match count {
        0 => return Err(GoEditError::NotFound),
        1 => {}
        other => return Err(GoEditError::Ambiguous(other)),
    }
    let span = locate_require_version(text, module).ok_or_else(|| {
        GoEditError::Invalid(format!("cannot locate the require entry for {module:?}"))
    })?;
    let (Some(head), Some(tail)) = (text.get(..span.start), text.get(span.end..)) else {
        return Err(GoEditError::Invalid(format!(
            "cannot locate the require entry for {module:?}"
        )));
    };
    let mut out = String::with_capacity(text.len().saturating_add(version.len()));
    out.push_str(head);
    out.push_str(&span.quote.render(version));
    out.push_str(tail);
    let after = parse_mod(&out).map_err(GoEditError::Invalid)?;
    let mut expected = before;
    for requirement in &mut expected.require {
        if requirement.module == module {
            version.clone_into(&mut requirement.version);
        }
    }
    if after != expected {
        return Err(GoEditError::Invalid(format!(
            "version {version:?} does not produce a valid requirement"
        )));
    }
    Ok(out)
}

fn tokenize(line: &str, base: usize) -> Vec<Token> {
    let bytes = line.as_bytes();
    let mut tokens = Vec::new();
    let mut at = 0usize;
    while let Some(&byte) = bytes.get(at) {
        let after = at.saturating_add(1);
        if byte.is_ascii_whitespace() {
            at = after;
        } else if byte == b'/' && bytes.get(after) == Some(&b'/') {
            break;
        } else if byte == b'(' || byte == b')' {
            tokens.push(Token {
                start: base.saturating_add(at),
                end: base.saturating_add(after),
                value: char::from(byte).to_string(),
                quote: Quote::Bare,
            });
            at = after;
        } else if byte == b'"' || byte == b'`' {
            let mut close = after;
            while let Some(&current) = bytes.get(close) {
                if current == byte {
                    break;
                }
                if byte == b'"' && current == b'\\' {
                    close = close.saturating_add(1);
                }
                close = close.saturating_add(1);
            }
            let end = close.saturating_add(1).min(bytes.len());
            let last = end.saturating_sub(1);
            let inner_end = if end > after && bytes.get(last) == Some(&byte) {
                last
            } else {
                end
            };
            tokens.push(Token {
                start: base.saturating_add(at),
                end: base.saturating_add(end),
                value: line.get(after..inner_end).unwrap_or_default().to_owned(),
                quote: if byte == b'"' {
                    Quote::Double
                } else {
                    Quote::Raw
                },
            });
            at = end;
        } else {
            let mut scan = at;
            while let Some(&current) = bytes.get(scan) {
                if current.is_ascii_whitespace()
                    || matches!(current, b'(' | b')' | b',')
                    || (current == b'/' && bytes.get(scan.saturating_add(1)) == Some(&b'/'))
                {
                    break;
                }
                scan = scan.saturating_add(1);
            }
            let end = scan.max(after);
            tokens.push(Token {
                start: base.saturating_add(at),
                end: base.saturating_add(end),
                value: line.get(at..end).unwrap_or_default().to_owned(),
                quote: Quote::Bare,
            });
            at = end;
        }
    }
    tokens
}

fn unquote(token: &str) -> String {
    for quote in ['"', '`'] {
        if let Some(inner) = token
            .strip_prefix(quote)
            .and_then(|rest| rest.strip_suffix(quote))
        {
            return inner.to_owned();
        }
    }
    token.to_owned()
}

#[must_use]
#[inline]
pub fn repository_name(module: &str) -> String {
    let (host, rest) = module.split_once('/').unwrap_or((module, ""));
    let mut parts: Vec<&str> = host.rsplit('.').collect();
    parts.extend(rest.split_terminator('/'));
    parts
        .join("_")
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() {
                ch.to_ascii_lowercase()
            } else {
                '_'
            }
        })
        .collect()
}

#[must_use]
#[inline]
pub fn imported_repository_name(module: &str, overrides: &BTreeMap<&str, &str>) -> String {
    overrides
        .get(module)
        .map_or_else(|| repository_name(module), |name| (*name).to_owned())
}

#[must_use]
#[inline]
pub fn proxy_escape(module: &str) -> String {
    let mut out = String::with_capacity(module.len());
    for ch in module.chars() {
        if ch.is_ascii_uppercase() {
            out.push('!');
        }
        out.push(ch.to_ascii_lowercase());
    }
    out
}
