use crate::DepcheckError;
use regex::Regex;
use std::path::Path;

pub(crate) fn declares(path: &Path) -> Result<bool, DepcheckError> {
    let text = dx_conflict::read_to_string(path).map_err(DepcheckError::ManifestIo)?;
    let reference = Regex::new("'(br|ts)[:/]").map_err(DepcheckError::ManifestRegex)?;
    Ok(text
        .lines()
        .any(|line| !line.trim_start().starts_with("//") && reference.is_match(line)))
}
