extern crate alloc;

#[cfg(test)]
mod tests;

use alloc::collections::{BTreeMap, BTreeSet};
use core::cmp::Ordering;

const BLOCKS: [&str; 9] = [
    "exclude", "godebug", "ignore", "module", "replace", "require", "retract", "tool", "use",
];
const ONCE: [&str; 3] = ["go", "module", "toolchain"];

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
    pub tool: Vec<String>,
}

impl GoModFile {
    #[inline]
    pub fn direct_modules(&self) -> impl Iterator<Item = &str> {
        self.require
            .iter()
            .filter(|requirement| !requirement.indirect || self.has_tool_in(&requirement.module))
            .map(|requirement| requirement.module.as_str())
    }

    #[inline]
    #[must_use]
    pub fn has_tool_in(&self, module: &str) -> bool {
        self.tool.iter().any(|tool| is_package_of(tool, module))
    }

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
const PUNCTUATION: [char; 7] = ['(', ')', '[', ']', '{', '}', ','];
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

struct Statement {
    args: Vec<Token>,
    block: Option<usize>,
    comment: String,
    line: usize,
    start: usize,
    verb: String,
}

impl Statement {
    fn is_indirect(&self) -> bool {
        let mut words = self.comment.split_whitespace();
        match (words.next(), words.next()) {
            (Some("indirect"), None) | (Some("indirect;"), Some(_)) => true,
            (_, _) => false,
        }
    }
}

#[derive(Default)]
struct Syntax {
    block_ends: Vec<usize>,
    statements: Vec<Statement>,
}

#[derive(Clone)]
struct Token {
    end: usize,
    quote: Quote,
    start: usize,
    value: String,
}

impl Token {
    fn is_mark(&self, mark: char) -> bool {
        matches!(self.quote, Quote::Bare) && self.value.chars().eq([mark])
    }

