use super::VersionScope;
use crate::terraform_provider;
use core::cmp::Ordering;
use dx_version_order::{ComposerVersion, CpanVersion, DebianVersion, Numbers, OpamVersion};

pub(crate) const VERSION_FAMILIES: &[&str] = &[
    "hex",
    "pub",
    "packagist",
    "hackage",
    "swifturl",
    "julia",
    "opam",
    "cran",
    "ubuntu",
];

#[must_use]
pub(crate) fn is_version_family(set: &str) -> bool {
    VERSION_FAMILIES.contains(&set) || set == terraform_provider::SET
}

pub(crate) fn family_assess(set: &str, scope: &str, version: &str) -> VersionScope {
    match set {
        "hex" | "pub" | "swifturl" | "julia" | "terraform" => {
            assess_with(scope, version, semver_key)
        }
        "packagist" => assess_bounds(scope, version, ComposerVersion::parse, |op, text| {
            if op == ">=" {
                ComposerVersion::parse_lower_bound(text)
            } else {
                ComposerVersion::parse(text)
            }
        }),
        "hackage" | "cran" => assess_with(scope, version, |text| Numbers::parse(text, &['.', '-'])),
        "ubuntu" => assess_with(scope, version, |text| Some(DebianVersion::new(text))),
        "opam" => assess_with(scope, version, |text| Some(OpamVersion::new(text))),
        "cpan" => match assess_with(scope, version, CpanVersion::parse) {
            VersionScope::Unaffected => assess_with(
                scope,
                CpanVersion::without_trial(version),
                CpanVersion::parse,
            ),
            assessed => assessed,
        },
        _ => VersionScope::Incomplete,
    }
}

pub(crate) fn precedence_assess(scope: &str, version: &str) -> VersionScope {
    assess_with(scope, version, precedence_key)
}

fn assess_with<'a, K>(
    scope: &'a str,
    version: &'a str,
    key: impl Fn(&'a str) -> Option<K>,
) -> VersionScope
where
    K: Ord,
{
    assess_bounds(scope, version, &key, |_, text| key(text))
}

