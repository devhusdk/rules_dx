use dx_error::{DxError, Location};
use dx_module_bazel::ModuleFile;
use std::path::Path;

use super::source::read;

pub(super) fn main_repo_names(workspace: &Path) -> Result<Vec<String>, DxError> {
    let Some(source) = read(workspace, "MODULE.bazel")? else {
        return Ok(Vec::new());
    };
    let file = ModuleFile::parse(&source).map_err(|error| {
        DxError::failure(format!("MODULE.bazel: {error}"))
            .with_location(Some(Location::new("MODULE.bazel").with_line(error.line())))
    })?;
    Ok(own_names(&file))
}

fn own_names(file: &ModuleFile) -> Vec<String> {
    file.calls_named("module")
        .flat_map(|call| [call.str("name"), call.str("repo_name")])
        .flatten()
        .map(str::to_owned)
        .collect()
}