    fn is_punctuation(&self) -> bool {
        PUNCTUATION.iter().any(|mark| self.is_mark(*mark))
    }
}

fn add_replacement(
    file: &mut GoModFile,
    module: &str,
    version: Option<&str>,
    target: &[&str],
) -> Result<(), String> {
    let target = match *target {
        [path] if is_directory(path) => GoReplacementTarget::FilePath(path.to_owned()),
        [path] => {
            return Err(format!(
                "the replacement {path} needs a version or a path that starts with ./ or ../"
            ));
        }
        [path, _] if is_directory(path) => {
            return Err(format!("the replacement folder {path} takes no version"));
        }
        [path, to] => GoReplacementTarget::Module {
            module: path.to_owned(),
            version: to.to_owned(),
        },
        _ => return Err("invalid replace directive".to_owned()),
    };
    if file
        .replace
        .iter()
        .any(|earlier| earlier.module == module && earlier.version.as_deref() == version)
    {
        let named = version.map_or_else(String::new, |version| format!(" {version}"));
        return Err(format!("multiple replacements for {module}{named}"));
    }
    file.replace.push(GoReplacement {
        module: module.to_owned(),
        target,
        version: version.map(str::to_owned),
    });
    Ok(())
}

fn check_block(verb: &Token, is_alone: bool, line: usize) -> Result<(), String> {
    if is_alone && BLOCKS.contains(&verb.value.as_str()) {
        return Ok(());
    }
    Err(format!("line {line}: {:?} opens no block", verb.value))
}

#[inline]
#[must_use]
fn compare_go_versions(left: &str, right: &str) -> Ordering {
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

fn direct_require_block(text: &str) -> Result<Option<RequireBlock>, String> {
    let syntax = syntax(text)?;
    for (index, close) in syntax.block_ends.iter().enumerate() {
        let entries: Vec<&Statement> = syntax
            .statements
            .iter()
            .filter(|statement| statement.block == Some(index) && statement.verb == "require")
            .collect();
        if entries.iter().all(|entry| entry.is_indirect()) {
            continue;
        }
        let named: Vec<(&Statement, &Token)> = entries
            .into_iter()
            .filter_map(|entry| Some((entry, entry.args.first()?)))
            .collect();
        let indent = named
            .first()
            .and_then(|(entry, name)| text.get(entry.start..name.start))
            .unwrap_or_default();
        return Ok(Some(RequireBlock {
            close: *close,
            entries: named
                .iter()
                .map(|(entry, name)| (entry.start, name.value.clone()))
                .collect(),
            indent: indent.to_owned(),
        }));
    }
    Ok(None)
}

fn group_single_require(
    text: &str,
    module: &str,
    version: &str,
    eol: &str,
) -> Result<Option<String>, String> {
    let single = syntax(text)?.statements.into_iter().find(|statement| {
        statement.block.is_none() && statement.verb == "require" && !statement.is_indirect()
    });
    let Some(statement) = single else {
        return Ok(None);
    };
    let Some(name) = statement.args.first() else {
        return Ok(None);
    };
    let (Some(head), Some(tail)) = (text.get(..statement.start), text.get(name.start..)) else {
        return Ok(None);
    };
    let (line, rest) = tail
        .split_once('\n')
        .map_or((tail, ""), |(line, rest)| (line, rest));
    let old = line.trim_end();
    let new = format!("{module} {version}");
    let (first, second) = if name.value.as_str() > module {
        (new.as_str(), old)
    } else {
        (old, new.as_str())
    };
    Ok(Some(format!(
        "{head}require ({eol}\t{first}{eol}\t{second}{eol}){eol}{rest}"
    )))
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
    let out = if let Some(block) = direct_require_block(text).map_err(GoEditError::Invalid)? {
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
    } else if let Some(grouped) =
        group_single_require(text, module, version, eol).map_err(GoEditError::Invalid)?
    {
        grouped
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

fn is_directory(target: &str) -> bool {
    matches!(target, "." | "..")
        || ["./", "../", "/", ".\\", "..\\", "\\"]
            .iter()
            .any(|prefix| target.starts_with(prefix))
        || matches!(target.as_bytes(), [drive, b':', ..] if drive.is_ascii_alphabetic())
}

fn is_package_of(package: &str, module: &str) -> bool {
    package
        .strip_prefix(module)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

fn locate_require_version(text: &str, module: &str) -> Result<Option<Token>, String> {
    Ok(syntax(text)?
        .statements
        .into_iter()
        .filter(|statement| statement.verb == "require")
        .find_map(|statement| match statement.args.as_slice() {
            [name, version] if name.value == module => Some(version.clone()),
            _ => None,
        }))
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
    read_mod(text).map_err(|detail| format!("invalid {manifest}: {detail}"))
}

#[inline]
pub fn parse_work(text: &str) -> Result<Vec<String>, String> {
    let mut folders = Vec::new();
    for statement in syntax(text)?.statements {
        match (statement.verb.as_str(), statement.args.as_slice()) {
            ("use", [folder]) if !folder.is_punctuation() => folders.push(folder.value.clone()),
            ("go" | "godebug" | "replace" | "toolchain", _) => {}
            (verb, _) => {
                return Err(format!("line {}: invalid {verb} directive", statement.line));
            }
        }
    }
    Ok(folders)
}

#[inline]
pub fn parse_work_replaces(text: &str) -> Result<bool, String> {
    Ok(syntax(text)?
        .statements
        .iter()
        .any(|statement| statement.verb == "replace"))
}

fn read_mod(text: &str) -> Result<GoModFile, String> {
    let mut file = GoModFile::default();
    let mut seen = BTreeSet::new();
    for statement in syntax(text)?.statements {
        let verb = statement.verb.as_str();
        let read = if ONCE.contains(&verb) && !seen.insert(verb.to_owned()) {
            Err(format!("repeated {verb} directive"))
        } else {
            read_statement(&mut file, &statement)
        };
        read.map_err(|detail| format!("line {}: {detail}", statement.line))?;
    }
    Ok(file)
}

fn read_statement(file: &mut GoModFile, statement: &Statement) -> Result<(), String> {
    let verb = statement.verb.as_str();
    if !BLOCKS.contains(&verb) && !ONCE.contains(&verb) {
        return Err(format!("unknown directive {verb:?}"));
    }
    let args: Vec<&str> = statement
        .args
        .iter()
        .map(|arg| arg.value.as_str())
        .collect();
    if statement.args.iter().any(Token::is_punctuation) {
        return match (verb, args.as_slice()) {
            ("retract", ["[", _, ",", _, "]"]) => Ok(()),
            (_, _) => Err(format!("invalid {verb} directive")),
        };
    }
    match (verb, args.as_slice()) {
        ("ignore" | "retract" | "toolchain", [_]) | ("exclude", [_, _]) => {}
        ("godebug", [setting])
            if setting
                .split_once('=')
                .is_some_and(|(key, value)| !key.is_empty() && !value.is_empty()) => {}
        ("tool", [package]) => file.tool.push((*package).to_owned()),
        ("go", [version]) => file.go = Some((*version).to_owned()),
        ("module", [path]) => (*path).clone_into(&mut file.module),
        ("require", [module, version]) => file.require.push(GoRequirement {
            indirect: statement.is_indirect(),
            marker: Some(statement.comment.clone()).filter(|comment| !comment.is_empty()),
            module: (*module).to_owned(),
            version: (*version).to_owned(),
        }),
        ("replace", [module, "=>", target @ ..]) => {
            add_replacement(file, module, None, target)?;
        }
        ("replace", [module, version, "=>", target @ ..]) => {
            add_replacement(file, module, Some(version), target)?;
        }
        (_, _) => return Err(format!("invalid {verb} directive")),
    }
    Ok(())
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

#[inline]
pub fn remove_require(text: &str, module: &str) -> Result<String, GoEditError> {
    drop(parse_mod(text).map_err(GoEditError::Invalid)?);
    let lines: Vec<usize> = requirements(text)
        .map_err(GoEditError::Invalid)?
        .into_iter()
        .filter(|(_, name)| name == module)
        .map(|(line, _)| line)
        .collect();
    if lines.is_empty() {
        return Err(GoEditError::NotFound);
    }
    let out = without_lines(text, &lines);
    drop(parse_mod(&out).map_err(GoEditError::Invalid)?);
    Ok(out)
}

fn without_lines(text: &str, removed: &[usize]) -> String {
    let mut kept: Vec<(usize, &str)> = Vec::new();
    let mut lines = text
        .split_inclusive('\n')
        .zip(1_usize..)
        .filter(|(_, line)| !removed.contains(line))
        .map(|(raw, line)| (line, raw))
        .peekable();
    while let Some((line, raw)) = lines.next() {
        let closed = kept
            .iter()
            .rposition(|last| !last.1.trim().is_empty())
            .filter(|_| raw.trim() == ")")
            .filter(|open| {
                kept.get(*open).is_some_and(|(at, opening)| {
                    opening.split_whitespace().eq(["require", "("])
                        && removed.iter().any(|gone| (*at..line).contains(gone))
                })
            });
        match closed {
            Some(open) => {
                kept.truncate(open);
                let separated = kept.last().is_some_and(|last| last.1.trim().is_empty());
                if separated && lines.peek().is_none_or(|next| next.1.trim().is_empty()) {
                    kept.truncate(kept.len().saturating_sub(1));
                }
            }
            None => kept.push((line, raw)),
        }
    }
    kept.into_iter().map(|(_, raw)| raw).collect()
}

#[inline]
pub fn require_lines(text: &str) -> Result<Vec<usize>, String> {
    Ok(requirements(text)?
        .into_iter()
        .map(|(line, _)| line)
        .collect())
}

fn requirements(text: &str) -> Result<Vec<(usize, String)>, String> {
    Ok(syntax(text)?
        .statements
        .into_iter()
        .filter(|statement| statement.verb == "require")
        .filter_map(|statement| Some((statement.line, statement.args.first()?.value.clone())))
        .collect())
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
    let span = locate_require_version(text, module)
        .map_err(GoEditError::Invalid)?
        .ok_or_else(|| {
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

fn syntax(text: &str) -> Result<Syntax, String> {
    let mut found = Syntax::default();
    let mut open: Option<(String, usize)> = None;
    let mut base = 0usize;
    for (index, raw) in text.split_inclusive('\n').enumerate() {
        let line = index.saturating_add(1);
        let start = base;
        base = base.saturating_add(raw.len());
        let (tokens, comment) =
            tokenize(raw, start).map_err(|detail| format!("line {line}: {detail}"))?;
        let Some((first, rest)) = tokens.split_first() else {
            continue;
        };
        let (verb, args, block) = match (&open, rest) {
            (Some(_), []) if first.is_mark(')') => {
                found.block_ends.push(start);
                open = None;
                continue;
            }
            (Some(_), _) if first.is_mark(')') => {
                return Err(format!("line {line}: expected a new line after \")\""));
            }
            (Some((verb, _)), _) => (verb.clone(), tokens, Some(found.block_ends.len())),
            (None, [.., left, right]) if left.is_mark('(') && right.is_mark(')') => {
                check_block(first, rest.len() == 2, line)?;
                continue;
            }
            (None, [.., last]) if last.is_mark('(') => {
                check_block(first, rest.len() == 1, line)?;
                open = Some((first.value.clone(), line));
                continue;
            }
            (None, _) => (first.value.clone(), rest.to_vec(), None),
        };
        found.statements.push(Statement {
            args,
            block,
            comment,
            line,
            start,
            verb,
        });
    }
    match open {
        Some((verb, line)) => Err(format!("line {line}: the {verb} block is not closed")),
        None => Ok(found),
    }
}

fn tokenize(line: &str, base: usize) -> Result<(Vec<Token>, String), String> {
    let mut tokens = Vec::new();
    let mut at = 0usize;
    loop {
        let rest = line.get(at..).unwrap_or_default();
        let text = rest.trim_start_matches(|ch: char| ch.is_ascii_whitespace());
        at = line.len().saturating_sub(text.len());
        let Some(first) = text.chars().next() else {
            return Ok((tokens, String::new()));
        };
        if let Some(comment) = text.strip_prefix("//") {
            return Ok((tokens, comment.trim().to_owned()));
        }
        let (length, quote, value) = match first {
            '"' | '`' => {
                let length = string_length(text, first).ok_or("a string is not closed")?;
                let inner = text.get(1..length.saturating_sub(1)).unwrap_or_default();
                if first == '"' {
                    (length, Quote::Double, unescape(inner)?)
                } else {
                    (length, Quote::Raw, inner.to_owned())
                }
            }
            mark if PUNCTUATION.contains(&mark) => (1, Quote::Bare, mark.to_string()),
            _ => {
                let word = text
                    .split(|ch: char| ch.is_ascii_whitespace() || PUNCTUATION.contains(&ch))
                    .next()
                    .unwrap_or_default();
                let name = word.split("//").next().unwrap_or_default();
                if name.contains("/*") {
                    return Err("comments start with //, not /*".to_owned());
                }
                if name.contains(['"', '\'', '`']) {
                    return Err(format!("a quote inside {name}"));
                }
                (name.len(), Quote::Bare, name.to_owned())
            }
        };
        if value.is_empty() {
            return Err("an empty string".to_owned());
        }
        let end = at.saturating_add(length);
        tokens.push(Token {
            end: base.saturating_add(end),
            quote,
            start: base.saturating_add(at),
            value,
        });
        at = end;
    }
}

fn string_length(text: &str, quote: char) -> Option<usize> {
    let mut chars = text.char_indices().skip(1);
    while let Some((index, ch)) = chars.next() {
        if ch == quote {
            return Some(index.saturating_add(1));
        }
        if ch == '\n' || (ch == '\\' && quote == '"' && chars.next()?.1 == '\n') {
            return None;
        }
    }
    None
}

fn unescape(inner: &str) -> Result<String, String> {
    let mut out = String::with_capacity(inner.len());
    let mut chars = inner.chars();
    while let Some(ch) = chars.next() {
        if ch != '\\' {
            out.push(ch);
            continue;
        }
        let kind = chars.next().unwrap_or_default();
        let digits = match kind {
            'x' => 2,
            'u' => 4,
            'U' => 8,
            _ => 0,
        };
        let code: String = chars.by_ref().take(digits).collect();
        let read = match kind {
            '\\' | '"' => Some(kind),
            't' => Some('\t'),
            'x' | 'u' | 'U' if code.len() == digits => {
                u32::from_str_radix(&code, 16).ok().and_then(char::from_u32)
            }
            _ => None,
        };
        out.push(read.ok_or_else(|| format!("an unknown escape in {inner:?}"))?);
    }
    Ok(out)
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
