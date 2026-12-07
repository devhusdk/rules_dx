//! The tools whose spawns name every staged file themselves.
//!
//! A batched split command takes its files from `${files}`. These tools instead build their argv from the stage's workspace names, or from what the sources say, so the plan writes one fixed command per spawn and exec runs each once.

use super::check::{
    cue_module_file, cue_module_roots, cue_vet_group, cue_vet_spec, group_by_parent, pkl_load_only,
    terraform_mirrors,
};
use super::config_tools::{
    ARM_DIR_REL, DOCKER_ARCHIVE_REL, OCI_LAYOUT_DIR_REL, helm_chart_root, preflight_binary,
    preflight_invocation, structure_test_configs, trivy_severities,
};
use super::schema::{breaking_image, check_buf_config, matching_import};
use super::split::{CheckInput, SplitCheck, tokenized};
use super::sqlfluff::plan_sqlfluff;
use super::staging::qml_import_roots_of_texts;
use super::tool_env::Made;
use super::{Invocation, PKL_LSP_HOME_REL, RealBackend, RealTool, RunnerError, execution};
use crate::FileInput;
use alloc::collections::BTreeSet;
use core::str::from_utf8;
use quality_commands::commands;
use quality_commands::launch::ResolvedTool;
use quality_exec::schema::{EXECROOT, Rendered, SCRATCH, SCRATCH_JSON};
use quality_preflight::api_spec_preflight;
use quality_preflight::terraform_preflight;
use serde_json::Value;
use std::ffi::OsStr;
use std::path::{Component, Path, PathBuf};

