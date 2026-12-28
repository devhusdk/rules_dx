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
    let new = version
        .exact()
        .ok_or_else(|| EditError::UnsupportedManifest {
            manifest: "MODULE.bazel".to_owned(),
            reason: "expected an exact version".to_owned(),
        })?;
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
        | ModuleError::ComputedRepoName { .. }
        | ModuleError::HiddenRepo { .. }
        | ModuleError::InvalidRepoName { .. }
        | ModuleError::ComputedVersion { .. }
        | ModuleError::ComputedCargoHub { .. }
        | ModuleError::ComputedMavenHub { .. }
        | ModuleError::ComputedMavenRepositories { .. }
        | ModuleError::ComputedHub { .. }
        | ModuleError::ComputedIgnore { .. }
        | ModuleError::IgnorePattern { .. }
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
