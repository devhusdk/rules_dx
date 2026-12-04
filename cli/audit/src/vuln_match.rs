use super::{
    Advisory, LockedPackage, REASON_GIT, REASON_PRIVATE, REASON_VERSION_SYNTAX, Unassessed,
    VersionScope, VulnFinding, canonical_severity, family_assess, go_assess, is_version_family,
    maven_assess, normalize_level, nuget_assess, pypi_assess, ruby_assess, split_gem_lock_version,
};
use crate::exception;
use crate::exception::{
    ExceptionProblem, FindingRef, RiskException, cargo_assess, check_expiry, npm_assess,
    validate_exception,
};

#[must_use]
pub(in crate) fn version_assess(set: &str, scope: &str, version: &str) -> VersionScope {
    match set {
        "cargo" => cargo_assess(scope, version),
        "npm" => npm_assess(scope, version),
        "go" => go_assess(scope, version),
        "maven" => maven_assess(scope, version),
        "nuget" => nuget_assess(scope, version),
        "ruby" => {
            let (bare, platform) = split_gem_lock_version(version.trim());
            ruby_assess(scope, bare, platform)
        }
        "uv" => pypi_assess(scope, version),
        "cpan" => family_assess("cpan", scope, version),
        family if is_version_family(family) => family_assess(family, scope, version),
        _ => {
            if !scope.trim().is_empty() && scope.trim() == version.trim() {
                VersionScope::Affected
            } else {
                VersionScope::Unaffected
            }
        }
    }
}

#[must_use]
/// Exact scope.
#[inline]
pub fn exact_scope(set: &str, version: &str) -> String {
    let version_trimmed = version.trim();
    match set {
        "nuget" | "maven" => version_trimmed.to_owned(),
        "cargo" | "go" => format!(
            "={}",
            version_trimmed.split('+').next().unwrap_or(version_trimmed)
        ),
        "npm" | "ruby" | "uv" | "cpan" => format!("={version_trimmed}"),
        family if is_version_family(family) => format!("={version_trimmed}"),
        _ => version_trimmed.to_owned(),
    }
}

#[must_use]
pub(in crate) fn version_affected(set: &str, scope: &str, version: &str) -> bool {
    version_assess(set, scope, version) == VersionScope::Affected
}

#[must_use]
/// Fixes advisory.
#[inline]
pub fn fixes_advisory(advisories: &[Advisory], package: &str, current: &str, latest: &str) -> bool {
    advisories.iter().any(|advisory| {
        !advisory.id.trim().is_empty()
            && same_package(&advisory.set, &advisory.package, package)
            && version_affected(&advisory.set, &advisory.versions, current)
            && !version_affected(&advisory.set, &advisory.versions, latest)
    })
}

#[must_use]
/// Package identity.
#[inline]
pub fn package_identity(set: &str, name: &str) -> String {
    if is_nuget_set(set) {
        name.trim().to_lowercase()
    } else if set == "uv" {
        dx_ecosystems::pep503_name(name)
    } else {
        name.to_owned()
    }
}

fn is_nuget_set(set: &str) -> bool {
    set == "nuget" || set.starts_with("nuget-")
}

#[must_use]
pub(in crate) fn same_package(set: &str, left: &str, right: &str) -> bool {
    if (is_nuget_set(set) || set == "uv") && (left.trim().is_empty() || right.trim().is_empty()) {
        return false;
    }
    package_identity(set, left) == package_identity(set, right)
}

#[must_use]
/// Match packages.
#[inline]
pub fn match_packages(
    packages: &[LockedPackage],
    advisories: &[Advisory],
) -> (Vec<VulnFinding>, Vec<Unassessed>) {
    let mut findings = Vec::new();
    let mut unassessed = Vec::new();
    for package in packages {
        if package.is_git {
            unassessed.push(Unassessed {
                package: package.name.clone(),
                set: package.set.clone(),
                reason: REASON_GIT,
            });
            continue;
        }
        if package.is_private {
            unassessed.push(Unassessed {
                package: package.name.clone(),
                set: package.set.clone(),
                reason: REASON_PRIVATE,
            });
            continue;
        }
        for advisory in advisories {
            if advisory.set != package.set
                || !same_package(&package.set, &advisory.package, &package.name)
            {
                continue;
            }
            if advisory.id.trim().is_empty() {
                continue;
            }
            let scope = if package.set == "ruby" {
                ruby_assess(
                    &advisory.versions,
                    &package.version,
                    package.platform.as_deref(),
                )
            } else {
                version_assess(&package.set, &advisory.versions, &package.version)
            };
            match scope {
                VersionScope::Unaffected => continue,
                VersionScope::Incomplete => {
                    unassessed.push(Unassessed {
                        package: package.name.clone(),
                        set: package.set.clone(),
                        reason: REASON_VERSION_SYNTAX,
                    });
                    continue;
                }
                VersionScope::Affected => {}
            }
            let severity = canonical_severity(&advisory.severity);
            findings.push(VulnFinding {
                advisory: advisory.id.clone(),
                package: package.name.clone(),
                version: match package.platform {
                    Some(ref platform) => format!("{}-{platform}", package.version),
                    None => package.version.clone(),
                },
                set: package.set.clone(),
                level: normalize_level(&severity),
                severity,
                fixed: advisory.fixed.clone(),
                kind: advisory.kind,
            });
        }
    }
    findings.sort_by(|left, right| {
        (&left.set, &left.package, &left.advisory).cmp(&(
            &right.set,
            &right.package,
            &right.advisory,
        ))
    });
    unassessed.sort_by(|left, right| (&left.set, &left.package).cmp(&(&right.set, &right.package)));
    unassessed.dedup();
    (findings, unassessed)
}

#[must_use]
/// Apply exceptions.
#[inline]
pub fn apply_exceptions(
    findings: &[VulnFinding],
    exceptions: &[RiskException],
    today: &str,
) -> (Vec<VulnFinding>, Vec<ExceptionProblem>) {
    let mut problems = Vec::new();
    let mut valid: Vec<&RiskException> = Vec::new();
    for exception in exceptions {
        match validate_exception(exception, today) {
            Ok(()) => valid.push(exception),
            Err(problem) => problems.push(problem),
        }
    }
    let finding_refs: Vec<FindingRef> = findings
        .iter()
        .map(|finding| FindingRef {
            advisory: finding.advisory.clone(),
            package: package_identity(&finding.set, &finding.package),
        })
        .collect();
    let mut active: Vec<&RiskException> = Vec::new();
    for exception in valid {
        let mut canonical = exception.clone();
        canonical.package = package_identity(&exception.set, &exception.package);
        match exception::check_applies(&canonical, &finding_refs) {
            Ok(()) => active.push(exception),
            Err(problem) => problems.push(problem),
        }
    }
    let unexempted: Vec<VulnFinding> = findings
        .iter()
        .filter(|finding| {
            !active.iter().any(|exception| {
                exception.advisory == finding.advisory
                    && same_package(&finding.set, &exception.package, &finding.package)
                    && version_affected(&finding.set, &exception.versions, &finding.version)
                    && check_expiry(&exception.expires, today).is_ok()
            })
        })
        .cloned()
        .collect();
    (unexempted, problems)
}