/// Rows for the tools that plan through `plan`; the row itself builds nothing.
pub(super) const SPLIT_CHECKS: &[SplitCheck] = &[
    row("avro_tools"),
    row("buf"),
    row("capnp"),
    row("container_structure_test"),
    row("credo"),
    row("dialyzer"),
    row("elvis"),
    row("flatc"),
    row("fortitude"),
    row("fsharplint"),
    row("helm"),
    row("jet"),
    row("julialint"),
    row("luals"),
    row("markdown_check"),
    row("pkl_lsp"),
    row("pmd"),
    row("qmllint"),
    row("redocly"),
    row("regal"),
    row("scalafix"),
    row("spotbugs"),
    row("sqlfluff"),
    row("tflint"),
    row("thrift"),
    row("trivy_config"),
    row("trivy_image_config"),
    row("ty"),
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

/// How exec runs one planned step after the one before it.
#[derive(Clone, Copy, Default)]
pub(super) struct Gate {
    /// The step runs only when the step before it ran and exited 0.
    pub if_ok: bool,
    /// The parse may find no run of the step in the capture.
    pub optional: bool,
}

#[derive(Default)]
pub(super) struct Explicit {
    /// Per invocation, in order; an invocation past the end runs unconditionally.
    pub gates: Vec<Gate>,
    pub invocations: Vec<Invocation>,
    pub made: Made,
    /// Per invocation, the documents the step checks that an earlier step rendered, in place of running once.
    pub rendered: Vec<Option<Rendered>>,
    /// Per invocation, the scratch path template its standard output is written to when it exits 0.
    pub stdout_to: Vec<Option<String>>,
    /// Per invocation, the tool id and tool the spawn runs as when it is not the stage's own, as a companion binary that has its own env rows.
    pub tools: Vec<Option<(&'static str, RealTool)>>,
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

/// The one scan of the image layout, which exec first copies beside the tool as the full runner does.
fn trivy_steps(
    input: &CheckInput<'_>,
    files: &[String],
    root: &str,
    made: &mut Made,
) -> Result<Vec<Invocation>, RunnerError> {
    const TOOL: &str = "trivy_image_config";
    let layout = input
        .tool
        .args
        .first()
        .ok_or_else(|| execution(TOOL, format!("{TOOL} needs the image layout path")))?;
    if files.is_empty() {
        return Ok(Vec::new());
    }
    made.copies.push((
        Path::new(EXECROOT)
            .join(layout)
            .to_string_lossy()
            .into_owned(),
        tokenized(
            TOOL,
            root,
            input.scratch_root.join(OCI_LAYOUT_DIR_REL).as_os_str(),
        )?,
    ));
    made.files.push((
        tokenized(
            TOOL,
            root,
            input
                .scratch_root
                .join(commands::TRIVY_IMAGE_IGNORE_REL)
                .as_os_str(),
        )?,
        tokenized(TOOL, root, OsStr::new(commands::TRIVY_IMAGE_IGNORE_BODY))?,
    ));
    let cache = input.scratch_root.join("dx-trivy-cache");
    Ok(vec![commands::trivy_image_config_check(
        &input.tool.binary,
        Path::new(OCI_LAYOUT_DIR_REL),
        &cache,
    )])
}

/// The one run of every structure test config against the image, whose docker archive and config copies exec makes first as the full runner does.
fn structure_test_steps(
    input: &CheckInput<'_>,
    files: &[String],
    root: &str,
    made: &mut Made,
) -> Result<Vec<Invocation>, RunnerError> {
    const TOOL: &str = "container_structure_test";
    let (layout, configs) = input
        .tool
        .args
        .split_first()
        .ok_or_else(|| execution(TOOL, format!("{TOOL} needs the image layout path")))?;
    if configs.is_empty() || files.is_empty() {
        return Ok(Vec::new());
    }
    let archive = input.scratch_root.join(DOCKER_ARCHIVE_REL);
    made.archives.push((
        Path::new(EXECROOT)
            .join(layout)
            .to_string_lossy()
            .into_owned(),
        tokenized(TOOL, root, archive.as_os_str())?,
    ));
    let staged = structure_test_configs(input.scratch_root, configs);
    for (config, target) in configs.iter().zip(&staged) {
        made.copies.push((
            Path::new(EXECROOT)
                .join(config)
                .to_string_lossy()
                .into_owned(),
            tokenized(TOOL, root, target.as_os_str())?,
        ));
    }
    let refs: Vec<&Path> = staged.iter().map(PathBuf::as_path).collect();
    Ok(vec![commands::container_structure_test_check(
        &input.tool.binary,
        &archive,
        &refs,
    )])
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
            "avro_tools"
                | "buf"
                | "capnp"
                | "container_structure_test"
                | "cue"
                | "dialyzer"
                | "flatc"
                | "jet"
                | "luals"
                | "opa"
                | "pkl"
                | "qmllint"
                | "taplo"
                | "terraform"
                | "thrift"
                | "ty"
        ),
        "lint" => matches!(
            tool_id,
            "avro_tools"
                | "buf"
                | "capnp"
                | "credo"
                | "elvis"
                | "flatc"
                | "fortitude"
                | "fsharplint"
                | "helm"
                | "julialint"
                | "markdown_check"
                | "pkl_lsp"
                | "pmd"
                | "qmllint"
                | "redocly"
                | "regal"
                | "scalafix"
                | "spotbugs"
                | "sqlfluff"
                | "tflint"
                | "thrift"
                | "trivy_config"
                | "trivy_image_config"
                | "weeder"
                | "zanuda"
        ),
        "format" => matches!(tool_id, "buf" | "sqlfluff"),
        _ => false,
    }
}

/// Whether the tool reads its tool files itself, so the plan and the parse must load the ones the full runner loads.
pub(crate) fn reads_tool_files(tool_id: &str) -> bool {
    matches!(tool_id, "fsharplint" | "helm" | "taplo" | "trivy_config")
}

/// Whether the tool refuses to spawn unless the staged tool files name what its compile step wrote.
pub(crate) fn checks_staged_names(tool_id: &str) -> bool {
    matches!(
        tool_id,
        "dialyzer" | "scalafix" | "spotbugs" | "weeder" | "zanuda"
    )
}

pub(crate) fn reads_staged_names(tool_id: &str) -> bool {
    matches!(tool_id, "dialyzer" | "weeder")
}

/// Whether the parse may skip a spawn the plan wrote. Redocly's parse checks each root's references first and spawns only the roots that pass, which needs documents the plan does not read, so the plan spawns every root and the parse takes the runs it needs.
pub(crate) fn may_skip_spawns(tool_id: &str) -> bool {
    tool_id == "redocly"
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
        "avro_tools" => {
            let out = input.scratch_root.join(".dx-avro-out");
            made.dirs.push(tokenized(tool_id, root, out.as_os_str())?);
            avro_steps(input, files, around, &out)
        }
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
        "thrift" => thrift_steps(input, files, root, &mut made)?,
        "trivy_image_config" => trivy_steps(input, files, root, &mut made)?,
        "container_structure_test" => structure_test_steps(input, files, root, &mut made)?,
        "cue" => cue_steps(input, files, around)?,
        "opa" => vec![opa_check_step(input, files, around.resolves)],
        "pkl" => pkl_steps(input, files, around.sources)?,
        "taplo" => taplo_steps(input, files, around.sources)?,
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
        "regal" => regal_steps(input, files, root, &mut made)?,
        "pmd" => {
            let staged: Vec<PathBuf> = files
                .iter()
                .map(|name| staged_path(input.scratch_root, name))
                .collect();
            let refs: Vec<&Path> = staged.iter().map(PathBuf::as_path).collect();
            // `--dir` once per file, as the full runner passes it; `${files}` would expand to one flag.
            vec![commands::pmd_check(
                binary,
                &refs,
                required(tool_id, input)?,
            )]
        }
        "buf" => buf_steps(input, files, around, root, &mut made)?,
        "fortitude" => fortitude_steps(input, files),
        "fsharplint" => fsharplint_steps(input, files, around)?,
        "pkl_lsp" => pkl_lsp_steps(input, files, root, &mut made)?,
        "qmllint" => qmllint_steps(input, files, around.sources, root, &mut made)?,
        "tflint" => tflint_steps(input, files)?,
        "ty" => ty_steps(input, files, around, root, &mut made)?,
        "redocly" => redocly_steps(input, files)?,
        "markdown_check" => vec![markdown_step(input, files, around.siblings)?],
        "scalafix" => scalafix_steps(input, files, root, &mut made)?,
        "weeder" => weeder_step(input, root, &mut made)?,
        "dialyzer" => dialyzer_steps(input, root, &mut made)?,
        "spotbugs" => vec![spotbugs_step(tool_id, input)?],
        "sqlfluff" => return sqlfluff(input, files, root),
        "terraform" => return terraform(input, files, root),
        "helm" => return super::helm::plan(input, root),
        "trivy_config" => return trivy_config(input, files),
        "zanuda" => return zanuda(input, files, root),
        "jet" => return jet(input, files, root),
        "julialint" => return julialint(input, files, root),
        "luals" => return luals(input, files, root),
        _ => {
            return Err(execution(
                tool_id,
                format!("{tool_id} has no explicit plan"),
            ));
        }
    };
    Ok(Explicit {
        invocations,
        made,
        ..Explicit::default()
    })
}

