//! The tools whose spawns name every staged file themselves.
//!
//! A batched split command takes its files from `${files}`. These tools instead build their argv from the stage's workspace names, or from what the sources say, so the plan writes one fixed command per spawn and exec runs each once.

use super::check::{cue_module_file, cue_module_roots, cue_vet_group, cue_vet_spec, pkl_load_only};
use super::split::{CheckInput, SplitCheck, tokenized};
use super::tool_env::Made;
use super::{Invocation, RunnerError, execution};
use crate::FileInput;
use alloc::collections::BTreeSet;
use quality_adapter::commands;
use std::ffi::OsStr;
use std::path::{Component, Path, PathBuf};

/// Rows for the tools that plan through `plan`; the row itself builds nothing.
pub(super) const SPLIT_CHECKS: &[SplitCheck] = &[
    row("capnp"),
    row("credo"),
    row("elvis"),
    row("flatc"),
    row("markdown_check"),
    row("regal"),
    row("thrift"),
    row("weeder"),
    row("zanuda"),
];

/// What the plan reads beside the check input: the other stage files, the resolves, the sibling files and the read sources.
pub(crate) struct Surroundings<'plan> {
    pub known: &'plan BTreeSet<String>,
    pub resolves: &'plan [String],
    pub siblings: &'plan [String],
    pub sources: &'plan [FileInput],
}

pub(super) struct Explicit {
    pub invocations: Vec<Invocation>,
    pub made: Made,
}

const fn row(id: &'static str) -> SplitCheck {
    SplitCheck {
        each_file: false,
        id,
        invocation: Some(|input| {
            Err(execution(
                "explicit",
                format!("{} plans its own spawns", input.tool.binary.display()),
            ))
        }),
        per_file_on_failure: |_| false,
    }
}

/// A staged file under `root`, joined one component at a time as `Scratch::resolve` places it, so the separators are the host's. `root` empty gives the relative form a tool that runs from the scratch root is handed.
pub(super) fn staged_path(root: &Path, rel: &str) -> PathBuf {
    let mut path = root.to_path_buf();
    for component in Path::new(rel).components() {
        if let Component::Normal(part) = component {
            path.push(part);
        }
    }
    path
}

/// Whether the tool plans through `plan` for this capability.
pub(super) fn is_explicit(tool_id: &str, capability: &str) -> bool {
    match capability {
        "typecheck" => matches!(
            tool_id,
            "capnp" | "cue" | "flatc" | "pkl" | "taplo" | "thrift"
        ),
        "lint" => matches!(
            tool_id,
            "capnp"
                | "credo"
                | "elvis"
                | "flatc"
                | "markdown_check"
                | "regal"
                | "thrift"
                | "weeder"
                | "zanuda"
        ),
        _ => false,
    }
}

/// Whether the tool reads its tool files itself, so the plan and the parse must load the ones the full runner loads.
pub(crate) fn reads_tool_files(tool_id: &str) -> bool {
    tool_id == "taplo"
}

/// Whether the tool refuses to spawn unless the staged tool files name what its compile step wrote.
pub(crate) fn checks_staged_names(tool_id: &str) -> bool {
    matches!(tool_id, "weeder" | "zanuda")
}

fn text(tool_id: &str, name: &str, bytes: &[u8]) -> Result<String, RunnerError> {
    String::from_utf8(bytes.to_vec())
        .map_err(|err| execution(tool_id, format!("read {name}: {err}")))
}

fn required<'path>(tool_id: &str, input: &CheckInput<'path>) -> Result<&'path Path, RunnerError> {
    input
        .config
        .ok_or_else(|| execution(tool_id, format!("{tool_id} needs a config path")))
}

