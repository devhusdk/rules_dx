use crate::{Ctx, Needs, Plugin, link};
use dx_error::DxError;

pub(crate) const PLUGIN: Plugin = Plugin {
    name: "jdk",
    needs: Needs::Languages(&["android", "java", "kotlin", "scala"]),
    commands: &[("java", "java_tool")],
    targets: &[],
    outputs: &["home"],
    write,
};

fn write(ctx: &Ctx<'_>) -> Result<(), DxError> {
    let home = ctx
        .outputs
        .iter()
        .find(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| dx_path::host::strip_executable_suffix(name) == "java")
        })
        .and_then(|java| java.parent()?.parent())
        .ok_or_else(|| DxError::failure("the JDK was not built"))?;
    link(ctx.dir, "home", home)
        .map_err(|error| DxError::from_io(format!("linking the JDK home: {error}"), &error))
}
