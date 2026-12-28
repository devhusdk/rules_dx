use super::{EditError, WidenVersion};
use alloc::collections::BTreeSet;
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
        return Err(unsupported("expected a version number".to_owned()));
    };
    let read = format
        .read(content)
        .map_err(|error| unsupported(error.to_string()))?;
    let listed: Vec<_> = read
        .dependencies
        .iter()
        .filter(|dependency| {
            format.same_name(&dependency.name, package)
                && !format.is_set_elsewhere(&dependency.requirement)
        })
        .collect();
    let mut wanted = BTreeSet::new();
    for dependency in &listed {
        let requirement = format
            .moved(&dependency.requirement, &new)
            .ok_or_else(|| {
                unsupported(format!(
                    "line {}: the version of `{package}` is `{}`; dx can change one version, such as `1.2`",
                    dependency.line, dependency.requirement
                ))
            })?;
        let name = listed
            .iter()
            .map(|other| &other.name)
            .find(|other| format.same_name(other, &dependency.name));
        let _is_new = wanted.insert((name.unwrap_or(&dependency.name), requirement));
    }
    let count = wanted.len();
    let Some((name, requirement)) = wanted.pop_first() else {
        return Err(EditError::NotFound {
            manifest: manifest.to_owned(),
            package: package.to_owned(),
        });
    };
    if count > 1 {
        return Err(EditError::Ambiguous {
            manifest: manifest.to_owned(),
            package: package.to_owned(),
            count,
        });
    }
    format
        .set_requirement(content, name, &requirement)
        .map_err(|error| unsupported(error.to_string()))
}
