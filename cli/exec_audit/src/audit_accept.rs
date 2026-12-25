use dx_atomic_fs::path_io::read_to_string_if_exists;
use dx_audit::exception::{ExceptionProblem, ExceptionTarget, UncoveredTarget, check_expiry};
use dx_audit::vuln;
use dx_error::{DxError, Location};
use dx_update::accept;
use dx_update::accept::Entry;
use std::io;
use std::path::Path;

const OWNER_NOTE: &str =
    "# dx: yours to edit; `dx security --accept` and `dx license --accept` append here";
const SECURITY_SCHEMA: &str =
    "#:schema https://github.com/devhusdk/rules_dx/releases/latest/download/security.schema.json";
const LICENSE_SCHEMA: &str =
    "#:schema https://github.com/devhusdk/rules_dx/releases/latest/download/license.schema.json";

pub(super) struct VulnCandidate {
    pub advisory: String,
    pub lock_set: String,
    pub package: String,
    pub target: ExceptionTarget,
    pub version: String,
}

pub(super) struct LicenseCandidate {
    pub license: String,
    pub family: String,
    pub package: String,
    pub version: String,
}

pub(super) struct Acceptance<'input> {
    pub expires: &'input str,
    pub reason: &'input str,
    pub specs: &'input [String],
    pub today: &'input str,
}

impl Acceptance<'_> {
    fn check(&self) -> Result<(), DxError> {
        let checked = if self.reason.trim().is_empty() {
            Err(ExceptionProblem::MissingField { field: "reason" })
        } else {
            check_expiry(self.expires, self.today)
        };
        checked.map_err(|problem| DxError::usage(format!("--accept: {problem}")))
    }

    fn rest(&self) -> Vec<(&'static str, String)> {
        vec![
            ("reason", self.reason.to_owned()),
            ("expires", self.expires.to_owned()),
        ]
    }
}

pub(super) fn accept_security(
    workspace: &Path,
    accept: &Acceptance<'_>,
    candidates: &[VulnCandidate],
    uncovered: &[UncoveredTarget],
) -> Result<Vec<String>, DxError> {
    accept.check()?;
    let mut entries: Vec<Entry> = Vec::new();
    let mut lines: Vec<String> = Vec::new();
    for spec in accept.specs {
        if let Some(name) = spec.strip_prefix("uncovered:") {
            let target = uncovered
                .iter()
                .find(|target| target.label() == name)
                .ok_or_else(|| {
                    DxError::usage(format!(
                        "--accept {spec} matches no uncovered set, package, hub or file"
                    ))
                })?;
            entries.push(Entry {
                table: "uncovered",
                identity: target
                    .fields()
                    .into_iter()
                    .map(|(key, value)| (key, value.to_owned()))
                    .collect(),
                rest: accept.rest(),
            });
            lines.push(format!("accepted uncovered {name}"));
            continue;
        }
        let (advisory, package) = match spec.split_once(':') {
            Some((advisory, package)) => (advisory, Some(package)),
            None => (spec.as_str(), None),
        };
        let mut matched = false;
        for candidate in candidates.iter().filter(|candidate| {
            candidate.advisory == advisory
                && package.is_none_or(|name| candidate.package.eq_ignore_ascii_case(name))
        }) {
            matched = true;
            let (key, target) = candidate.target.entry();
            entries.push(Entry {
                table: "exception",
                identity: vec![
                    ("advisory", candidate.advisory.clone()),
                    ("package", candidate.package.clone()),
                    (key, target.to_owned()),
                    (
                        "versions",
                        vuln::exact_scope(&candidate.lock_set, &candidate.version),
                    ),
                ],
                rest: accept.rest(),
            });
            lines.push(format!(
                "accepted {} on {}@{}",
                candidate.advisory, candidate.package, candidate.version
            ));
        }
        if !matched {
            return Err(DxError::usage(format!(
                "--accept {spec} matches no finding"
            )));
        }
    }
    write_entries(workspace, "security.toml", SECURITY_SCHEMA, &entries)?;
    Ok(lines)
}

pub(super) fn accept_license(
    workspace: &Path,
    accept: &Acceptance<'_>,
    candidates: &[LicenseCandidate],
) -> Result<Vec<String>, DxError> {
    accept.check()?;
    let mut entries: Vec<Entry> = Vec::new();
    let mut lines: Vec<String> = Vec::new();
    for spec in accept.specs {
        let mut matched = false;
        for candidate in candidates
            .iter()
            .filter(|candidate| &candidate.package == spec)
        {
            matched = true;
            entries.push(Entry {
                table: "exception",
                identity: vec![
                    ("package", candidate.package.clone()),
                    ("family", candidate.family.clone()),
                    ("license", candidate.license.clone()),
                    (
                        "versions",
                        vuln::exact_scope(&candidate.family, &candidate.version),
                    ),
                ],
                rest: accept.rest(),
            });
            lines.push(format!(
                "accepted {} on {}@{}",
                candidate.license, candidate.package, candidate.version
            ));
        }
        if !matched {
            return Err(DxError::usage(format!(
                "--accept {spec} matches no finding"
            )));
        }
    }
    write_entries(workspace, "license.toml", LICENSE_SCHEMA, &entries)?;
    Ok(lines)
}

fn write_entries(
    workspace: &Path,
    rel: &str,
    header: &str,
    entries: &[Entry],
) -> Result<(), DxError> {
    let place = || Some(Location::new(rel));
    let path = workspace.join(rel);
    let text = read_to_string_if_exists(&path)
        .map_err(io::Error::from)
        .map_err(|error| DxError::from_io(error.to_string(), &error).with_location(place()))?;
    let noted_header = format!("{OWNER_NOTE}\n{header}");
    let updated = accept::append_entries(text.as_deref(), &noted_header, entries)
        .map_err(|error| error.with_context(rel).with_location(place()))?;
    if let Some(text_out) = updated {
        dx_atomic_fs::write_atomic(&path, text_out.as_bytes()).map_err(|error| {
            DxError::from_io(format!("could not write {rel}: {error}"), &error)
                .with_location(place())
        })?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{SECURITY_SCHEMA, write_entries};
    use dx_error::{ErrorKind, Location};
    use std::fs;

    #[test]
    fn an_accept_file_that_cannot_be_read_is_an_error() {
        let scratch = dx_test_scratch::tempdir("audit-accept-");
        let path = scratch.path().join("security.toml");
        fs::create_dir_all(&path).expect("a directory as the accept file");
        let error = write_entries(scratch.path(), "security.toml", SECURITY_SCHEMA, &[])
            .expect_err("unreadable");
        assert_eq!(error.kind(), ErrorKind::Infra);
        assert_eq!(error.location(), Some(&Location::new("security.toml")));
        assert!(
            error
                .message()
                .starts_with(&format!("cannot read {}: ", path.display())),
            "{error}"
        );
    }
}
