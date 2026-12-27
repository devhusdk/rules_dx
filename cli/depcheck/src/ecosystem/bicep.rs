use crate::DepcheckError;
use dx_lockfiles::bicep::strings;
use std::path::Path;

pub(crate) fn declares(path: &Path) -> Result<bool, DepcheckError> {
    let text = dx_conflict::read_to_string(path).map_err(DepcheckError::ManifestIo)?;
    Ok(strings(&text)
        .map_err(DepcheckError::ManifestFile)?
        .iter()
        .any(|value| {
            ["br:", "br/", "ts:", "ts/"]
                .iter()
                .any(|scheme| value.starts_with(scheme))
        }))
}
