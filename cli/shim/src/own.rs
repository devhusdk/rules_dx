use std::env;
use std::fs;
use std::path::{Path, PathBuf};

use dx_path::state::DX_BUILD;
use dx_source_stamp::{SourceStamp, WorkspaceStamp, file_stamp, host_inputs};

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
    if let Some(before) = before
        && inputs.read_local().is_some_and(|body| holds(body, &before))
    {
        return Ok(bin);
    }
    let usable = recorded.map_or(args, |old| {
        spec.build_args(&spec.without_unusable_cache(workspace, &old))
    });
    head::build(workspace, &usable, "cannot build dx")?;
    if let Some(body) = built(&bin).and_then(|built| with_host_inputs(workspace, &bin, built)) {
        inputs.write_local(&body);
    }
    Ok(bin)
}

fn holds(body: &[u8], built: &[u8]) -> bool {
    body.strip_prefix(built)
        .and_then(|rest| std::str::from_utf8(rest).ok())
        .is_some_and(|rest| rest.lines().skip(1).all(host_inputs::holds))
}

fn with_host_inputs(workspace: &Path, bin: &Path, mut body: Vec<u8>) -> Option<Vec<u8>> {
    let real = fs::canonicalize(bin).ok()?;
    let output_base = real
        .ancestors()
        .find(|dir| dir.file_name().is_some_and(|name| name == "execroot"))?
        .parent()?;
    for input in host_inputs::recorded(workspace, output_base).ok()? {
        body.push(b'\n');
        body.extend_from_slice(input.as_bytes());
    }
    Some(body)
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
