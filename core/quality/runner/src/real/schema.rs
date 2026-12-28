use quality_preflight::buf_preflight;

use super::{Path, PathBuf, RunnerError, execution};
use quality_exec_schema::schema::EXECROOT;

use std::path;

pub(super) fn schema_parser(tool_id: &str, capability: &str) -> String {
    if capability == "typecheck" {
        format!("{tool_id}_errors")
    } else {
        tool_id.to_owned()
    }
}

pub(super) fn check_buf_config(tool_id: &str, text: &str) -> Result<(), RunnerError> {
    buf_preflight::check_config(text).map_err(|err| execution(tool_id, err))
}

pub(super) fn buf_module_paths(tool_id: &str, text: &str) -> Result<Vec<String>, RunnerError> {
    buf_preflight::module_paths(text).map_err(|err| execution(tool_id, err))
}

pub(super) fn module_of<'a>(
    modules: &'a [String],
    workspace: &str,
    imports: &[(&str, &Path, Vec<u8>)],
) -> Option<&'a String> {
    modules.iter().find(|module| {
        workspace
            .strip_prefix(module.as_str())
            .and_then(|rest| rest.strip_prefix('/'))
            .is_some_and(|rest| imports.iter().any(|import| import.0 == rest))
    })
}

pub(super) fn breaking_image(
    tool_id: &str,
    tool: &super::RealTool,
) -> Result<Option<PathBuf>, RunnerError> {
    let Some(image) = tool
        .extra_env
        .iter()
        .find(|entry| entry.0 == "DX_BUF_BREAKING_AGAINST")
        .map(|entry| entry.1.as_str())
    else {
        return Ok(None);
    };
    if image.starts_with(EXECROOT) {
        return Ok(Some(PathBuf::from(image)));
    }
    path::absolute(image)
        .map(Some)
        .map_err(|err| execution(tool_id, format!("resolve base image {image}: {err}")))
}

pub(super) fn matching_import(
    workspace: &str,
    bytes: &[u8],
    candidates: &[(&str, &Path, Vec<u8>)],
) -> Option<PathBuf> {
    let name = Path::new(workspace).file_name();
    let same: Vec<&(&str, &Path, Vec<u8>)> = candidates
        .iter()
        .filter(|candidate| Path::new(candidate.0).file_name() == name && candidate.2 == bytes)
        .collect();
    same.iter()
        .find(|candidate| workspace.ends_with(candidate.0))
        .or_else(|| same.first())
        .map(|candidate| candidate.1.to_path_buf())
}
