use dx_error::DxError;
use dx_gemfile::Gemfile;
use dx_manifest::{Format as _, NORMAL, New};
use dx_merge::block::eol;

fn splice(content: &str, at: usize, text: &str) -> Result<String, DxError> {
    let (before, after) = content
        .split_at_checked(at)
        .ok_or_else(|| DxError::failure("edit offset is out of range"))?;
    Ok([before, text, after].concat())
}

pub(super) fn insert_gem(content: &str, package: &str, version: &str) -> Result<String, DxError> {
    let mut parts = version.split('.');
    let requirement = match (parts.next(), parts.next()) {
        (Some(major), Some(minor)) => format!("{major}.{minor}"),
        (Some(major), None) => major.to_owned(),
        _ => return Err(DxError::failure("empty gem version")),
    };
    let new = New {
        group: NORMAL,
        name: package,
        requirement: &format!("~> {requirement}"),
    };
    Gemfile
        .add(content, &new)
        .map_err(|error| DxError::failure(error.to_string()))
}
