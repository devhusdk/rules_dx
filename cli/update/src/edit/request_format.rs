use super::{EditError, WidenVersion};
use dx_manifest::Format;

pub(super) fn plan_requirement(
    format: &dyn Format,
    manifest: &str,
    content: &str,
    package: &str,
    version: &WidenVersion,
) -> Result<String, EditError> {
    let unsupported = |reason: String| EditError::UnsupportedManifest {
        manifest: manifest.to_owned(),
        reason,
    };
    let Some(new) = version.exact() else {
        return Err(unsupported("expected exact semver".to_owned()));
    };
    let is_declared = format
        .declares(content, package)
        .map_err(|error| unsupported(error.to_string()))?;
    if !is_declared {
        return Err(EditError::NotFound {
            manifest: manifest.to_owned(),
            package: package.to_owned(),
        });
    }
    format
        .set_requirement(content, package, &format.requirement(&new))
        .map_err(|error| unsupported(error.to_string()))
}
