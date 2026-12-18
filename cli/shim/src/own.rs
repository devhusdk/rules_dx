use std::env;
use std::fs;
use std::path::{Path, PathBuf};

use dx_path::state::DX_BUILD;
use dx_source_stamp::{SourceStamp, WorkspaceStamp, file_stamp};

use crate::head;
use crate::protocol::LaunchError;

pub(crate) fn dx(
    workspace: &Path,
    startup: &[String],
    options: &[String],
) -> Result<PathBuf, LaunchError> {
    let bin = workspace
        .join("bazel-bin/cli/cli")
        .join(dx_path::host::host_filename("dx"));
    let stamp = WorkspaceStamp::new(workspace);
    let inputs = SourceStamp::new(
        &stamp,
        DX_BUILD,
        &head::build_args(startup, options),
        startup,
        options,
        env::vars_os().collect(),
    );
    let before = built(&bin);
    if before.is_some() && inputs.read_local() == before.as_deref() {
        return Ok(bin);
    }
    head::build(workspace, startup, options, "cannot build dx")?;
    if let Some(seen) = before.filter(|seen| built(&bin).as_ref() == Some(seen)) {
        inputs.write_local(&seen);
    }
    Ok(bin)
}

fn built(bin: &Path) -> Option<Vec<u8>> {
    let real = fs::canonicalize(bin).ok()?;
    let meta = fs::metadata(&real).ok().filter(fs::Metadata::is_file)?;
    let (stamp, racy) = file_stamp(&real, &meta);
    if racy {
        return None;
    }
    let mut record = real.into_os_string().into_encoded_bytes();
    record.push(b'\n');
    record.extend_from_slice(stamp.as_bytes());
    Some(record)
}