fn assess_bounds<'a, K>(
    scope: &'a str,
    version: &'a str,
    key: impl Fn(&'a str) -> Option<K>,
    bound_key: impl Fn(&str, &'a str) -> Option<K>,
) -> VersionScope
where
    K: Ord,
{
    let scope_trimmed = scope.trim();
    if scope_trimmed.is_empty() {
        return VersionScope::Unaffected;
    }
    if scope_trimmed == "*" {
        return VersionScope::Affected;
    }
    let Some(locked) = key(version.trim()) else {
        return VersionScope::Incomplete;
    };
    let exact_only = !scope_trimmed.contains(',') && scope_trimmed.starts_with('=');
    let mut clauses = Vec::new();
    for part in scope_trimmed.split(',') {
        let Some((op, text)) = split_clause(part) else {
            return VersionScope::Incomplete;
        };
        let Some(bound) = bound_key(op, text) else {
            if exact_only {
                return VersionScope::Unaffected;
            }
            return VersionScope::Incomplete;
        };
        clauses.push((op, bound));
    }
    let holds = |op: &str, order: Ordering| match op {
        ">=" => order != Ordering::Less,
        "<=" => order != Ordering::Greater,
        "!=" => order != Ordering::Equal,
        ">" => order == Ordering::Greater,
        "<" => order == Ordering::Less,
        _ => order == Ordering::Equal,
    };
    if clauses
        .iter()
        .all(|clause| holds(clause.0, locked.cmp(&clause.1)))
    {
        VersionScope::Affected
    } else {
        VersionScope::Unaffected
    }
}

pub(crate) fn split_clause(part: &str) -> Option<(&str, &str)> {
    let part_trimmed = part.trim();
    [">=", "<=", "!=", "==", ">", "<", "="]
        .into_iter()
        .find_map(|op| part_trimmed.strip_prefix(op).map(|rest| (op, rest.trim())))
        .filter(|entry| {
            let rest = &entry.1;
            !rest.is_empty() && !rest.starts_with(['=', '<', '>', '!', '~', '^'])
        })
}

fn strip_v(text: &str) -> &str {
    text.strip_prefix(['v', 'V']).unwrap_or(text)
}

fn semver_key(text: &str) -> Option<semver::Version> {
    semver::Version::parse(strip_v(text)).ok()
}

fn precedence_key(text: &str) -> Option<semver::Version> {
    let omitted = if text.contains(['-', '+']) {
        0
    } else {
        2_usize.saturating_sub(text.matches('.').count())
    };
    let mut version = semver_key(&format!("{text}{}", ".0".repeat(omitted)))?;
    version.build = semver::BuildMetadata::EMPTY;
    Some(version)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn affected(set: &str, scope: &str, version: &str) -> bool {
        family_assess(set, scope, version) == VersionScope::Affected
    }

    #[test]
    fn semver_families_order_prereleases_and_strip_v() {
        for set in ["hex", "pub", "swifturl", "julia", "terraform"] {
            assert!(affected(set, ">=1.0.0, <1.4.2", "1.3.9"), "{set}");
            assert!(!affected(set, ">=1.0.0, <1.4.2", "1.4.2"), "{set}");
            assert!(affected(set, "<1.0.0", "1.0.0-rc.1"), "{set}");
            assert!(affected(set, "=2.0.1", "2.0.1"), "{set}");
        }
        assert!(affected("swifturl", "<1.5.0", "v1.4.0"));
        assert_eq!(
            family_assess("hex", "<1.0.0", "main"),
            VersionScope::Incomplete
        );
    }

    #[test]
    fn composer_order_uses_stability_suffixes() {
        assert!(affected("packagist", "<2.0.0", "v1.9.9"));
        assert!(affected("packagist", "<1.0.0", "1.0.0-RC1"));
        assert!(affected("packagist", ">=1.0.0-beta2, <1.0.0", "1.0.0-RC1"));
        assert!(affected("packagist", ">=2.0.0, <2.0.5", "2.0.0-RC1"));
        assert!(!affected("packagist", ">=2.0.0-stable", "2.0.0-RC1"));
        assert!(!affected("packagist", ">=2.0.0-RC2", "2.0.0-RC1"));
        assert!(!affected("packagist", ">2.0.0", "2.0.0-RC1"));
        assert!(!affected("packagist", ">=2.0.0", "1.9.9"));
        assert!(affected("packagist", "<1.0.0-beta3", "1.0.0-beta2.1"));
        assert!(!affected("packagist", "<1.0.0-beta2", "1.0.0-beta2.1"));
        assert!(!affected("packagist", "<1.0.0", "1.0.0"));
        assert!(!affected("packagist", "<1.0.0", "1.0.0-patch1"));
        assert!(affected("packagist", "<1.0.1", "1.0.0.5"));
        assert_eq!(
            family_assess("packagist", "<1.0.0", "dev-master"),
            VersionScope::Incomplete
        );
    }

    #[test]
    fn pvp_and_cran_compare_dotted_integers() {
        assert!(affected("hackage", "<1.10", "1.9.3"));
        assert!(!affected("hackage", "<1.0", "1.0.0"));
        assert!(affected("hackage", "=1.0", "1.0"));
        assert!(!affected("hackage", "=1.0", "1.0.0.0"));
        for set in ["hackage", "cran"] {
            assert!(affected(set, "<1.2.0", "1.2"), "{set}");
            assert!(affected(set, ">1.2", "1.2.0"), "{set}");
        }
        assert!(affected("cran", ">=1.2-3, <1.2-10", "1.2.9"));
        assert!(!affected("cran", "<1.2-3", "1.2-3"));
    }

    #[test]
    fn opam_follows_debian_ordering() {
        assert!(affected("opam", "<1.0.0", "1.0.0~beta1"));
        assert!(!affected("opam", "<1.0.0", "1.0.0"));
        assert!(affected("opam", "<1.10", "1.9"));
        assert!(affected("opam", ">=2.0, <2.1.0", "2.0+dev"));
        assert!(!affected("opam", "<2.0", "2.0+dev"));
        assert!(affected("opam", "=4.14.1", "4.14.1"));
        assert!(affected("opam", "<1.0+x", "1.0-2"));
        assert!(!affected("opam", "<=1.0-10", "1.0-9-1"));
    }

    #[test]
    fn cpan_reads_underscores_and_trial_releases() {
        assert!(affected("cpan", "<1.24", "1.23_01"));
        assert!(!affected("cpan", "<1.23", "1.23_01"));
        for scope in [
            "<1.23",
            ">=1.23",
            "=1.23",
            "==1.23",
            "<=1.23",
            ">=1.23, <1.24",
        ] {
            assert!(affected("cpan", scope, "1.23-TRIAL"), "{scope}");
        }
        for scope in ["<1.22", ">1.23", "=1.22"] {
            assert!(!affected("cpan", scope, "1.23-TRIAL"), "{scope}");
        }
        assert_eq!(
            family_assess("cpan", "<1.23", "1.23-RC1"),
            VersionScope::Incomplete
        );
    }

    #[test]
    fn unparsable_exact_scope_never_matches() {
        assert_eq!(
            family_assess("hex", "=main", "1.0.0"),
            VersionScope::Unaffected
        );
        assert_eq!(
            family_assess("hex", ">=main", "1.0.0"),
            VersionScope::Incomplete
        );
        assert_eq!(family_assess("hex", "", "1.0.0"), VersionScope::Unaffected);
        assert!(affected("hex", "*", "9.9.9"));
    }
}
