use crate::exception::{ExceptionTarget, RiskException};
use crate::vuln::{Advisory, AdvisoryKind, LockedPackage};

mod aliases;
mod exceptions;
mod incomplete;
mod matching;
mod maven;
mod nuget;
mod osv_projection;
mod pypi;
mod ruby;
mod scopes;

pub(super) fn advisory(set: &str, id: &str, package: &str, versions: &str) -> Advisory {
    Advisory {
        aliases: Vec::new(),
        fixed: vec![],
        id: id.to_owned(),
        kind: AdvisoryKind::default(),
        package: package.to_owned(),
        set: set.to_owned(),
        severity: "medium".to_owned(),
        versions: versions.to_owned(),
    }
}

pub(super) fn exception(set: &str, advisory: &str, package: &str, versions: &str) -> RiskException {
    RiskException {
        advisory: advisory.to_owned(),
        expires: "2027-03-01".to_owned(),
        line: 0,
        package: package.to_owned(),
        reason: "Accepted for this release.".to_owned(),
        target: ExceptionTarget::Set(set.to_owned()),
        versions: versions.to_owned(),
    }
}

pub(super) fn packages() -> Vec<LockedPackage> {
    vec![
        LockedPackage::new("cargo", "serde", "1.0.100"),
        LockedPackage::new("npm", "react", "18.2.0"),
    ]
}

pub(super) fn advisories() -> Vec<Advisory> {
    vec![
        Advisory {
            aliases: Vec::new(),
            fixed: vec!["1.0.150".to_owned()],
            severity: "high".to_owned(),
            ..advisory("cargo", "GHSA-aaaa-bbbb-cccc", "serde", ">=1.0.0, <1.0.150")
        },
        Advisory {
            aliases: Vec::new(),
            severity: String::new(),
            ..advisory("npm", "GHSA-nofix-0000", "react", ">=18.0.0, <18.3.0")
        },
    ]
}
