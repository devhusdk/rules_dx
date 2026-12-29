use core::iter;
use dx_error::DxError;
use std::collections::BTreeMap;

use std::path::PathBuf;

use cc_context::{AqueryGraph, Entry, read_identities, without_layering_check};

use crate::link::link_clangd;
use crate::{Ctx, Needs, Plugin};
use std::fs;
use std::path::Path;

const AQUERY: &str = r#"mnemonic("CppCompile|ObjcCompile", //...)"#;
const TEST_SUITES: &str = r#"kind("^test_suite rule$", //...)"#;

pub(crate) const PLUGIN: Plugin = Plugin {
    name: "cc",
    needs: Needs::Languages(&["cc", "cuda", "qt"]),
    commands: &[
        ("cc", "clangd"),
        ("cc", "identity"),
        ("cc", "identity_exec"),
    ],
    targets: &[],
    outputs: &["compile_commands.json", "clangd"],
    write,
};

fn utf8(path: &Path) -> Result<String, DxError> {
    path.to_str()
        .map(str::to_owned)
        .ok_or_else(|| DxError::failure(format!("{} is not valid UTF-8", path.display())))
}

fn write(ctx: &Ctx<'_>) -> Result<(), DxError> {
    let clangd = ctx
        .outputs
        .iter()
        .find(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| dx_path::host::strip_executable_suffix(name) == "clangd")
        })
        .ok_or_else(|| DxError::failure("clangd was not built"))?;
    let identity_paths: Vec<PathBuf> = ctx
        .outputs
        .iter()
        .filter(|path| {
            path.file_name()
                .is_some_and(|name| name.to_string_lossy().ends_with(".cc_identity.json"))
        })
        .cloned()
        .collect();
    if identity_paths.is_empty() {
        return Err(DxError::failure("the compiler identity was not built"));
    }
    let identities =
        read_identities(&identity_paths).map_err(|error| DxError::failure(error.to_string()))?;
    let execroot = ctx.runner.execution_root()?;
    let suites = ctx.runner.query(TEST_SUITES)?;
    let universe: Vec<String> = iter::once("//...".to_owned())
        .chain(suites.iter().map(|suite| format!("-{suite}")))
        .collect();
    let graph = AqueryGraph::parse(&ctx.runner.aquery(AQUERY, &universe)?)
        .map_err(|error| DxError::failure(error.to_string()))?;
    let commands = graph
        .compile_commands(&execroot, &identities)
        .map_err(|error| DxError::failure(error.to_string()))?;
    let mut by_file: BTreeMap<String, Entry> = BTreeMap::new();
    for command in commands {
        let file = utf8(&execroot.join(&command.source))?;
        let _unused = by_file.entry(file.clone()).or_insert(Entry {
            directory: utf8(&execroot)?,
            file,
            arguments: without_layering_check(command.arguments),
        });
    }
    let entries: Vec<Entry> = by_file.into_values().collect();
    let mut text = serde_json::to_string_pretty(&entries)
        .map_err(|error| DxError::infra(error.to_string()))?;
    text.push('\n');
    fs::create_dir_all(ctx.dir)
        .map_err(|error| DxError::infra(format!("creating {}: {error}", ctx.dir.display())))?;
    dx_atomic_fs::write_dx_file(&ctx.dir.join("compile_commands.json"), text.as_bytes())
        .map_err(|error| DxError::infra(format!("writing compile_commands.json: {error}")))?;
    link_clangd(ctx.dir, clangd).map_err(|error| DxError::infra(format!("linking clangd: {error}")))
}
