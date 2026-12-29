use crate::{Ctx, Needs, Plugin, link};
use dx_error::DxError;

pub(crate) const PLUGIN: Plugin = Plugin {
    name: "dotnet",
    needs: Needs::Languages(&["csharp", "fsharp"]),
    commands: &[("csharp", "dotnet_tool"), ("fsharp", "dotnet_tool")],
    targets: &[],
    outputs: &["root"],
    write,
};

fn write(ctx: &Ctx<'_>) -> Result<(), DxError> {
    let root = ctx
        .outputs
        .iter()
        .find(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| dx_path::host::strip_executable_suffix(name) == "dotnet")
        })
        .and_then(|dotnet| dotnet.parent())
        .ok_or_else(|| DxError::failure("the .NET SDK was not built"))?;
    link(ctx.dir, "root", root)
        .map_err(|error| DxError::from_io(format!("linking the .NET SDK root: {error}"), &error))
}
