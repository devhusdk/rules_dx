use crate::audit_error::AuditError;
use dx_audit::license_expr::Tier;
use dx_audit::license_policy;
use dx_audit::license_policy::LicensePolicy;
use dx_exec_core::audit_policy::read_policy_text;
use dx_output::Severity;
use dx_output::Threshold;
use std::path::Path;

#[inline]
pub fn load_license_policy(workspace: &Path) -> Result<LicensePolicy, AuditError> {
    let text = read_policy_text(workspace, "license.toml")?;
    license_policy::load_licenses(text.as_deref())
        .map_err(|error| AuditError::LicenseInvalid { error })
}

#[inline]
#[must_use]
pub fn tier_for_roots(policy: &LicensePolicy, roots: &[String]) -> Tier {
    for root in roots {
        if policy.distribution.tier_of(root) == Tier::Distributed {
            return Tier::Distributed;
        }
    }
    Tier::Internal
}

pub(crate) fn severity_for_level(level: &str) -> Severity {
    match level {
        "warning" => Severity::Warning,
        "info" => Severity::Info,
        _ => Severity::Error,
    }
}

pub(crate) fn meets_audit_threshold(level: &str, fail_on: Threshold) -> bool {
    let severity = severity_for_level(level);
    dx_output::meets_threshold(severity, fail_on)
}

pub(crate) fn coverage_detail(base: String, uncovered: &[&str]) -> String {
    if uncovered.is_empty() {
        return base;
    }
    format!("{base}; no advisory coverage for {}", uncovered.join(", "))
}
