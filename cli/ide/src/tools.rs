use crate::link::link_clangd;
use crate::{Ctx, Gate, Needs, Plugin, eslint, link};
use dx_error::DxError;
use dx_families::{BIOME, NODE, RUFF, SHELLCHECK};
use std::io;
use std::path::Path;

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
    write: |ctx| install(ctx, "biome", |dir, tool| link(dir, "biome", tool)),
};

pub(crate) const CLANGD_PLUGIN: Plugin = Plugin {
    name: "clangd",
    needs: Needs::Bin(Gate::Languages(CC)),
    commands: &[("cc", "clangd")],
    targets: &[],
    outputs: &["clangd"],
    write: |ctx| install(ctx, "clangd", link_clangd),
};

pub(crate) const NODE_PLUGIN: Plugin = Plugin {
    name: "node",
    needs: linting("eslint", eslint::LANGUAGES),
    commands: &[],
    targets: &[NODE],
    outputs: &["node"],
    write: |ctx| install(ctx, "node", |dir, tool| link(dir, "node", tool)),
};

pub(crate) const RUFF_PLUGIN: Plugin = Plugin {
    name: "ruff",
    needs: linting("ruff", &["python"]),
    commands: &[],
    targets: &[RUFF],
    outputs: &["ruff"],
    write: |ctx| install(ctx, "ruff", |dir, tool| link(dir, "ruff", tool)),
};

pub(crate) const SHELLCHECK_PLUGIN: Plugin = Plugin {
    name: "shellcheck",
    needs: Needs::Bin(Gate::Selected("shellcheck")),
    commands: &[],
    targets: &[SHELLCHECK],
    outputs: &["shellcheck"],
    write: |ctx| install(ctx, "shellcheck", |dir, tool| link(dir, "shellcheck", tool)),
};

fn install(
    ctx: &Ctx<'_>,
    name: &str,
    place: impl Fn(&Path, &Path) -> io::Result<()>,
) -> Result<(), DxError> {
    let tool = ctx
        .outputs
        .iter()
        .find(|path| {
            path.file_name()
                .and_then(|file| file.to_str())
                .is_some_and(|file| dx_path::host::strip_executable_suffix(file) == name)
        })
        .ok_or_else(|| DxError::failure(format!("{name} was not built")))?;
    place(ctx.dir, tool)
        .map_err(|error| DxError::from_io(format!("linking {name}: {error}"), &error))
}
