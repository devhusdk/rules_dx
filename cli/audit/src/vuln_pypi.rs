use crate::vuln::VersionScope;
use core::str::FromStr as _;
use pep440_rs::Version;

fn clause(part: &str) -> Option<(&str, Version)> {
    let part_trimmed = part.trim();
    for op in [">=", "<=", "!=", "==", ">", "<", "="] {
        if let Some(rest) = part_trimmed.strip_prefix(op) {
            let version = Version::from_str(rest.trim()).ok()?;
            return Some((op, version));
        }
    }
    None
}

fn single_exact_clause(scope: &str) -> bool {
    !scope.contains(',') && (scope.starts_with("==") || scope.starts_with('='))
}

#[must_use]
pub(crate) fn pypi_assess(scope: &str, version: &str) -> VersionScope {
    let scope_trimmed = scope.trim();
    if scope_trimmed.is_empty() {
        return VersionScope::Unaffected;
    }
    let Ok(locked) = Version::from_str(version.trim()) else {
        return VersionScope::Incomplete;
    };
    if scope_trimmed == "*" {
        return VersionScope::Affected;
    }
    let mut affected = true;
    for part in scope_trimmed.split(',') {
        let Some((op, bound)) = clause(part) else {
            if single_exact_clause(scope_trimmed) {
                return VersionScope::Unaffected;
            }
            return VersionScope::Incomplete;
        };
        let holds = match op {
            ">=" => locked >= bound,
            "<=" => locked <= bound,
            "!=" => locked != bound,
            ">" => locked > bound,
            "<" => locked < bound,
            _ => locked == bound,
        };
        affected &= holds;
    }
    if affected {
        VersionScope::Affected
    } else {
        VersionScope::Unaffected
    }
}

#[cfg(test)]
#[must_use]
/// Pypi in scope.
#[inline]
pub(crate) fn pypi_in_scope(scope: &str, version: &str) -> bool {
    pypi_assess(scope, version) == VersionScope::Affected
}
