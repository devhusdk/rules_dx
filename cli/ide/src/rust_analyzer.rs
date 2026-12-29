use dx_error::DxError;
use std::path::{Path, PathBuf};

use crate::{Ctx, Needs, Plugin};
use dx_os_sys::fs::set_executable;
use std::fs;

pub(crate) const PLUGIN: Plugin = Plugin {
    name: "rust_analyzer",
    needs: Needs::Languages(&["rust"]),
    commands: &[("rust", "flycheck"), ("rust", "discover")],
    targets: &[],
    outputs: &[
        crate::FLYCHECK_FILE,
        crate::DISCOVER_FILE,
        "user_config.json",
    ],
    write,
};

const USER_CONFIG: &str = "{\"clippy\": true}\n";

fn write(ctx: &Ctx<'_>) -> Result<(), DxError> {
    fs::create_dir_all(ctx.dir)
        .map_err(|error| DxError::infra(format!("creating {}: {error}", ctx.dir.display())))?;
    copy(ctx, "flycheck")?;
    copy(ctx, "discover_bazel_rust_project")?;
    dx_atomic_fs::write_dx_file(&ctx.dir.join("user_config.json"), USER_CONFIG.as_bytes())
        .map_err(|error| DxError::infra(format!("writing user_config.json: {error}")))
}

fn copy(ctx: &Ctx<'_>, name: &str) -> Result<(), DxError> {
    let exe = dx_path::host::host_filename_for(name, dx_path::host::Os::Windows);
    let source: &PathBuf = ctx
        .outputs
        .iter()
        .find(|path| {
            path.file_name()
                .is_some_and(|file| file == name || file == exe.as_str())
        })
        .ok_or_else(|| DxError::failure(format!("{name} was not built")))?;
    let bytes = fs::read(source)
        .map_err(|error| DxError::infra(format!("reading {}: {error}", source.display())))?;
    let target: &Path = &ctx.dir.join(&exe);
    dx_atomic_fs::write_dx_file(target, &bytes)
        .map_err(|error| DxError::infra(format!("writing {exe}: {error}")))?;
    set_executable(target)
        .map_err(|error| DxError::infra(format!("making {exe} executable: {error}")))?;
    Ok(())
}
