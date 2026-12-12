use super::CandidateError;
use crate::{BCR_WANT_MODULE, bcr_candidate_version_error};

#[inline]
#[must_use]
pub fn call_end(text: &str, open: usize) -> Option<usize> {
    let mut depth = 0usize;
    let mut in_string = false;
    let mut escaped = false;
    for (at, ch) in text.get(open..)?.char_indices() {
        if in_string {
            match (escaped, ch) {
                (true, _) => escaped = false,
                (false, '\\') => escaped = true,
                (false, '"') => in_string = false,
                _ => {}
            }
            continue;
        }
        match ch {
            '"' => in_string = true,
            '(' => depth = depth.saturating_add(1),
            ')' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return Some(open.saturating_add(at));
                }
            }
            _ => {}
        }
    }
    None
}

#[inline]
#[must_use]
pub fn string_fields(body: &str, base: usize) -> Vec<(String, String, usize, usize)> {
    let mut fields = Vec::new();
    let bytes = body.as_bytes();
    let mut at = 0;
    let mut depth = 0usize;
    while let Some(&current) = bytes.get(at) {
        match current {
            b'(' | b'[' | b'{' => depth = depth.saturating_add(1),
            b')' | b']' | b'}' => depth = depth.saturating_sub(1),
            b'"' => {
                at = at.saturating_add(1);
                while let Some(&inner) = bytes.get(at) {
                    if inner == b'"' {
                        break;
                    }
                    at = at.saturating_add(if inner == b'\\' { 2 } else { 1 });
                }
            }
            byte if depth == 0 && (byte.is_ascii_alphabetic() || byte == b'_') => {
                let start = at;
                while bytes
                    .get(at)
                    .is_some_and(|next| next.is_ascii_alphanumeric() || *next == b'_')
                {
                    at = at.saturating_add(1);
                }
                let name = body.get(start..at).unwrap_or("");
                let rest = body.get(at..).unwrap_or("");
                let after_eq = rest.trim_start();
                if let Some(value) = after_eq
                    .strip_prefix('=')
                    .filter(|tail| !tail.starts_with('='))
                {
                    let value_trim = value.trim_start();
                    if let Some(quoted) = value_trim.strip_prefix('"')
                        && let Some((inner, _)) = quoted.split_once('"')
                    {
                        let close = inner.len();
                        let open = body.len().saturating_sub(quoted.len());
                        fields.push((
                            name.to_owned(),
                            inner.to_owned(),
                            base.saturating_add(open),
                            base.saturating_add(open).saturating_add(close),
                        ));
                    }
                }
                continue;
            }
            _ => {}
        }
        at = at.saturating_add(1);
    }
    fields
}

#[inline]
pub fn candidate_module_file(text: &str, version: &str) -> Result<String, CandidateError> {
    candidate_named_module_file(text, version, BCR_WANT_MODULE)
}

pub(super) fn candidate_named_module_file(
    text: &str,
    version: &str,
    name: &str,
) -> Result<String, CandidateError> {
    bcr_candidate_version_error(version)?;
    let starts: Vec<usize> = text
        .match_indices("module(")
        .map(|(at, _)| at)
        .filter(|at| {
            *at == 0
                || text
                    .as_bytes()
                    .get(..*at)
                    .is_some_and(|before| before.last() == Some(&b'\n'))
        })
        .collect();
    let open = match starts.as_slice() {
        &[one] => one.saturating_add("module".len()),
        found => return Err(CandidateError::ModuleCalls { count: found.len() }),
    };
    let close = call_end(text, open).ok_or(CandidateError::ModuleNotClosed)?;
    let body = text
        .get(open.saturating_add(1)..close)
        .ok_or(CandidateError::ModuleNotClosed)?;
    let fields = string_fields(body, open.saturating_add(1));
    let named: Vec<&String> = fields
        .iter()
        .filter(|field| field.0 == "name")
        .map(|field| &field.1)
        .collect();
    if named.as_slice() != [name] {
        return Err(CandidateError::ModuleName {
            named: named.into_iter().cloned().collect(),
            want: name.to_owned(),
        });
    }
    let versions: Vec<&(String, String, usize, usize)> =
        fields.iter().filter(|field| field.0 == "version").collect();
    let (start, end) = match versions.as_slice() {
        &[one] => (one.2, one.3),
        found => return Err(CandidateError::VersionFields { count: found.len() }),
    };
    let (Some(head), Some(tail)) = (text.get(..start), text.get(end..)) else {
        return Err(CandidateError::VersionOutOfRange);
    };
    Ok(format!("{head}{version}{tail}"))
}
