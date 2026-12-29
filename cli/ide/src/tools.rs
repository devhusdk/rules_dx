use crate::{Ctx, Gate, Needs, Plugin, eslint, link};
use dx_error::DxError;
use dx_families::{BIOME, NODE, RUFF, SHELLCHECK};

const CC: &[&str] = &["cc", "cuda", "qt"];

const fn linting(id: &'static str, languages: &'static [&'static str]) -> Needs {
    Needs::Bin(Gate::Tool { id, languages })
}

pub(crate) const BIOME_PLUGIN: Plugin = Plugin {
    name: "biome",
    needs: linting("biome", &["javascript", "typescript"]),
    commands: &[],
    targets: &[BIOME],
    outputs: &["biome"],
    write: |ctx| install(ctx, "biome"),
};

pub(crate) const CLANGD_PLUGIN: Plugin = Plugin {
    name: "clangd",
    needs: Needs::Bin(Gate::Languages(CC)),
    commands: &[("cc", "clangd")],
    targets: &[],
    outputs: &["clangd"],
    write: |ctx| install(ctx, "clangd"),
};

pub(crate) const NODE_PLUGIN: Plugin = Plugin {
    name: "node",
    needs: linting("eslint", eslint::LANGUAGES),
    commands: &[],
    targets: &[NODE],
    outputs: &["node"],
    write: |ctx| install(ctx, "node"),
};

pub(crate) const RUFF_PLUGIN: Plugin = Plugin {
    name: "ruff",
    needs: linting("ruff", &["python"]),
    commands: &[],
    targets: &[RUFF],
    outputs: &["ruff"],
    write: |ctx| install(ctx, "ruff"),
};

pub(crate) const SHELLCHECK_PLUGIN: Plugin = Plugin {
    name: "shellcheck",
    needs: Needs::Bin(Gate::Selected("shellcheck")),
    commands: &[],
    targets: &[SHELLCHECK],
    outputs: &["shellcheck"],
    write: |ctx| install(ctx, "shellcheck"),
};

fn install(ctx: &Ctx<'_>, name: &str) -> Result<(), DxError> {
    let tool = ctx
        .outputs
        .iter()
        .find(|path| {
            path.file_name()
                .and_then(|file| file.to_str())
                .is_some_and(|file| dx_path::host::strip_executable_suffix(file) == name)
        })
        .ok_or_else(|| DxError::failure(format!("{name} was not built")))?;
    link(ctx.dir, name, tool)
        .map_err(|error| DxError::from_io(format!("linking {name}: {error}"), &error))
}
