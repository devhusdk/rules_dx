use crate::edit::request::EditError;
use crate::edit::request::WidenVersion;
use dx_module_bazel::ModuleError;
use dx_module_bazel::ModuleFile;
use dx_module_bazel::Value;

pub(crate) fn plan_bazelversion(
    content: &str,
    version: &WidenVersion,
) -> Result<String, EditError> {
    let new = match *version {
        WidenVersion::Semver(ref semver) => semver.to_string(),
        WidenVersion::GitTag(_)
        | WidenVersion::GitCommit(_)
        | WidenVersion::Gem(_)
        | WidenVersion::Cpan(_)
        | WidenVersion::Opam(_)
        | WidenVersion::Release(_)
        | WidenVersion::Digest(_) => {
            return Err(EditError::UnsupportedManifest {
                manifest: ".bazelversion".to_owned(),
                reason: "expected exact semver".to_owned(),
            });
        }
    };
    let trimmed = content.trim();
    if trimmed.is_empty() || trimmed.contains('\n') {
        return Err(EditError::UnsupportedManifest {
            manifest: ".bazelversion".to_owned(),
            reason: "expected one single-line version".to_owned(),
        });
    }
    let newline = content.ends_with('\n');
    if newline {
        Ok(format!("{new}\n"))
    } else {
        Ok(new)
    }
}

pub(crate) fn plan_module_bazel(
    content: &str,
    package: &str,
    version: &WidenVersion,
) -> Result<String, EditError> {
    let new = match *version {
        WidenVersion::Semver(ref semver) => semver.to_string(),
        WidenVersion::GitTag(_)
        | WidenVersion::GitCommit(_)
        | WidenVersion::Gem(_)
        | WidenVersion::Cpan(_)
        | WidenVersion::Opam(_)
        | WidenVersion::Release(_)
        | WidenVersion::Digest(_) => {
            return Err(EditError::UnsupportedManifest {
                manifest: "MODULE.bazel".to_owned(),
                reason: "expected exact semver".to_owned(),
            });
        }
    };
    let module = ModuleFile::parse(content).map_err(module_error(package))?;
    let with_override = match module.set_override_version(package, &new) {
        Ok(edited) => ModuleFile::parse(&edited).map_err(module_error(package))?,
        Err(ModuleError::OverrideNotFound { .. } | ModuleError::OverrideMissingVersion { .. }) => {
            module
        }
        Err(other) => return Err(module_error(package)(other)),
    };
    with_override
        .set_bazel_dep_version(package, &new)
        .map_err(module_error(package))
}

pub(crate) fn plan_oci_pull(
    content: &str,
    package: &str,
    version: &WidenVersion,
) -> Result<String, EditError> {
    let WidenVersion::Digest(ref digest) = *version else {
        return Err(EditError::UnsupportedManifest {
            manifest: "MODULE.bazel".to_owned(),
            reason: "expected a sha256 digest".to_owned(),
        });
    };
    let module = ModuleFile::parse(content).map_err(module_error(package))?;
    let pulls: Vec<_> = module
        .calls_named("oci.pull")
        .filter(|call| call.str("name") == Some(package))
        .collect();
    let call = match *pulls.as_slice() {
        [] => {
            return Err(EditError::NotFound {
                manifest: "MODULE.bazel".to_owned(),
                package: package.to_owned(),
            });
        }
        [call] => call,
        ref many => {
            return Err(EditError::Ambiguous {
                manifest: "MODULE.bazel".to_owned(),
                package: package.to_owned(),
                count: many.len(),
            });
        }
    };
    let Some(literal) = call.arg("digest").and_then(|arg| match *arg {
        Value::Str(ref literal) => Some(literal),
        Value::Computed { .. }
        | Value::Dict(_)
        | Value::Ident(_)
        | Value::Int(_)
        | Value::List(_) => None,
    }) else {
        return Err(EditError::UnsupportedManifest {
            manifest: "MODULE.bazel".to_owned(),
            reason: format!("oci.pull {package} has no literal digest"),
        });
    };
    module
        .replace(literal, digest)
        .map_err(module_error(package))
}

