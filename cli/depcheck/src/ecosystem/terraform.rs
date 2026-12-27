use crate::DepcheckError;
use std::path::Path;

pub(crate) fn declares(manifest: &Path) -> Result<bool, DepcheckError> {
    let folder = manifest.parent().unwrap_or_else(|| Path::new("."));
    terraform_lock::read_requirements(folder)
        .map(|wanted| !wanted.is_empty())
        .map_err(|error| DepcheckError::ManifestParse(error.to_string()))
}