/// One sqlfluff spawn per config and dialect over the stage's staged files. A merged config of nested `.sqlfluff` files is written by exec, as the full runner writes it beside the files.
fn sqlfluff(input: &CheckInput<'_>, files: &[String], root: &str) -> Result<Explicit, RunnerError> {
    const TOOL: &str = "sqlfluff";
    let config = required(TOOL, input)?;
    let staged: Vec<PathBuf> = files
        .iter()
        .map(|name| staged_path(input.scratch_root, name))
        .collect();
    let refs: Vec<&Path> = staged.iter().map(PathBuf::as_path).collect();
    let runs = plan_sqlfluff(TOOL, input.tool, input.scratch, config, &refs)?;
    let mut explicit = Explicit::default();
    for run in &runs {
        let run_files: Vec<&Path> = run.files.iter().map(PathBuf::as_path).collect();
        let binary = &input.tool.binary;
        explicit.invocations.push(if input.capability == "format" {
            commands::sqlfluff_format_check(binary, &run_files, &run.config, run.dialect)
        } else {
            commands::sqlfluff_check(binary, &run_files, &run.config, run.dialect)
        });
        if let Some(merged) = run.merged.as_ref() {
            let made = (
                tokenized(TOOL, root, run.config.as_os_str())?,
                merged.clone(),
            );
            if !explicit.made.files.contains(&made) {
                explicit.made.files.push(made);
            }
        }
    }
    Ok(explicit)
}

/// One taplo typecheck over the stage's files, read from the plan's sources.
fn taplo_steps(
    input: &CheckInput<'_>,
    files: &[String],
    sources: &[FileInput],
) -> Result<Vec<Invocation>, RunnerError> {
    const TOOL: &str = "taplo";
    let mut read = Vec::with_capacity(files.len());
    for name in files {
        read.push((name.clone(), source(TOOL, name, sources)?.to_vec()));
    }
    super::web::taplo_typecheck_invocations(input, &read)
}

/// One `regal lint` over the stage's files, after the config check the full runner makes before it spawns anything.
fn regal_steps(
    input: &CheckInput<'_>,
    files: &[String],
    root: &str,
    made: &mut Made,
) -> Result<Vec<Invocation>, RunnerError> {
    const TOOL: &str = "regal";
    let config = required(TOOL, input)?;
    let bytes = input.tool.bound_config().ok_or_else(|| {
        execution(
            TOOL,
            format!("read config: {} is not staged", config.display()),
        )
    })?;
    quality_preflight::regal_preflight::check_config(&text(TOOL, "config", bytes)?)
        .map_err(|err| execution(TOOL, err))?;
    let relative: Vec<&Path> = files.iter().map(Path::new).collect();
    made.dirs.push(tokenized(
        TOOL,
        root,
        input.scratch_root.join(".regal").as_os_str(),
    )?);
    Ok(vec![commands::regal_lint(
        &input.tool.binary,
        &relative,
        config,
    )])
}

/// One `tflint` per directory of the stage's files.
/// One check over the free-form files; fixed-form files are not checked, and a stage of only those spawns nothing.
fn fortitude_steps(input: &CheckInput<'_>, files: &[String]) -> Vec<Invocation> {
    let free_form: Vec<PathBuf> = files
        .iter()
        .map(|name| staged_path(input.scratch_root, name))
        .filter(|path| super::fortran_free_form(path))
        .collect();
    if free_form.is_empty() {
        return Vec::new();
    }
    let refs: Vec<&Path> = free_form.iter().map(PathBuf::as_path).collect();
    vec![commands::fortitude_check(
        &input.tool.binary,
        &refs,
        input.config,
    )]
}

