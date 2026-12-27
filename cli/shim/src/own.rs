use std::env;
use std::fs;
use std::path::{Path, PathBuf};

use dx_path::state::DX_BUILD;
use dx_source_stamp::{SourceStamp, WorkspaceStamp, file_stamp};

use crate::head;
use crate::protocol::LaunchError;
use crate::spec::Spec;

pub(crate) fn dx(workspace: &Path) -> Result<PathBuf, LaunchError> {
    let spec = Spec::read(workspace)?;
    let recorded = spec.flags(workspace);
    let flags = recorded
        .clone()
        .unwrap_or_else(|| spec.first_flags(workspace, &[]));
    let args = spec.build_args(&flags);
    let bin = spec.binary(workspace);
    let stamp = WorkspaceStamp::new(workspace);
    let inputs = SourceStamp::new(
        &stamp,
        DX_BUILD,
        &args,
        &flags.startup,
        &flags.options,
        env::vars_os().collect(),
    );
    let before = built(&bin);
    if before.is_some() && inputs.read_local() == before.as_deref() {
        return Ok(bin);
    }
    let usable = recorded.map_or(args, |old| {
        spec.build_args(&spec.without_unusable_cache(workspace, &old))
    });
    head::build(workspace, &usable, "cannot build dx")?;
    if let Some(built) = built(&bin) {
        inputs.write_local(&built);
    }
    Ok(bin)
}

fn built(bin: &Path) -> Option<Vec<u8>> {
    let real = fs::canonicalize(bin).ok()?;
    let meta = fs::metadata(&real).ok().filter(fs::Metadata::is_file)?;
    let stamp = file_stamp(&real, &meta).0;
    let mut record = real.into_os_string().into_encoded_bytes();
    record.push(b'\n');
    record.extend_from_slice(stamp.as_bytes());
    Some(record)
}
