use std::path::Path;

use crate::{Ctx, Needs, Plugin, link};
use dx_error::DxError;
use dx_path::state::NODE_MODULES;

pub(crate) const PLUGIN: Plugin = Plugin {
    name: "eslint",
    needs: Needs::Tool {
        id: "eslint",
        languages: &["astro", "javascript", "mdx", "svelte", "typescript", "vue"],
    },
    commands: &[("javascript", "eslint_packages")],
    targets: &[],
    outputs: &[NODE_MODULES],
    write,
};

fn write(ctx: &Ctx<'_>) -> Result<(), DxError> {
    let modules = ctx
        .outputs
        .iter()
        .filter(|path| path.file_name().is_some_and(|name| name == "eslint"))
        .filter_map(|path| path.parent())
        .filter(|dir| dir.file_name().is_some_and(|name| name == NODE_MODULES))
        .min_by_key(|dir: &&Path| dir.as_os_str().len())
        .ok_or_else(|| DxError::failure("the eslint packages were not built"))?;
    link(ctx.dir, NODE_MODULES, modules)
        .map_err(|error| DxError::from_io(format!("linking the eslint packages: {error}"), &error))
}