/// One ty spawn over the staged files, each notebook as the cell script exec writes beside it, with the directories of the checked files and the resolves as extra search paths.
fn ty_steps(
    input: &CheckInput<'_>,
    files: &[String],
    around: &Surroundings<'_>,
    root: &str,
    made: &mut Made,
) -> Result<Vec<Invocation>, RunnerError> {
    const TOOL: &str = "ty";
    let mut checked: Vec<PathBuf> = Vec::with_capacity(files.len());
    for name in files {
        let file = staged_path(input.scratch_root, name);
        if file.extension().and_then(OsStr::to_str) != Some("ipynb") {
            checked.push(file);
            continue;
        }
        let bytes = around
            .sources
            .iter()
            .find(|source| source.path == *name)
            .map(|source| source.bytes.as_slice())
            .ok_or_else(|| execution(TOOL, format!("{name}: the plan has no source text")))?;
        let body = from_utf8(bytes)
            .map_err(|err| execution(TOOL, format!("{name}: notebook is not UTF-8: {err}")))?;
        let _validated = quality_notebook::validate(body)
            .map_err(|err| execution(TOOL, format!("{name}: {err}")))?;
        let script = quality_notebook::Notebook::parse(body)
            .map_err(|err| execution(TOOL, format!("{name}: {err}")))?
            .python_script()
            .ok_or_else(|| execution(TOOL, format!("{name}: unreadable cell source")))?;
        let mut script_name = file.into_os_string();
        script_name.push(".py");
        let script_path = PathBuf::from(script_name);
        made.files.push((
            tokenized(TOOL, root, script_path.as_os_str())?,
            script.source,
        ));
        checked.push(script_path);
    }
    if checked.is_empty() {
        return Ok(Vec::new());
    }
    let mut dirs: Vec<PathBuf> = Vec::new();
    let resolved: Vec<PathBuf> = around
        .resolves
        .iter()
        .map(|name| staged_path(input.scratch_root, name))
        .collect();
    for known in checked.iter().chain(resolved.iter()) {
        if let Some(parent) = known.parent()
            && !dirs.iter().any(|dir| dir == parent)
        {
            dirs.push(parent.to_path_buf());
        }
    }
    for extra in &input.tool.search_paths {
        if !dirs.contains(extra) {
            dirs.push(extra.clone());
        }
    }
    let refs: Vec<&Path> = checked.iter().map(PathBuf::as_path).collect();
    let dir_refs: Vec<&Path> = dirs.iter().map(PathBuf::as_path).collect();
    Ok(vec![commands::ty_check(
        &input.tool.binary,
        &refs,
        &dir_refs,
        input.config,
    )])
}

/// One thrift compile per file into one output directory exec makes first.
fn thrift_steps(
    input: &CheckInput<'_>,
    files: &[String],
    root: &str,
    made: &mut Made,
) -> Result<Vec<Invocation>, RunnerError> {
    const TOOL: &str = "thrift";
    let out = input.scratch_root.join(".dx-thrift-out");
    made.dirs.push(tokenized(TOOL, root, out.as_os_str())?);
    Ok(files
        .iter()
        .map(|name| {
            let file = staged_path(input.scratch_root, name);
            commands::thrift_check(&input.tool.binary, &file, input.scratch_root, &out)
        })
        .collect())
}

/// One fsharplint spawn over the staged files, with the compile context the F# aspect wrote among the tool files.
fn fsharplint_steps(
    input: &CheckInput<'_>,
    files: &[String],
    around: &Surroundings<'_>,
) -> Result<Vec<Invocation>, RunnerError> {
    const TOOL: &str = "fsharplint";
    if files.is_empty() {
        return Ok(Vec::new());
    }
    let pairs: Vec<(String, PathBuf)> = around
        .known
        .iter()
        .map(|name| (name.clone(), staged_path(input.scratch_root, name)))
        .collect();
    let context = RealBackend::fsharplint_context(TOOL, input.tool, input.scratch, &pairs)?;
    let compile: Vec<&Path> = context.compile.iter().map(PathBuf::as_path).collect();
    let references: Vec<&Path> = context.refs.iter().map(PathBuf::as_path).collect();
    let staged: Vec<PathBuf> = files
        .iter()
        .map(|name| staged_path(input.scratch_root, name))
        .collect();
    let refs: Vec<&Path> = staged.iter().map(PathBuf::as_path).collect();
    let flags = commands::FsharplintContext {
        compile: &compile,
        refs: &references,
        defines: &context.defines,
        langversion: &context.langversion,
    };
    Ok(vec![commands::fsharplint_check(
        &input.tool.binary,
        &refs,
        &flags,
        input.config,
    )])
}

/// The buf spawns of one stage, after the config check the full runner makes first: a format check per file, or one lint or build over the files with each import copy standing in for the file it matches, then the breaking check against the base image when one is named.
fn buf_steps(
    input: &CheckInput<'_>,
    files: &[String],
    around: &Surroundings<'_>,
    root: &str,
    made: &mut Made,
) -> Result<Vec<Invocation>, RunnerError> {
    const TOOL: &str = "buf";
    if let Some(text) = buf_config_text(input, around)? {
        check_buf_config(TOOL, &text)?;
    }
    let binary = &input.tool.binary;
    let scratch_root = input.scratch_root;
    let cwd = scratch_root.join(RealBackend::cwd_rel(TOOL, input.tool.config_rel.as_deref()));
    if input.capability == "format" {
        return Ok(files
            .iter()
            .map(|name| {
                let file = staged_path(scratch_root, name);
                commands::buf_format_check(binary, &[file.as_path()], &cwd, input.config)
            })
            .collect());
    }
    let mut candidates = Vec::with_capacity(around.resolves.len());
    for name in around.resolves {
        candidates.push((
            name.as_str(),
            staged_path(scratch_root, name),
            source(TOOL, name, around.sources)?.to_vec(),
        ));
    }
    let borrowed: Vec<(&str, &Path, Vec<u8>)> = candidates
        .iter()
        .map(|candidate| (candidate.0, candidate.1.as_path(), candidate.2.clone()))
        .collect();
    let mut targets: Vec<PathBuf> = Vec::with_capacity(files.len());
    for name in files {
        let copy = matching_import(name, source(TOOL, name, around.sources)?, &borrowed);
        targets.push(copy.unwrap_or_else(|| staged_path(scratch_root, name)));
    }
    let refs: Vec<&Path> = targets.iter().map(PathBuf::as_path).collect();
    let image_dir = scratch_root.join(".dx-buf-out");
    made.dirs
        .push(tokenized(TOOL, root, image_dir.as_os_str())?);
    let typecheck = input.capability == "typecheck";
    let mut steps = vec![if typecheck {
        commands::buf_build_check(
            binary,
            &refs,
            &cwd,
            input.config,
            &image_dir.join("image.binpb"),
        )
    } else {
        commands::buf_lint_check(binary, &refs, &cwd, input.config)
    }];
    if !typecheck && let Some(image) = breaking_image(TOOL, input.tool)? {
        steps.push(commands::buf_breaking_check(
            binary,
            &image,
            &cwd,
            input.config,
        ));
    }
    Ok(steps)
}

