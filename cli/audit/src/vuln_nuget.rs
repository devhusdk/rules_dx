use super::VersionScope;
use core::cmp::Ordering;

#[derive(Clone, Debug, Eq, PartialEq)]
enum NugetPrereleaseLabel {
    Alpha(String),
    Numeric(String),
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct NugetVersion {
    parts: [String; 4],
    prerelease: Option<Vec<NugetPrereleaseLabel>>,
}

fn compare_nuget_numeric(left: &str, right: &str) -> Ordering {
    if left.len() != right.len() {
        return left.len().cmp(&right.len());
    }
    left.cmp(right)
}

fn parse_nuget_version(version: &str) -> Option<NugetVersion> {
    let trimmed = version.trim();
    if trimmed.is_empty() || trimmed.len() > 256 {
        return None;
    }
    if trimmed.contains('*') {
        return None;
    }
    let (without_metadata, _) = match trimmed.split_once('+') {
        Some((before, _)) => (before, true),
        None => (trimmed, false),
    };
    let without_metadata_trimmed = without_metadata.trim();
    if without_metadata_trimmed.is_empty() {
        return None;
    }
    let (core_str, pre_str) = match without_metadata_trimmed.split_once('-') {
        Some((core, pre)) => (core.trim(), Some(pre.trim())),
        None => (without_metadata_trimmed, None),
    };
    if core_str.is_empty() {
        return None;
    }
    let raw_parts: Vec<&str> = core_str.split('.').collect();
    if raw_parts.is_empty() || raw_parts.len() > 4 {
        return None;
    }
    let mut normalized: Vec<String> = Vec::new();
    for part in raw_parts {
        let part_trimmed = part.trim();
        if part_trimmed.is_empty() || !part_trimmed.bytes().all(|byte| byte.is_ascii_digit()) {
            return None;
        }
        let stripped = part_trimmed.trim_start_matches('0');
        normalized.push(if stripped.is_empty() {
            "0".to_owned()
        } else {
            stripped.to_owned()
        });
    }
    while normalized.len() < 4 {
        normalized.push("0".to_owned());
    }
    let mut padded = normalized.into_iter();
    let parts: [String; 4] = [
        padded.next()?,
        padded.next()?,
        padded.next()?,
        padded.next()?,
    ];
    let prerelease = match pre_str {
        None => None,
        Some(pre) => {
            if pre.is_empty() {
                return None;
            }
            if pre.contains([
                '[', ']', '(', ')', ',', ' ', '\t', '\n', '\r', '+', '>', '<', '=', '^', '~', '!',
                '|', '&', ':', '/',
            ]) {
                return None;
            }
            let mut labels = Vec::new();
            for label in pre.split('.') {
                let label_trimmed = label.trim();
                if label_trimmed.is_empty() {
                    return None;
                }
                if !label_trimmed
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
                {
                    return None;
                }
                if label_trimmed.bytes().all(|byte| byte.is_ascii_digit()) {
                    let stripped = label_trimmed.trim_start_matches('0');
                    labels.push(NugetPrereleaseLabel::Numeric(if stripped.is_empty() {
                        "0".to_owned()
                    } else {
                        stripped.to_owned()
                    }));
                } else {
                    labels.push(NugetPrereleaseLabel::Alpha(
                        label_trimmed.to_ascii_lowercase(),
                    ));
                }
            }
            if labels.is_empty() {
                return None;
            }
            Some(labels)
        }
    };
    Some(NugetVersion { parts, prerelease })
}

#[must_use]
pub(crate) fn nuget_compare(left: &str, right: &str) -> Ordering {
    let left_parsed = parse_nuget_version(left);
    let right_parsed = parse_nuget_version(right);
    match (left_parsed, right_parsed) {
        (Some(left_version), Some(right_version)) => {
            for (left_part, right_part) in left_version.parts.iter().zip(&right_version.parts) {
                match compare_nuget_numeric(left_part, right_part) {
                    Ordering::Equal => {}
                    other @ (Ordering::Less | Ordering::Greater) => {
                        return other;
                    }
                }
            }
            match (left_version.prerelease, right_version.prerelease) {
                (None, None) => Ordering::Equal,
                (None, Some(_)) => Ordering::Greater,
                (Some(_), None) => Ordering::Less,
                (Some(left_labels), Some(right_labels)) => {
                    for pair in left_labels.iter().zip(&right_labels) {
                        match pair {
                            (
                                NugetPrereleaseLabel::Numeric(left_num),
                                NugetPrereleaseLabel::Numeric(right_num),
                            ) => match compare_nuget_numeric(left_num, right_num) {
                                Ordering::Equal => {}
                                other @ (Ordering::Less | Ordering::Greater) => return other,
                            },
                            (
                                &NugetPrereleaseLabel::Numeric(_),
                                &NugetPrereleaseLabel::Alpha(_),
                            ) => {
                                return Ordering::Less;
                            }
                            (
                                &NugetPrereleaseLabel::Alpha(_),
                                &NugetPrereleaseLabel::Numeric(_),
                            ) => {
                                return Ordering::Greater;
                            }
                            (
                                NugetPrereleaseLabel::Alpha(left_text),
                                NugetPrereleaseLabel::Alpha(right_text),
                            ) => match left_text.cmp(right_text) {
                                Ordering::Equal => {}
                                other @ (Ordering::Less | Ordering::Greater) => return other,
                            },
                        }
                    }
                    left_labels.len().cmp(&right_labels.len())
                }
            }
        }
        _ => Ordering::Equal,
    }
}

#[must_use]
#[inline]
pub fn nuget_version_eq(left: &str, right: &str) -> bool {
    let left_trimmed = left.trim();
    let right_trimmed = right.trim();
    if left_trimmed.is_empty() || right_trimmed.is_empty() {
        return false;
    }
    if left_trimmed.len() > 256 || right_trimmed.len() > 256 {
        return false;
    }
    if parse_nuget_version(left_trimmed).is_none() || parse_nuget_version(right_trimmed).is_none() {
        return false;
    }
    nuget_compare(left_trimmed, right_trimmed) == Ordering::Equal
}

#[must_use]
pub(crate) fn nuget_assess(scope: &str, version: &str) -> VersionScope {
    let scope_trimmed = scope.trim();
    let version_trimmed = version.trim();
    if scope_trimmed.is_empty() {
        return VersionScope::Unaffected;
    }
    if version_trimmed.is_empty() {
        return VersionScope::Incomplete;
    }
    if scope_trimmed.len() > 4096 || version_trimmed.len() > 256 {
        return VersionScope::Incomplete;
    }
    if scope_trimmed.contains('*') {
        return VersionScope::Incomplete;
    }
    if parse_nuget_version(version_trimmed).is_none() {
        return VersionScope::Incomplete;
    }
    let has_brackets = scope_trimmed.contains('[')
        || scope_trimmed.contains('(')
        || scope_trimmed.contains(']')
        || scope_trimmed.contains(')');
    if !has_brackets {
        if parse_nuget_version(scope_trimmed).is_none() {
            return VersionScope::Incomplete;
        }
        return scope_from(nuget_version_eq(scope_trimmed, version_trimmed));
    }
    let chars: Vec<char> = scope_trimmed.chars().collect();
    if chars.len() < 3 {
        return VersionScope::Incomplete;
    }
    let (Some(&open), Some(&close)) = (chars.first(), chars.last()) else {
        return VersionScope::Incomplete;
    };
    if (open != '[' && open != '(') || (close != ']' && close != ')') {
        return VersionScope::Incomplete;
    }
    let Some(inner_chars) = chars.get(1..chars.len().saturating_sub(1)) else {
        return VersionScope::Incomplete;
    };
    let inner: String = inner_chars.iter().collect();
    if inner.contains('[') || inner.contains('(') || inner.contains(']') || inner.contains(')') {
        return VersionScope::Incomplete;
    }
    let parts: Vec<&str> = inner.split(',').collect();
    if let [only] = parts[..] {
        let bound = only.trim();
        if bound.is_empty() {
            return VersionScope::Incomplete;
        }
        if open != '[' || close != ']' {
            return VersionScope::Incomplete;
        }
        if bound.len() > 256 || parse_nuget_version(bound).is_none() {
            return VersionScope::Incomplete;
        }
        return scope_from(nuget_version_eq(bound, version_trimmed));
    }
    let [lower, upper] = parts[..] else {
        return VersionScope::Incomplete;
    };
    let lower_trimmed = lower.trim().to_owned();
    let upper_trimmed = upper.trim().to_owned();
    if lower_trimmed.is_empty() && upper_trimmed.is_empty() {
        return VersionScope::Incomplete;
    }
    if lower_trimmed.len() > 256 || upper_trimmed.len() > 256 {
        return VersionScope::Incomplete;
    }
    if !lower_trimmed.is_empty() && parse_nuget_version(&lower_trimmed).is_none() {
        return VersionScope::Incomplete;
    }
    if !upper_trimmed.is_empty() && parse_nuget_version(&upper_trimmed).is_none() {
        return VersionScope::Incomplete;
    }
    if !lower_trimmed.is_empty() && !upper_trimmed.is_empty() {
        match nuget_compare(&lower_trimmed, &upper_trimmed) {
            Ordering::Greater => return VersionScope::Incomplete,
            Ordering::Equal if open != '[' || close != ']' => return VersionScope::Incomplete,
            Ordering::Less | Ordering::Equal => {}
        }
    }
    scope_from(nuget_interval_matches(
        &lower_trimmed,
        &upper_trimmed,
        open == '[',
        close == ']',
        version_trimmed,
    ))
}

const fn scope_from(affected: bool) -> VersionScope {
    if affected {
        VersionScope::Affected
    } else {
        VersionScope::Unaffected
    }
}

fn nuget_interval_matches(
    lower: &str,
    upper: &str,
    lower_inclusive: bool,
    upper_inclusive: bool,
    version: &str,
) -> bool {
    if !lower.is_empty() {
        match nuget_compare(version, lower) {
            Ordering::Less => return false,
            Ordering::Equal => {
                if !lower_inclusive {
                    return false;
                }
            }
            Ordering::Greater => {}
        }
    }
    if !upper.is_empty() {
        match nuget_compare(version, upper) {
            Ordering::Greater => return false,
            Ordering::Equal => {
                if !upper_inclusive {
                    return false;
                }
            }
            Ordering::Less => {}
        }
    }
    true
}
