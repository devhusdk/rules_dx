use core::fmt::Write as _;
use dx_error::DxError;
use dx_lockfiles::paket;
use dx_merge::block::eol;

use core::slice::SliceIndex;

const GEMFILE_BLOCKS: [&str; 9] = [
    "begin", "case", "class", "def", "do", "for", "module", "until", "while",
];
const GEMFILE_CALLS: [&str; 4] = ["gem", "gemspec", "ruby", "source"];
const GEMFILE_CONDITIONS: [&str; 2] = ["if", "unless"];
const GEMFILE_OPENERS: [&str; 9] = [
    "git",
    "github",
    "group",
    "if",
    "install_if",
    "path",
    "platform",
    "platforms",
    "unless",
];

fn leading_whitespace(line: &str) -> Result<&str, DxError> {
    line.strip_suffix(line.trim_start())
        .ok_or_else(|| DxError::failure("line has no indent prefix"))
}

fn part<R>(content: &str, range: R) -> Result<&str, DxError>
where
    R: SliceIndex<str, Output = str>,
{
    content
        .get(range)
        .ok_or_else(|| DxError::failure("edit offset is out of range"))
}

fn splice(content: &str, at: usize, text: &str) -> Result<String, DxError> {
    let mut out = String::with_capacity(content.len().saturating_add(text.len()));
    out.push_str(part(content, ..at)?);
    out.push_str(text);
    out.push_str(part(content, at..)?);
    Ok(out)
}

pub(super) fn insert_paket_dependency(
    content: &str,
    package: &str,
    version: &str,
) -> Result<String, DxError> {
    let mut anchor = None;
    let mut fallback = None;
    let mut offset = 0usize;
    for line in content.split_inclusive('\n') {
        let start = offset;
        offset = offset.saturating_add(line.len());
        let tokens = paket::words(line);
        let Some(first) = tokens.first() else {
            continue;
        };
        let kind = &first.2;
        if kind.eq_ignore_ascii_case("group") {
            break;
        }
        if kind.eq_ignore_ascii_case("nuget") {
            anchor = Some((start, line));
        } else {
            fallback = Some((start, line));
        }
    }
    let Some((start, line)) = anchor.or(fallback) else {
        return Err(DxError::failure("no main-group declaration to add after"));
    };
    let eol = eol(content);
    let indent = leading_whitespace(line)?;
    let end = start.saturating_add(line.len());
    let mut entry = String::new();
    if !line.ends_with('\n') {
        entry.push_str(eol);
    }
    let shown_indent = if anchor.is_some() { indent } else { "" };
    if anchor.is_none() {
        entry.push_str(eol);
    }
    write!(entry, "{shown_indent}nuget {package} {version}{eol}").unwrap_or_default();
    splice(content, end, &entry)
}

fn after_top_level_gem(content: &str) -> Option<usize> {
    let mut offset = 0usize;
    let mut found = None;
    let mut open = None;
    for line in content.split_inclusive('\n') {
        offset = offset.saturating_add(line.len());
        let code = line.trim();
        if code.is_empty() || code.starts_with('#') {
            continue;
        }
        let word = code
            .split(|ch: char| !ch.is_alphanumeric() && ch != '_')
            .next()
            .unwrap_or_default();
        let rest = code.strip_prefix(word).unwrap_or_default();
        let nests = [";", "|", "<<"].iter().any(|mark| code.contains(mark))
            || has_word(rest, &GEMFILE_BLOCKS);
        if line.starts_with([' ', '\t', '"', '\'', '[', ']', '(', ')', '{', '}', ':']) {
            if nests || has_word(code, &GEMFILE_CONDITIONS) {
                return found;
            }
            open = open.and(Some(offset));
            continue;
        }
        let plain = GEMFILE_CALLS.contains(&word);
        let known = plain || GEMFILE_OPENERS.contains(&word);
        if !known || rest.starts_with(':') || rest.trim_start().starts_with('=') {
            return found;
        }
        found = open.take().or(found);
        if !plain || nests || (word != "gem" && rest.contains('{')) {
            return found;
        }
        open = (word == "gem").then_some(offset);
    }
    open.or(found)
}

fn has_word(code: &str, words: &[&str]) -> bool {
    code.split(|ch: char| !ch.is_alphanumeric() && ch != '_')
        .any(|word| words.contains(&word))
}

pub(super) fn insert_gem(content: &str, package: &str, version: &str) -> Result<String, DxError> {
    let mut parts = version.split('.');
    let requirement = match (parts.next(), parts.next()) {
        (Some(major), Some(minor)) => format!("{major}.{minor}"),
        (Some(major), None) => major.to_owned(),
        _ => return Err(DxError::failure("empty gem version")),
    };
    let eol = eol(content);
    let code: usize = content
        .split_inclusive('\n')
        .take_while(|line| line.trim_end_matches(['\r', '\n']) != "__END__")
        .map(str::len)
        .sum();
    let at = after_top_level_gem(part(content, ..code)?).unwrap_or(code);
    let mut entry = String::new();
    if at == content.len() && !content.is_empty() && !content.ends_with('\n') {
        entry.push_str(eol);
    }
    write!(entry, "gem \"{package}\", \"~> {requirement}\"{eol}").unwrap_or_default();
    splice(content, at, &entry)
}