/// The text of the config the full runner would read: the bound one, or a `buf.yaml` the stage holds at its root.
fn buf_config_text(
    input: &CheckInput<'_>,
    around: &Surroundings<'_>,
) -> Result<Option<String>, RunnerError> {
    const TOOL: &str = "buf";
    let bytes = if input.config.is_some() {
        Some(input.tool.bound_config().ok_or_else(|| {
            execution(
                TOOL,
                "read config: the bound config was not staged".to_owned(),
            )
        })?)
    } else {
        around
            .sources
            .iter()
            .find(|source| source.path == "buf.yaml")
            .map(|source| source.bytes.as_slice())
            .or_else(|| {
                input
                    .tool
                    .tool_files
                    .iter()
                    .find(|entry| entry.0 == "buf.yaml")
                    .map(|entry| entry.1.as_slice())
            })
    };
    bytes.map(|found| text(TOOL, "config", found)).transpose()
}

/// One pkl-lsp spawn over the staged files, with the home directory it writes its caches to made first.
fn pkl_lsp_steps(
    input: &CheckInput<'_>,
    files: &[String],
    root: &str,
    made: &mut Made,
) -> Result<Vec<Invocation>, RunnerError> {
    const TOOL: &str = "pkl_lsp";
    if files.is_empty() {
        return Ok(Vec::new());
    }
    let staged: Vec<PathBuf> = files
        .iter()
        .map(|name| staged_path(input.scratch_root, name))
        .collect();
    let refs: Vec<&Path> = staged.iter().map(PathBuf::as_path).collect();
    made.dirs.push(tokenized(
        TOOL,
        root,
        input.scratch_root.join(PKL_LSP_HOME_REL).as_os_str(),
    )?);
    Ok(vec![super::scripting::pkl_lsp_invocation(
        input.tool,
        input.scratch_root,
        &refs,
    )?])
}

/// One qmllint spawn over the staged files, with the import roots the `qmldir` resolves name and, when a config is bound, the settings file exec copies into each source directory as the full runner does.
fn qmllint_steps(
    input: &CheckInput<'_>,
    files: &[String],
    sources: &[FileInput],
    root: &str,
    made: &mut Made,
) -> Result<Vec<Invocation>, RunnerError> {
    const TOOL: &str = "qmllint";
    let staged: Vec<PathBuf> = files
        .iter()
        .map(|name| staged_path(input.scratch_root, name))
        .collect();
    if staged.is_empty() {
        return Ok(Vec::new());
    }
    let mut decoded: Vec<(PathBuf, &str)> = Vec::new();
    for source in sources {
        if let Ok(body) = from_utf8(&source.bytes) {
            decoded.push((staged_path(input.scratch_root, &source.path), body));
        }
    }
    let roots = qml_import_roots_of_texts(decoded.iter().map(|pair| (pair.0.as_path(), pair.1)));
    if let Some(config) = input.config {
        let mut placed: Vec<PathBuf> = Vec::new();
        for file in &staged {
            let Some(dir) = file.parent() else {
                continue;
            };
            let target = dir.join(".qmllint.ini");
            if target == config || placed.contains(&target) {
                continue;
            }
            made.copies.push((
                tokenized(TOOL, root, config.as_os_str())?,
                tokenized(TOOL, root, target.as_os_str())?,
            ));
            placed.push(target);
        }
    }
    let refs: Vec<&Path> = staged.iter().map(PathBuf::as_path).collect();
    let root_refs: Vec<&Path> = roots.iter().map(PathBuf::as_path).collect();
    Ok(vec![commands::qmllint_check(
        &input.tool.binary,
        &refs,
        &root_refs,
        input.config.is_some(),
    )])
}

fn tflint_steps(input: &CheckInput<'_>, files: &[String]) -> Result<Vec<Invocation>, RunnerError> {
    let config = required("tflint", input)?;
    let staged: Vec<(String, PathBuf)> = files
        .iter()
        .map(|name| (name.clone(), staged_path(input.scratch_root, name)))
        .collect();
    Ok(group_by_parent(input.scratch_root, &staged)
        .iter()
        .map(|(dir, members)| {
            let names: Vec<&Path> = members
                .iter()
                .map(|member| Path::new(member.0.as_str()))
                .collect();
            commands::tflint_check(&input.tool.binary, dir, &names, config)
        })
        .collect())
}

