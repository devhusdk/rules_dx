//! Audit library.
#![deny(
    clippy::indexing_slicing,
    clippy::panic,
    clippy::print_stderr,
    clippy::print_stdout,
    clippy::string_slice
)]

#[cfg(test)]
macro_rules! key_names {
    ($ty:path { $($field:ident),+ $(,)? }) => {{
        let _every_field_is_listed = |value: $ty| {
            let $ty { $($field: _),+ } = value;
        };
        vec![$(stringify!($field)),+]
    }};
}

extern crate alloc;

use dx_process as _;

/// The advisory module.
pub mod advisory;
/// The advisory fetch module.
pub mod advisory_fetch;
/// The backend module.
pub mod backend;
mod base;
/// The config schema module.
pub mod config_schema;
/// The exception module.
pub mod exception;
/// The image scan module.
pub mod image_scan;
/// The license expr module.
pub mod license_expr;
/// The license notice module.
pub mod license_notice;
/// The license policy module.
pub mod license_policy;
/// The locks module.
pub mod locks;
/// The notice manifest module.
pub mod notice_manifest;
/// The outcome module.
pub mod outcome;
/// The secrets module.
pub mod secrets;
/// The vuln module.
pub mod vuln;

/// The security family.
pub const SECURITY_FAMILY: &str = "security";
/// The license family.
pub const LICENSE_FAMILY: &str = "license";

/// The default scope.
pub const DEFAULT_SCOPE: &str = "//...";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
/// The audit family enum.
pub enum AuditFamily {
    /// The license variant.
    License,
    /// The security variant.
    Security,
}

impl AuditFamily {
    #[must_use]
    /// Views as str.
    #[inline]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Security => SECURITY_FAMILY,
            Self::License => LICENSE_FAMILY,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
/// The audit scope enum.
pub enum AuditScope {
    /// The default variant.
    Default,
    /// The only variant.
    Only(
        /// The only value.
        Vec<String>,
    ),
}

#[derive(Clone, Debug, Eq, PartialEq)]
/// The audit request type.
pub struct AuditRequest {
    /// The families.
    pub families: Vec<AuditFamily>,
    /// The scope.
    pub scope: AuditScope,
}

impl AuditRequest {
    #[must_use]
    /// Effective scopes.
    #[inline]
    pub fn effective_scopes(&self) -> Vec<String> {
        match self.scope {
            AuditScope::Default => vec![DEFAULT_SCOPE.to_owned()],
            AuditScope::Only(ref scopes) => scopes.clone(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn family_spellings_are_frozen() {
        assert_eq!(AuditFamily::Security.as_str(), "security");
        assert_eq!(AuditFamily::License.as_str(), "license");
    }

    #[test]
    fn default_scope_applies_only_without_an_explicit_scope() {
        let bare = AuditRequest {
            families: vec![AuditFamily::Security],
            scope: AuditScope::Default,
        };
        assert_eq!(bare.effective_scopes(), vec!["//...".to_owned()]);
        let scoped = AuditRequest {
            families: vec![AuditFamily::Security],
            scope: AuditScope::Only(vec!["//services/payments/...".to_owned()]),
        };
        assert_eq!(
            scoped.effective_scopes(),
            vec!["//services/payments/...".to_owned()]
        );
        let nothing = AuditRequest {
            families: vec![AuditFamily::Security],
            scope: AuditScope::Only(Vec::new()),
        };
        assert_eq!(nothing.effective_scopes(), Vec::<String>::new());
    }
}
