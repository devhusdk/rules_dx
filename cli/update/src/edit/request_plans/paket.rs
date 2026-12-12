use crate::edit::request::EditError;
use crate::edit::request::WidenVersion;
use core::iter;
use core::ops::Range;
use dx_error::DxError;

const PAKET_OPERATORS: [&str; 7] = [">=", "<=", "==", "~>", "@>", ">", "<"];

struct PaketDeclaration<'a> {
    id: &'a str,
    requirement: Range<usize>,
}

pub(crate) fn plan_paket_dependencies(
    manifest: &str,
    content: &str,
    package: &str,
    version: &WidenVersion,
) -> Result<String, EditError> {
    let manifest_path = manifest;
    let new = match *version {
        WidenVersion::Semver(ref semver) => semver.to_string(),
        WidenVersion::GitTag(_)
        | WidenVersion::GitCommit(_)
        | WidenVersion::Gem(_)
        | WidenVersion::Cpan(_)
        | WidenVersion::Opam(_)
        | WidenVersion::Release(_)
        | WidenVersion::Digest(_) => {
            return Err(EditError::UnsupportedManifest {
                manifest: manifest_path.to_owned(),
                reason: "expected exact semver".to_owned(),
            });
        }
    };
    let mut targets = Vec::new();
    let mut offset = 0usize;
    for line in content.split_inclusive('\n') {
        if paket_line_targets_package(line, package) {
            targets.push((offset, line));
        }
        offset = offset.saturating_add(line.len());
    }
    let (at, line) = match *targets.as_slice() {
        [] => {
            return Err(EditError::NotFound {
                manifest: manifest_path.to_owned(),
                package: package.to_owned(),
            });
        }
        [ref one] => *one,
        ref many => {
            return Err(EditError::Ambiguous {
                manifest: manifest_path.to_owned(),
                package: package.to_owned(),
                count: many.len(),
            });
        }
    };
    let unsupported = |reason: String| EditError::UnsupportedManifest {
        manifest: manifest_path.to_owned(),
        reason: format!("{package:?}: {reason}"),
    };
    let decl = parse_paket_declaration(line).map_err(|error| unsupported(error.to_string()))?;
    let out_of_range = || unsupported("requirement is out of range".to_owned());
    let before = content
        .get(..at.saturating_add(decl.requirement.start))
        .ok_or_else(out_of_range)?;
    let after = content
        .get(at.saturating_add(decl.requirement.end)..)
        .ok_or_else(out_of_range)?;
    let mut out = String::with_capacity(content.len().saturating_add(new.len()));
    out.push_str(before);
    out.push_str(&new);
    out.push_str(after);

    let reparsed_at = at;
    let reparsed_line = out
        .get(reparsed_at..)
        .and_then(|rest| rest.split_inclusive('\n').next())
        .ok_or_else(out_of_range)?;
    let reparsed =
        parse_paket_declaration(reparsed_line).map_err(|error| unsupported(error.to_string()))?;
    let kept = reparsed_line.get(reparsed.requirement.clone()) == Some(new.as_str())
        && reparsed.id.eq_ignore_ascii_case(package)
        && reparsed_line
            .get(..reparsed.requirement.start)
            .is_some_and(|lead| line.get(..decl.requirement.start) == Some(lead))
        && reparsed_line
            .get(reparsed.requirement.end..)
            .is_some_and(|trail| line.get(decl.requirement.end..) == Some(trail));
    if !kept {
        return Err(unsupported("edit did not round-trip".to_owned()));
    }
    Ok(out)
}

pub(crate) fn paket_tokens(line: &str) -> Vec<(usize, usize, &str)> {
    let body = line.trim_end_matches(['\n', '\r']);
    let mut tokens: Vec<(usize, usize, &str)> = Vec::new();
    let mut start = None;
    for (index, ch) in body.char_indices().chain(iter::once((body.len(), ' '))) {
        match (start, ch.is_whitespace()) {
            (None, false) => start = Some(index),
            (Some(from), true) => {
                let Some(token) = body.get(from..index) else {
                    return tokens;
                };
                if token.starts_with('#') || token.starts_with("//") {
                    return tokens;
                }
                if let Some((lead, _)) = token.split_once('#') {
                    tokens.push((from, from.saturating_add(lead.len()), lead));
                    return tokens;
                }
                tokens.push((from, index, token));
                start = None;
            }
            _ => {}
        }
    }
    tokens
}

fn paket_line_targets_package(line: &str, package: &str) -> bool {
    let tokens = paket_tokens(line);
    match *tokens.as_slice() {
        [(_, _, kind), (_, _, id), ..] => {
            kind.eq_ignore_ascii_case("nuget") && id.eq_ignore_ascii_case(package)
        }
        _ => false,
    }
}

fn paket_operator_prefix(token: &str) -> Option<&str> {
    PAKET_OPERATORS
        .iter()
        .find(|op| token.starts_with(**op))
        .copied()
        .or_else(|| token.starts_with('=').then_some("="))
}

fn is_paket_version(token: &str) -> bool {
    token.starts_with(|ch: char| ch.is_ascii_digit())
        && token
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '-' | '+' | '_' | '*'))
}

fn parse_paket_declaration(line: &str) -> Result<PaketDeclaration<'_>, DxError> {
    let tokens = paket_tokens(line);
    let (id, rest) = match *tokens.as_slice() {
        [(_, _, kind), (_, _, id), ref rest @ ..] if kind.eq_ignore_ascii_case("nuget") => {
            (id, rest)
        }
        _ => return Err(DxError::failure("not a nuget declaration")),
    };
    let mut index = 0usize;
    let mut first = None;
    let mut last_end = 0usize;
    let mut expect_version = false;
    while let Some(&(from, to, token)) = rest.get(index) {
        let operand = match paket_operator_prefix(token) {
            Some(op) => {
                let Some(operand) = token.strip_prefix(op) else {
                    return Err(DxError::failure("operator is not a prefix of its token"));
                };
                if operand.is_empty() {
                    if expect_version {
                        return Err(DxError::failure("comparison operator without a version"));
                    }
                    expect_version = true;
                    None
                } else {
                    Some(operand)
                }
            }
            None if expect_version || is_paket_version(token) => Some(token),
            None => break,
        };
        if let Some(present_operand) = operand {
            if !is_paket_version(present_operand) {
                return Err(DxError::failure(format!(
                    "malformed version requirement {token:?}"
                )));
            }
            expect_version = false;
        }
        if first.is_none() {
            first = Some(from);
        }
        last_end = to;
        index += 1;
    }
    if expect_version {
        return Err(DxError::failure("comparison operator without a version"));
    }
    let Some(first_pin) = first else {
        return Err(DxError::failure("no version requirement to replace"));
    };
    for &(_, _, token) in rest.iter().skip(index) {
        if token.contains(':') {
            break;
        }
        if !token.chars().all(|ch| ch.is_ascii_alphabetic()) {
            return Err(DxError::failure(format!(
                "unsupported token {token:?} after requirement"
            )));
        }
    }
    Ok(PaketDeclaration {
        id,
        requirement: first_pin..last_end,
    })
}
