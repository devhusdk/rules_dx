use core::fmt::Write as _;
use dx_error::DxError;
use dx_lockfiles::paket;
use dx_merge::block::eol;

fn leading_whitespace(line: &str) -> Result<&str, DxError> {
    line.strip_suffix(line.trim_start())
        .ok_or_else(|| DxError::failure("line has no indent prefix"))
}

fn splice(content: &str, at: usize, text: &str) -> Result<String, DxError> {
    let (before, after) = content
        .split_at_checked(at)
        .ok_or_else(|| DxError::failure("edit offset is out of range"))?;
    Ok([before, text, after].concat())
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
