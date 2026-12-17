use std::path::{Path, PathBuf};

use crate::head;
use crate::protocol::LaunchError;

pub(crate) fn dx(workspace: &Path, startup: &[String]) -> Result<PathBuf, LaunchError> {
    head::build(workspace, startup, "cannot build dx")?;
    Ok(workspace
        .join("bazel-bin/cli/cli")
        .join(dx_path::host::host_filename("dx")))
}
