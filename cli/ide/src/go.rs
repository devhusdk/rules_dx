use crate::{Ctx, Needs, Plugin};
use dx_error::DxError;
use dx_os_sys::fs::set_executable;
use dx_path::host::Os;
use dx_process_core::shell::quote;
use std::fs;
use std::path::Path;

const fn wrapper_name(os: Os) -> &'static str {
    match os {
        Os::Windows => "gopackagesdriver.cmd",
        _ => "gopackagesdriver",
    }
}

const WRAPPER: &str = wrapper_name(Os::host());

pub(crate) const PLUGIN: Plugin = Plugin {
    name: "go",
    needs: Needs::Languages(&["go"]),
    commands: &[("go", "gopackagesdriver")],
    targets: &[],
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
    let contents = script(Os::host(), utf8(ctx.workspace)?, utf8(driver)?);
    fs::create_dir_all(ctx.dir)
        .map_err(|error| DxError::infra(format!("creating {}: {error}", ctx.dir.display())))?;
    let path = ctx.dir.join(WRAPPER);
    dx_atomic_fs::write_dx_file(&path, contents.as_bytes())
        .map_err(|error| DxError::infra(format!("writing {WRAPPER}: {error}")))?;
    set_executable(&path)
        .map_err(|error| DxError::infra(format!("making {WRAPPER} executable: {error}")))?;
    Ok(())
}

fn utf8(path: &Path) -> Result<&str, DxError> {
    path.to_str()
        .ok_or_else(|| DxError::failure(format!("{} is not valid UTF-8", path.display())))
}

fn script(os: Os, workspace: &str, driver: &str) -> String {
    match os {
        Os::Windows => format!(
            "@set \"BUILD_WORKSPACE_DIRECTORY={}\"\r\n@\"{}\" %*\r\n",
            cmd_quote(workspace),
            cmd_quote(driver),
        ),
        _ => format!(
            "#!/bin/sh\nBUILD_WORKSPACE_DIRECTORY={} exec {} \"$@\"\n",
            quote(workspace),
            quote(driver),
        ),
    }
}

fn cmd_quote(text: &str) -> String {
    text.replace('%', "%%")
}

#[cfg(test)]
mod tests {
    use super::{Os, script, wrapper_name};

    #[test]
    fn the_wrapper_is_a_cmd_file_only_on_windows() {
        assert_eq!(wrapper_name(Os::Windows), "gopackagesdriver.cmd");
        assert_eq!(wrapper_name(Os::Linux), "gopackagesdriver");
        assert_eq!(wrapper_name(Os::Macos), "gopackagesdriver");
    }

    #[test]
    fn the_windows_script_is_cmd_with_percent_escaped() {
        assert_eq!(
            script(Os::Windows, "C:\\a%b", "C:\\s\\gopackagesdriver.exe"),
            "@set \"BUILD_WORKSPACE_DIRECTORY=C:\\a%%b\"\r\n@\"C:\\s\\gopackagesdriver.exe\" %*\r\n"
        );
    }

    #[test]
    fn the_unix_scripts_are_quoted_sh() {
        for os in [Os::Linux, Os::Macos] {
            assert_eq!(
                script(os, "/w s", "/s/gopackagesdriver"),
                "#!/bin/sh\nBUILD_WORKSPACE_DIRECTORY='/w s' exec '/s/gopackagesdriver' \"$@\"\n"
            );
        }
    }
}
