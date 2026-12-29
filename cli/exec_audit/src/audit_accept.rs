use dx_atomic_fs::path_io::read_to_string_if_exists;
use dx_audit::exception::{ExceptionProblem, ExceptionTarget, PackageTarget, check_expiry};
use dx_audit::vuln;
use dx_audit_schema::ConfigSchema;
use dx_error::code::ErrorCode;
use dx_error::{DxError, Location};
use dx_update::accept;
use dx_update::accept::Entry;
use std::fs;
use std::io;
use std::path::Path;

const OWNER_NOTE: &str =
    "# dx: yours to edit; `dx security --accept` and `dx license --accept` append here";

pub(super) struct VulnCandidate {
    pub advisory: String,
    pub aliases: Vec<String>,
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

#[derive(Debug, Clone)]
pub(super) struct Rejected {
    pub code: ErrorCode,
    pub error: DxError,
}

impl From<DxError> for Rejected {
    fn from(error: DxError) -> Self {
        Self {
            code: ErrorCode::InvalidArguments,
            error,
        }
    }
}

pub(super) struct Acceptance<'input> {
    pub incomplete: Option<Rejected>,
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

    fn unmatched(&self, problem: String) -> Rejected {
        match self.incomplete {
            Some(ref rejected) => Rejected {
                code: rejected.code,
                error: rejected
                    .error
                    .reworded(format!("{}\n{problem}", rejected.error.message())),
            },
            None => DxError::usage(problem).into(),
        }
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
    packages: &[PackageTarget],
) -> Result<Vec<String>, Rejected> {
    accept.check()?;
    let mut entries: Vec<Entry> = Vec::new();
    let mut lines: Vec<String> = Vec::new();
    for spec in accept.specs {
        if let Some(name) = spec.strip_prefix("package:") {
            let target = packages
                .iter()
                .find(|target| target.label() == name)
                .ok_or_else(|| {
                    accept.unmatched(format!(
                        "--accept {spec} matches no package from outside a registry"
                    ))
                })?;
            entries.push(Entry {
                table: "exception",
                identity: target
                    .fields()
                    .into_iter()
                    .map(|(key, value)| (key, value.to_owned()))
                    .collect(),
                rest: accept.rest(),
            });
            lines.push(format!("accepted {name}"));
            continue;
        }
        let (advisory, package) = match spec.split_once(':') {
            Some((advisory, package)) => (advisory, Some(package)),
            None => (spec.as_str(), None),
        };
        let mut matched = false;
        for candidate in candidates.iter().filter(|candidate| {
            (candidate.advisory == advisory
                || candidate.aliases.iter().any(|alias| alias == advisory))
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
            return Err(accept.unmatched(format!("--accept {spec} matches no finding")));
        }
    }
    write_entries(workspace, &dx_audit_schema::SECURITY, &entries)?;
    Ok(lines)
}

pub(super) fn accept_license(
    workspace: &Path,
    accept: &Acceptance<'_>,
    candidates: &[LicenseCandidate],
) -> Result<Vec<String>, Rejected> {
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
            return Err(accept.unmatched(format!("--accept {spec} matches no finding")));
        }
    }
    write_entries(workspace, &dx_audit_schema::LICENSE, &entries)?;
    Ok(lines)
}

fn write_entries(
    workspace: &Path,
    schema: &ConfigSchema,
    entries: &[Entry],
) -> Result<(), DxError> {
    let rel = schema.config;
    let place = || Some(Location::new(rel));
    let path = workspace.join(rel);
    let text = read_to_string_if_exists(&path)
        .map_err(io::Error::from)
        .map_err(|error| DxError::from_io(error.to_string(), &error).with_location(place()))?;
    let header = format!("{OWNER_NOTE}\n{}", schema.directive());
    let updated = accept::append_entries(text.as_deref(), &header, entries)
        .map_err(|error| error.with_context(rel).with_location(place()))?;
    if let Some(text_out) = updated {
        if schema.named_in(&text_out) {
            write_file(workspace, &schema.path(), schema.text)?;
        }
        write_file(workspace, rel, &text_out)?;
    }
    Ok(())
}

fn write_file(workspace: &Path, rel: &str, text: &str) -> Result<(), DxError> {
    let path = workspace.join(rel);
    path.parent()
        .map_or(Ok(()), fs::create_dir_all)
        .and_then(|()| dx_atomic_fs::write_user_file(&path, text.as_bytes()))
        .map_err(|error| {
            DxError::from_io(format!("could not write {rel}: {error}"), &error)
                .with_location(Some(Location::new(rel)))
        })
}

#[cfg(test)]
mod tests {
    use super::write_entries;
    use dx_audit_schema::{ALL, SECURITY};
    use dx_error::{ErrorKind, Location};
    use dx_update::accept::Entry;
    use std::fs;

    #[test]
    fn an_accept_file_that_cannot_be_read_is_an_error() {
        let scratch = dx_test_scratch::tempdir("audit-accept-");
        let path = scratch.path().join("security.toml");
        fs::create_dir_all(&path).expect("a directory as the accept file");
        let error = write_entries(scratch.path(), &SECURITY, &[]).expect_err("unreadable");
        assert_eq!(error.kind(), ErrorKind::Infra);
        assert_eq!(error.location(), Some(&Location::new("security.toml")));
        assert!(
            error
                .message()
                .starts_with(&format!("cannot read {}: ", path.display())),
            "{error}"
        );
    }

    #[test]
    fn accepting_writes_the_schema_that_the_file_names() {
        let entry = [Entry {
            table: "exception",
            identity: vec![("package", "p".to_owned())],
            rest: Vec::new(),
        }];
        for schema in ALL {
            for (before, named) in [
                (None, true),
                (Some(format!("{}\n", schema.directive())), true),
                (Some("#:schema ./own.json\n".to_owned()), false),
                (Some("# no schema\n".to_owned()), false),
            ] {
                let scratch = dx_test_scratch::tempdir("audit-accept-");
                let config = scratch.path().join(schema.config);
                if let Some(ref text) = before {
                    fs::write(&config, text).expect("config");
                }
                write_entries(scratch.path(), schema, &entry).expect("accepted");
                let after = fs::read_to_string(&config).expect("config");
                assert!(
                    after.starts_with(before.as_deref().unwrap_or_default()),
                    "{after}"
                );
                assert_eq!(schema.named_in(&after), named, "{after}");
                let written = fs::read_to_string(scratch.path().join(schema.path())).ok();
                assert_eq!(written.as_deref(), named.then_some(schema.text), "{after}");
            }
        }
    }
}
