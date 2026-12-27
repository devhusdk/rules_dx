use super::VersionScope;
use core::cmp::Ordering;
use dx_version_order::NugetVersion;

#[must_use]
pub(crate) fn nuget_compare(left: &str, right: &str) -> Ordering {
    match (NugetVersion::parse(left), NugetVersion::parse(right)) {
        (Some(left_version), Some(right_version)) => left_version.cmp(&right_version),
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
    if NugetVersion::parse(left_trimmed).is_none() || NugetVersion::parse(right_trimmed).is_none() {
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
    if NugetVersion::parse(version_trimmed).is_none() {
        return VersionScope::Incomplete;
    }
    let has_brackets = scope_trimmed.contains('[')
        || scope_trimmed.contains('(')
        || scope_trimmed.contains(']')
        || scope_trimmed.contains(')');
    if !has_brackets {
        if NugetVersion::parse(scope_trimmed).is_none() {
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
        if bound.len() > 256 || NugetVersion::parse(bound).is_none() {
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
    if !lower_trimmed.is_empty() && NugetVersion::parse(&lower_trimmed).is_none() {
        return VersionScope::Incomplete;
    }
    if !upper_trimmed.is_empty() && NugetVersion::parse(&upper_trimmed).is_none() {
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