/// One `redocly lint` per root, after the config check the full runner makes before it spawns anything.
fn redocly_steps(input: &CheckInput<'_>, files: &[String]) -> Result<Vec<Invocation>, RunnerError> {
    const TOOL: &str = "redocly";
    let config = required(TOOL, input)?;
    let bytes = input.tool.bound_config().ok_or_else(|| {
        execution(
            TOOL,
            format!("read config: {} is not staged", config.display()),
        )
    })?;
    api_spec_preflight::check_config(&text(TOOL, "config", bytes)?)
        .map_err(|err| execution(TOOL, err))?;
    let launch = ResolvedTool::direct(TOOL, &input.tool.binary);
    files
        .iter()
        .map(|name| {
            commands::redocly_check(&launch, Path::new(name), config)
                .map_err(|err| execution(TOOL, err.to_string()))
        })
        .collect()
}

/// One avro-tools run per file. An `.avsc` compile names every other schema the stage has, its files first, then the sibling files, then the resolved ones, as the full runner lists them.
fn avro_steps(
    input: &CheckInput<'_>,
    files: &[String],
    around: &Surroundings<'_>,
    out: &Path,
) -> Vec<Invocation> {
    let staged: Vec<PathBuf> = files
        .iter()
        .chain(around.siblings)
        .chain(around.resolves)
        .filter(|name| Path::new(name).extension().is_some_and(|ext| ext == "avsc"))
        .map(|name| staged_path(input.scratch_root, name))
        .collect();
    files
        .iter()
        .map(|name| {
            let file = staged_path(input.scratch_root, name);
            let deps: Vec<&Path> = staged
                .iter()
                .filter(|dep| **dep != file)
                .map(PathBuf::as_path)
                .collect();
            commands::avro_check(&input.tool.binary, &file, &deps, out)
        })
        .collect()
}

/// One `opa check` over the stage's files and then the resolved dependencies, each once.
fn opa_check_step(input: &CheckInput<'_>, files: &[String], resolves: &[String]) -> Invocation {
    let mut named: Vec<&str> = Vec::with_capacity(files.len().saturating_add(resolves.len()));
    for name in files.iter().chain(resolves).map(String::as_str) {
        if !named.contains(&name) {
            named.push(name);
        }
    }
    let paths: Vec<PathBuf> = named
        .iter()
        .map(|name| staged_path(input.scratch_root, name))
        .collect();
    let refs: Vec<&Path> = paths.iter().map(PathBuf::as_path).collect();
    commands::opa_check(&input.tool.binary, &refs)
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
/// One spotbugs run over the staged owned jars, with the auxiliary jars on its classpath.
fn spotbugs_step(tool_id: &str, input: &CheckInput<'_>) -> Result<Invocation, RunnerError> {
    let jars = |prefix: &str| -> Vec<PathBuf> {
        input
            .staged
            .iter()
            .filter(|name| name.starts_with(prefix) && super::has_extension(name, "jar"))
            .map(|name| input.scratch_root.join(name))
            .collect()
    };
    let owned = jars("dx-spotbugs/owned/");
    let auxiliary = jars("dx-spotbugs/aux/");
    let targets: Vec<&Path> = owned.iter().map(PathBuf::as_path).collect();
    let aux_refs: Vec<&Path> = auxiliary.iter().map(PathBuf::as_path).collect();
    commands::spotbugs_check(
        &input.tool.binary,
        &targets,
        &aux_refs,
        input.tool.args.first().map_or("default", String::as_str),
        input.config,
    )
    .map_err(|err| execution(tool_id, err.to_string()))
}

/// One `dialyzer` over the staged beams, which it reads from the input list the plan writes first; an app with no owned beam spawns nothing.
fn dialyzer_steps(
    input: &CheckInput<'_>,
    root: &str,
    made: &mut Made,
) -> Result<Vec<Invocation>, RunnerError> {
    const TOOL: &str = "dialyzer";
    let Some(setup) =
        super::scripting::dialyzer_setup(&input.tool.binary, input.staged, input.scratch_root)
    else {
        return Ok(Vec::new());
    };
    made.files.push((
        tokenized(TOOL, root, setup.input_list.as_os_str())?,
        tokenized(TOOL, root, OsStr::new(&setup.input_text))?,
    ));
    Ok(vec![setup.invocation])
}

/// The jars whose semanticdb exec extracts before a scalafix spawn, and where, as templates.
pub(super) fn scalafix_extracts(
    staged: &[&str],
    scratch_root: &Path,
    root: &str,
) -> Result<Vec<(String, String)>, RunnerError> {
    super::staging::scalafix_classpath(staged, scratch_root)
        .extracts
        .iter()
        .map(|extract| {
            Ok((
                tokenized("scalafix", root, extract.0.as_os_str())?,
                tokenized("scalafix", root, extract.1.as_os_str())?,
            ))
        })
        .collect()
}

/// One scalafix check over the stage's files, with the semanticdb of every owned jar extracted for its classpath first.
fn scalafix_steps(
    input: &CheckInput<'_>,
    files: &[String],
    root: &str,
    made: &mut Made,
) -> Result<Vec<Invocation>, RunnerError> {
    const TOOL: &str = "scalafix";
    let owned: Vec<PathBuf> = files
        .iter()
        .map(|name| staged_path(input.scratch_root, name))
        .collect();
    let refs: Vec<&Path> = owned.iter().map(PathBuf::as_path).collect();
    let found = super::staging::scalafix_classpath(input.staged, input.scratch_root);
    made.extracts = scalafix_extracts(input.staged, input.scratch_root, root)?;
    let jars: Vec<&Path> = found.classpath.iter().map(PathBuf::as_path).collect();
    let context = commands::ScalafixContext {
        config: required(TOOL, input)?,
        sourceroot: input.scratch_root,
        classpath: &jars,
    };
    commands::scalafix_check(&input.tool.binary, &refs, &context)
        .map(|invocation| vec![invocation])
        .map_err(|err| execution(TOOL, err.to_string()))
}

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
            ..Explicit::default()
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
        ..Explicit::default()
    })
}

