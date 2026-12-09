#[cfg(unix)]
use crate::link::make_executable;
use crate::{Ctx, Plugin};
use dx_error::DxError;
#[cfg(not(windows))]
use dx_process_core::shell::quote;
use std::fs;
use std::path::Path;

const WRAPPER: &str = if cfg!(windows) {
    "gopackagesdriver.cmd"
} else {
    "gopackagesdriver"
};

pub(crate) const PLUGIN: Plugin = Plugin {
    name: "go",
    extensions: &["go"],
    commands: &[("go", "gopackagesdriver")],
    outputs: &[WRAPPER],
    write,
};

fn write(ctx: &Ctx<'_>) -> Result<(), DxError> {
    let driver = ctx
        .outputs
        .iter()
        .find(|path| {
            path.file_name()
                .is_some_and(|name| name == "gopackagesdriver" || name == "gopackagesdriver.exe")
        })
        .ok_or_else(|| DxError::failure("the Go packages driver was not built"))?;
    let contents = script(utf8(ctx.workspace)?, utf8(driver)?);
    fs::create_dir_all(ctx.dir)
        .map_err(|error| DxError::infra(format!("creating {}: {error}", ctx.dir.display())))?;
    let path = ctx.dir.join(WRAPPER);
    dx_atomic_fs::write_atomic(&path, contents.as_bytes())
        .map_err(|error| DxError::infra(format!("writing {WRAPPER}: {error}")))?;
    #[cfg(unix)]
    make_executable(&path)
        .map_err(|error| DxError::infra(format!("making {WRAPPER} executable: {error}")))?;
    Ok(())
}

fn utf8(path: &Path) -> Result<&str, DxError> {
    path.to_str()
        .ok_or_else(|| DxError::failure(format!("{} is not valid UTF-8", path.display())))
}

#[cfg(not(windows))]
fn script(workspace: &str, driver: &str) -> String {
    format!(
        "#!/bin/sh\nBUILD_WORKSPACE_DIRECTORY={} exec {} \"$@\"\n",
        quote(workspace),
        quote(driver),
    )
}

#[cfg(windows)]
fn script(workspace: &str, driver: &str) -> String {
    format!(
        "@set \"BUILD_WORKSPACE_DIRECTORY={}\"\r\n@\"{}\" %*\r\n",
        cmd_quote(workspace),
        cmd_quote(driver),
    )
}

#[cfg(windows)]
fn cmd_quote(text: &str) -> String {
    text.replace('%', "%%")
}