/// The commands of an explicit tool over the stage's files, in the order the full runner spawns them, and what exec makes first.
pub(super) fn plan(
    tool_id: &str,
    input: &CheckInput<'_>,
    files: &[String],
    around: &Surroundings<'_>,
    root: &str,
) -> Result<Explicit, RunnerError> {
    let binary = &input.tool.binary;
    let mut made = Made::default();
    let invocations = match tool_id {
        "capnp" => files
            .iter()
            .map(|name| commands::capnp_check(binary, Path::new(name), input.scratch_root))
            .collect(),
        "flatc" => {
            let out = input.scratch_root.join(".dx-flatc-out");
            files
                .iter()
                .map(|name| {
                    let file = staged_path(input.scratch_root, name);
                    commands::flatc_check(binary, &file, input.scratch_root, &out)
                })
                .collect()
        }
        "thrift" => {
            let out = input.scratch_root.join(".dx-thrift-out");
            made.dirs
                .push(tokenized(tool_id, root, out.as_os_str())?);
            files
                .iter()
                .map(|name| {
                    let file = staged_path(input.scratch_root, name);
                    commands::thrift_check(binary, &file, input.scratch_root, &out)
                })
                .collect()
        }
        "cue" => cue_steps(input, files, around)?,
        "pkl" => pkl_steps(input, files, around.sources)?,
        "taplo" => {
            let mut read = Vec::with_capacity(files.len());
            for name in files {
                read.push((
                    name.clone(),
                    source(tool_id, name, around.sources)?.to_vec(),
                ));
            }
            super::web::taplo_typecheck_invocations(input, &read)?
        }
        "credo" => {
            let owned: Vec<PathBuf> = files
                .iter()
                .map(|name| staged_path(Path::new(""), name))
                .collect();
            let relative: Vec<&Path> = owned.iter().map(PathBuf::as_path).collect();
            vec![commands::credo_check(
                binary,
                &relative,
                required(tool_id, input)?,
            )]
        }
        "elvis" => {
            let names: Vec<String> = files.iter().map(|name| name.replace('\\', "/")).collect();
            let relative: Vec<&Path> = names.iter().map(Path::new).collect();
            vec![commands::elvis_check(
                binary,
                &relative,
                required(tool_id, input)?,
            )]
        }
        "regal" => {
            // The full runner checks the config before it spawns anything; so does the plan.
            let config = required(tool_id, input)?;
            let bytes = input
                .tool
                .bound_config()
                .ok_or_else(|| execution(tool_id, format!("read config: {} is not staged", config.display())))?;
            quality_adapter::regal_preflight::check_config(&text(tool_id, "config", bytes)?)
                .map_err(|err| execution(tool_id, err))?;
            let relative: Vec<&Path> = files.iter().map(Path::new).collect();
            made.dirs.push(tokenized(
                tool_id,
                root,
                input.scratch_root.join(".regal").as_os_str(),
            )?);
            vec![commands::regal_lint(
                binary,
                &relative,
                required(tool_id, input)?,
            )]
        }
        "markdown_check" => vec![markdown_step(input, files, around.siblings)?],
        "weeder" => weeder_step(input, root, &mut made)?,
        "zanuda" => return zanuda(input, files, root),
        _ => {
            return Err(execution(
                tool_id,
                format!("{tool_id} has no explicit plan"),
            ));
        }
    };
    Ok(Explicit { invocations, made })
}

/// One `cue vet` per package group, over the module roots the stage and its siblings show.
fn cue_steps(
    input: &CheckInput<'_>,
    files: &[String],
    around: &Surroundings<'_>,
) -> Result<Vec<Invocation>, RunnerError> {
    const TOOL: &str = "cue";
    let modules = cue_module_roots(
        files
            .iter()
            .map(String::as_str)
            .chain(around.resolves.iter().map(String::as_str)),
    );
    let mut groups = BTreeSet::new();
    for name in files.iter().filter(|name| !cue_module_file(name)) {
        let bytes = source(TOOL, name, around.sources)?;
        let _unused = groups.insert(cue_vet_group(&modules, name, &text(TOOL, name, bytes)?));
    }
    Ok(groups
        .iter()
        .map(|entry| {
            let target = cue_vet_spec(&entry.0, &entry.1, &entry.2);
            commands::cue_vet(&input.tool.binary, &[Path::new(&target)], &entry.0)
        })
        .collect())
}

/// One `pkl eval` per module.
fn pkl_steps(
    input: &CheckInput<'_>,
    files: &[String],
    sources: &[FileInput],
) -> Result<Vec<Invocation>, RunnerError> {
    const TOOL: &str = "pkl";
    let mut spawns = Vec::with_capacity(files.len());
    for name in files {
        let bytes = source(TOOL, name, sources)?;
        spawns.push(commands::pkl_eval(
            &input.tool.binary,
            &staged_path(input.scratch_root, name),
            input.scratch_root,
            pkl_load_only(&text(TOOL, name, bytes)?),
        ));
    }
    Ok(spawns)
}