/// The directory a tool of this kind makes under the scratch root for its report, and the report path inside it.
fn work_report(
    input: &CheckInput<'_>,
    tool_id: &str,
    dir: &str,
    report_name: &str,
    root: &str,
) -> Result<(PathBuf, PathBuf, Made), RunnerError> {
    let work = input.scratch_root.join(dir);
    let report = work.join(report_name);
    let mut made = Made::default();
    made.dirs.push(tokenized(tool_id, root, work.as_os_str())?);
    made.outputs
        .push(tokenized(tool_id, root, report.as_os_str())?);
    Ok((work, report, made))
}

/// One `jet` run over the staged project, reporting into a file it is told to write.
fn jet(input: &CheckInput<'_>, files: &[String], root: &str) -> Result<Explicit, RunnerError> {
    const TOOL: &str = "jet";
    if files.is_empty() {
        return Ok(Explicit {
            invocations: Vec::new(),
            made: Made::default(),
            ..Explicit::default()
        });
    }
    let (_, report, made) = work_report(input, TOOL, ".dx-jet", "report.json", root)?;
    Ok(Explicit {
        invocations: vec![commands::jet_check(
            &input.tool.binary,
            &input.scratch_root.join("dx-jet/config.toml"),
            input.scratch_root,
            &report,
        )],
        made,
        ..Explicit::default()
    })
}

/// One `lint.jl` run over the staged files, reporting into a file it is told to write; the shipped config is made when the consumer binds none.
fn julialint(
    input: &CheckInput<'_>,
    files: &[String],
    root: &str,
) -> Result<Explicit, RunnerError> {
    const TOOL: &str = "julialint";
    if files.is_empty() {
        return Ok(Explicit {
            invocations: Vec::new(),
            made: Made::default(),
            ..Explicit::default()
        });
    }
    let (work, report, mut made) = work_report(input, TOOL, ".dx-julialint", "report.json", root)?;
    let config = if let Some(path) = input.config {
        path.to_path_buf()
    } else {
        let path = work.join("JuliaLint.toml");
        made.files.push((
            tokenized(TOOL, root, path.as_os_str())?,
            super::JULIALINT_SHIPPED.to_owned(),
        ));
        path
    };
    let staged: Vec<PathBuf> = files
        .iter()
        .map(|name| staged_path(input.scratch_root, name))
        .collect();
    let refs: Vec<&Path> = staged.iter().map(PathBuf::as_path).collect();
    Ok(Explicit {
        invocations: vec![commands::julialint_check(
            &input.tool.binary,
            &work,
            &report,
            &config,
            &refs,
        )],
        made,
        ..Explicit::default()
    })
}

/// One `lua-language-server --check` over the scratch root, with the `.luarc.json` it reads made first.
fn luals(input: &CheckInput<'_>, files: &[String], root: &str) -> Result<Explicit, RunnerError> {
    const TOOL: &str = "luals";
    let config = required(TOOL, input)?;
    if files.is_empty() {
        return Ok(Explicit {
            invocations: Vec::new(),
            made: Made::default(),
            ..Explicit::default()
        });
    }
    let bytes = input.tool.bound_config().ok_or_else(|| {
        execution(
            TOOL,
            format!("read luals config: {} is not staged", config.display()),
        )
    })?;
    let consumer: Value = serde_json::from_slice(bytes).map_err(|err| {
        execution(
            TOOL,
            format!("luals config is not plain JSON (.jsonc is unsupported): {err}"),
        )
    })?;
    let (work, report, mut made) = work_report(input, TOOL, ".dx-luals", "check.json", root)?;
    // The text is JSON, so the library path carries the escaped root token.
    let library = input
        .staged
        .iter()
        .any(|name| name.starts_with("dx-luals/mod/"))
        .then(|| PathBuf::from(format!("{SCRATCH_JSON}/dx-luals/mod")));
    let luarc = work.join("luarc.json");
    made.files.push((
        tokenized(TOOL, root, luarc.as_os_str())?,
        commands::luals_luarc(&consumer, library.as_deref(), &["dx-luals", ".dx-luals"]),
    ));
    Ok(Explicit {
        invocations: vec![commands::luals_check(
            &input.tool.binary,
            input.scratch_root,
            &work,
            &report,
            &luarc,
        )],
        made,
        ..Explicit::default()
    })
}