fn module_error(package: &str) -> impl Fn(ModuleError) -> EditError + '_ {
    move |error| match error {
        ModuleError::NotFound { .. } => EditError::NotFound {
            manifest: "MODULE.bazel".to_owned(),
            package: package.to_owned(),
        },
        ModuleError::Ambiguous { count, .. } => EditError::Ambiguous {
            manifest: "MODULE.bazel".to_owned(),
            package: package.to_owned(),
            count,
        },
        other @ (ModuleError::Syntax { .. }
        | ModuleError::StarlarkSyntax { .. }
        | ModuleError::ComputedName { .. }
        | ModuleError::MissingVersion { .. }
        | ModuleError::ComputedVersion { .. }
        | ModuleError::ComputedArtifacts { .. }
        | ModuleError::ComputedCargoHub { .. }
        | ModuleError::ComputedMavenHub { .. }
        | ModuleError::ComputedHub { .. }
        | ModuleError::UnsafeString { .. }
        | ModuleError::AlreadyDeclared { .. }
        | ModuleError::NoInsertPoint { .. }
        | ModuleError::OverrideNotFound { .. }
        | ModuleError::OverrideAmbiguous { .. }
        | ModuleError::OverrideComputedName { .. }
        | ModuleError::OverrideMissingVersion { .. }
        | ModuleError::OverrideComputedVersion { .. }
        | ModuleError::ItemNotListed { .. }) => EditError::UnsupportedManifest {
            manifest: "MODULE.bazel".to_owned(),
            reason: other.to_string(),
        },
    }
}

pub(crate) fn plan_maven_module_bazel(
    manifest: &str,
    content: &str,
    package: &str,
    version: &WidenVersion,
    install: Option<&str>,
) -> Result<String, EditError> {
    let new = match *version {
        WidenVersion::Semver(ref semver) => semver.to_string(),
        WidenVersion::GitTag(_)
        | WidenVersion::GitCommit(_)
        | WidenVersion::Gem(_)
        | WidenVersion::Cpan(_)
        | WidenVersion::Opam(_)
        | WidenVersion::Release(_)
        | WidenVersion::Digest(_) => {
            return Err(EditError::UnsupportedManifest {
                manifest: manifest.to_owned(),
                reason: "expected exact semver".to_owned(),
            });
        }
    };
    let module = ModuleFile::parse(content).map_err(module_error(package))?;
    let artifacts = install
        .map_or_else(
            || module.maven_artifacts(),
            |selected| module.maven_artifacts_of(selected),
        )
        .map_err(module_error(package))?;
    let mut selected = Vec::new();
    for literal in artifacts {
        let parts: Vec<&str> = literal.value.split(':').collect();
        let identity = matches!(parts.as_slice(), [group, artifact, ..] if format!("{group}:{artifact}") == package);
        if !identity {
            continue;
        }
        if !(3_usize..=5_usize).contains(&parts.len())
            || parts.iter().any(|part| part.trim().is_empty())
        {
            return Err(EditError::UnsupportedManifest {
                manifest: manifest.to_owned(),
                reason: format!("malformed Maven coordinate {:?}", literal.value),
            });
        }
        selected.push((literal, parts));
    }
    match *selected.as_slice() {
        [] => Err(EditError::NotFound {
            manifest: manifest.to_owned(),
            package: package.to_owned(),
        }),
        [(literal, ref parts)] => {
            let Some((_, kept)) = parts.split_last() else {
                return Err(EditError::UnsupportedManifest {
                    manifest: manifest.to_owned(),
                    reason: format!("{package:?} has no version"),
                });
            };
            let mut next = kept.join(":");
            next.push(':');
            next.push_str(&new);
            module
                .replace(literal, &next)
                .map_err(module_error(package))
        }
        ref many => Err(EditError::Ambiguous {
            manifest: manifest.to_owned(),
            package: package.to_owned(),
            count: many.len(),
        }),
    }
}