/// One `markdown_check` over every staged document and every sibling.
fn markdown_step(
    input: &CheckInput<'_>,
    files: &[String],
    siblings: &[String],
) -> Result<Invocation, RunnerError> {
    let kind_text = match input.tool.bound_config() {
        Some(bytes) => text("markdown_check", "config", bytes)?,
        None => super::web::MARKDOWN_CHECK_DEFAULT_KINDS.to_owned(),
    };
    let kinds: Vec<&str> = kind_text
        .lines()
        .filter(|line| !line.trim().is_empty())
        .collect();
    let located = |names: &[String]| -> Vec<(String, PathBuf)> {
        names
            .iter()
            .map(|name| (name.clone(), staged_path(input.scratch_root, name)))
            .collect()
    };
    let (owned_documents, owned_siblings) = (located(files), located(siblings));
    let documents: Vec<(&str, &Path)> = owned_documents
        .iter()
        .map(|entry| (entry.0.as_str(), entry.1.as_path()))
        .collect();
    let neighbours: Vec<(&str, &Path)> = owned_siblings
        .iter()
        .map(|entry| (entry.0.as_str(), entry.1.as_path()))
        .collect();
    Ok(commands::markdown_check(
        &input.tool.binary,
        &documents,
        &neighbours,
        &kinds,
    ))
}

/// The weeder run over the staged `.hie` files, with the config it writes first.
fn weeder_step(
    input: &CheckInput<'_>,
    root: &str,
    made: &mut Made,
) -> Result<Vec<Invocation>, RunnerError> {
    const TOOL: &str = "weeder";
    let hie_prefix = format!("{}/", super::weeder::HIE_REL);
    if !input
        .staged
        .iter()
        .any(|name| name.starts_with(&hie_prefix))
    {
        return Err(execution(
            TOOL,
            "the target wrote no .hie files; weeder needs the Haskell compile replay".to_owned(),
        ));
    }
    let config = input.scratch_root.join(super::weeder::CONFIG_FILE);
    made.files.push((
        tokenized(TOOL, root, config.as_os_str())?,
        super::weeder::DEFAULT_CONFIG.to_owned(),
    ));
    let hie = input.scratch_root.join(super::weeder::HIE_REL);
    Ok(vec![commands::weeder_check(
        &input.tool.binary,
        &config,
        &hie,
    )])
}

fn source<'bytes>(
    tool_id: &str,
    file: &str,
    sources: &'bytes [FileInput],
) -> Result<&'bytes [u8], RunnerError> {
    sources
        .iter()
        .find(|source| source.path == file)
        .map(|source| source.bytes.as_slice())
        .ok_or_else(|| execution(tool_id, format!("plan did not read {file}")))
}

fn zanuda(input: &CheckInput<'_>, files: &[String], root: &str) -> Result<Explicit, RunnerError> {
    const TOOL: &str = "zanuda";
    let shipped = |text: &str| -> Vec<String> {
        text.lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .map(str::to_owned)
            .collect()
    };
    let known = shipped(super::ZANUDA_SHIPPED);
    let enabled = match input.tool.bound_config() {
        Some(bytes) => shipped(&text(TOOL, "config", bytes)?),
        None => known.clone(),
    };
    let disabled: Vec<&str> = known
        .iter()
        .filter(|lint| !enabled.contains(lint))
        .map(String::as_str)
        .collect();
    let mut lines = Vec::with_capacity(files.len());
    for workspace in files {
        let kind = if super::has_extension(workspace, "mli") {
            ("intf", "cmti")
        } else {
            ("impl", "cmt")
        };
        let rel = format!("dx-zanuda/{}/{workspace}.{}", kind.0, kind.1);
        if !input.staged.contains(&rel.as_str()) {
            return Err(execution(
                TOOL,
                format!(
                    "no .{} for {workspace}; was it compiled with -no-bin-annot?",
                    kind.1
                ),
            ));
        }
        lines.push(format!(
            "{}\t{}\t{}",
            kind.0,
            staged_path(input.scratch_root, workspace).display(),
            input.scratch_root.join(&rel).display()
        ));
    }
    let mut made = Made::default();
    if lines.is_empty() {
        return Ok(Explicit {
            invocations: Vec::new(),
            made,
        });
    }
    let dir = input.scratch_root.join("dx-zanuda");
    let list = dir.join("list.tsv");
    let report = dir.join("out.jsonl");
    made.dirs.push(tokenized(TOOL, root, dir.as_os_str())?);
    made.files.push((
        tokenized(TOOL, root, list.as_os_str())?,
        tokenized(TOOL, root, OsStr::new(&format!("{}\n", lines.join("\n"))))?,
    ));
    made.outputs
        .push(tokenized(TOOL, root, report.as_os_str())?);
    Ok(Explicit {
        invocations: vec![commands::zanuda_check(
            &input.tool.binary,
            &list,
            &report,
            &disabled,
        )],
        made,
    })
}