/// Per module directory, the module-source preflight, then `terraform init`, then `terraform validate`. Init and validate run only after the step before them exited 0, and the parse takes them only when the preflight and init found nothing.
fn terraform(
    input: &CheckInput<'_>,
    files: &[String],
    root: &str,
) -> Result<Explicit, RunnerError> {
    const TOOL: &str = "terraform";
    let preflight = preflight_binary(TOOL, input.tool)?;
    let (mirrors, stand_in) =
        terraform_mirrors(input.tool, Path::new(EXECROOT), input.scratch_root);
    let mut made = Made::default();
    if stand_in {
        for empty in &mirrors {
            made.dirs.push(tokenized(TOOL, root, empty.as_os_str())?);
        }
    }
    let mirror_refs: Vec<&Path> = mirrors.iter().map(PathBuf::as_path).collect();
    let sources: Vec<(String, PathBuf)> = files
        .iter()
        .filter(|name| super::has_extension(name, "tf") || name.ends_with(".tf.json"))
        .map(|name| (name.clone(), staged_path(input.scratch_root, name)))
        .collect();
    let mut explicit = Explicit::default();
    for dir in group_by_parent(input.scratch_root, &sources).keys() {
        let abs_dir = if dir == "." {
            input.scratch_root.to_path_buf()
        } else {
            input.scratch_root.join(dir)
        };
        let gated = Gate {
            if_ok: true,
            optional: true,
        };
        explicit.invocations.push(preflight_invocation(
            preflight,
            terraform_preflight::MODE_INIT,
            input.scratch_root,
            &[&abs_dir],
        ));
        explicit.gates.push(Gate::default());
        explicit.invocations.push(commands::terraform_init(
            &input.tool.binary,
            &abs_dir,
            &mirror_refs,
        ));
        explicit.gates.push(gated);
        explicit
            .invocations
            .push(commands::terraform_validate(&input.tool.binary, &abs_dir));
        explicit.gates.push(gated);
    }
    explicit.made = made;
    Ok(explicit)
}

/// Per staged file, the module-source preflight for a Terraform file, then `trivy config` over it when the preflight found nothing; one `trivy config` over the chart directory for a chart. Bicep files scan through their own flow, which has no split plan.
/// One `bicep build` per file, each writing its ARM template into one directory, then one scan of that directory; a file that does not compile is left out of it, so the scan may find nothing to read.
fn bicep_scan(
    input: &CheckInput<'_>,
    files: &[String],
    bicep: &Path,
    cache: &Path,
    severities: &[&str],
) -> Explicit {
    let arm_dir = input.scratch_root.join(ARM_DIR_REL);
    let mut explicit = Explicit::default();
    for (index, name) in files.iter().enumerate() {
        explicit.invocations.push(commands::bicep_build_stdout(
            bicep,
            &staged_path(input.scratch_root, name),
        ));
        explicit.gates.push(Gate::default());
        explicit
            .stdout_to
            .push(Some(format!("{SCRATCH}/{ARM_DIR_REL}/{index}.json")));
    }
    explicit.invocations.push(commands::trivy_config_check(
        &input.tool.binary,
        &arm_dir,
        cache,
        severities,
    ));
    explicit.gates.push(Gate {
        if_ok: false,
        optional: true,
    });
    explicit.stdout_to.push(None);
    explicit.made.dirs.push(format!("{SCRATCH}/{ARM_DIR_REL}"));
    explicit
}

fn trivy_config(input: &CheckInput<'_>, files: &[String]) -> Result<Explicit, RunnerError> {
    const TOOL: &str = "trivy_config";
    let owned = trivy_severities(TOOL, input.tool, input.config)?;
    let severities: Vec<&str> = owned.iter().map(String::as_str).collect();
    let cache = input.scratch_root.join("dx-trivy-cache");
    let mut explicit = Explicit::default();
    if let Some(bicep) = input
        .tool
        .path_tools
        .iter()
        .find(|helper| helper.name == "bicep")
    {
        return Ok(bicep_scan(input, files, &bicep.binary, &cache, &severities));
    }
    if let Some(chart_root) = helm_chart_root(input.tool) {
        let chart = if chart_root.is_empty() {
            input.scratch_root.to_path_buf()
        } else {
            staged_path(input.scratch_root, &chart_root)
        };
        explicit.invocations.push(commands::trivy_config_check(
            &input.tool.binary,
            &chart,
            &cache,
            &severities,
        ));
        return Ok(explicit);
    }
    for name in files {
        let file = staged_path(input.scratch_root, name);
        if terraform_preflight::is_terraform(&file) {
            explicit.invocations.push(preflight_invocation(
                preflight_binary(TOOL, input.tool)?,
                terraform_preflight::MODE_FILE,
                input.scratch_root,
                &[&file],
            ));
            explicit.gates.push(Gate::default());
            explicit.invocations.push(commands::trivy_config_check(
                &input.tool.binary,
                &file,
                &cache,
                &severities,
            ));
            explicit.gates.push(Gate {
                if_ok: true,
                optional: false,
            });
        } else {
            explicit.invocations.push(commands::trivy_config_check(
                &input.tool.binary,
                &file,
                &cache,
                &severities,
            ));
            explicit.gates.push(Gate::default());
        }
    }
    Ok(explicit)
}
