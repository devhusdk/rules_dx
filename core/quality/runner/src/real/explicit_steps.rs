use super::avro::needed_schemas;
use super::check::{
    cue_module_file, cue_vet_group, cue_vet_spec, group_by_parent, terraform_mirrors,
};
use super::config_tools::{
    ARM_DIR_REL, DOCKER_ARCHIVE_REL, helm_chart_root, preflight_binary, preflight_invocation,
    structure_test_configs, terraform_scans, trivy_severities,
};
use super::schema::{
    breaking_image, buf_module_paths, check_buf_config, matching_import, module_of,
};
use super::split::{CheckInput, SplitCheck, tokenized};
use super::sqlfluff::plan_sqlfluff;
use super::staging::{SCALAFIX_SCALAFMT_REL, qml_import_roots_of_texts};
use super::tool_env::Made;
use super::{Invocation, PKL_LSP_HOME_REL, RealBackend, RealTool, RunnerError, execution};
use crate::FileInput;
use alloc::collections::{BTreeMap, BTreeSet};
use core::iter;
use core::str::from_utf8;
use jsonc_parser::ParseOptions;
use quality_commands::commands;
use quality_commands::launch::ResolvedTool;
use quality_exec_schema::schema::{EXECROOT, IF_CHANGED, Rendered, SCRATCH_JSON, StdoutTo};
use quality_plan_types::cue::cue_module_roots;
use quality_plan_types::{
    JET_REPORT_REL, JULIALINT_REPORT_REL, LUALS_REPORT_REL, OCI_LAYOUT_DIR_REL, ZANUDA_REPORT_REL,
};
use quality_preflight::api_spec_preflight;
use quality_preflight::terraform_preflight;
use serde_json::Value;
use std::ffi::OsStr;
use std::path::{Component, Path, PathBuf};

pub(super) const SPLIT_CHECKS: &[SplitCheck] = &[
    row("ast_grep"),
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
    row("schema_check"),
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

pub(crate) struct Surroundings<'plan> {
    pub check_only: &'plan [String],
    pub known: &'plan BTreeSet<String>,
    pub listed: &'plan [String],
    pub resolves: &'plan [String],
    pub siblings: &'plan [String],
    pub sources: &'plan [FileInput],
}

#[derive(Default)]
pub(super) struct Explicit {
    pub checked: Vec<Option<Vec<String>>>,
    pub if_ok: Vec<bool>,
    pub invocations: Vec<Invocation>,
    pub made: Made,
    pub rendered: Vec<Option<Rendered>>,
    pub stdout_to: Vec<Option<StdoutTo>>,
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
            staged_path(input.scratch_root, OCI_LAYOUT_DIR_REL).as_os_str(),
        )?,
    ));
    made.files.push((
        tokenized(
            TOOL,
            root,
            staged_path(input.scratch_root, commands::TRIVY_IMAGE_IGNORE_REL).as_os_str(),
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
    let archive = staged_path(input.scratch_root, DOCKER_ARCHIVE_REL);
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

fn schema_import_path<'name>(name: &'name str, around: &Surroundings<'_>) -> &'name str {
    let bytes_of = |path: &str| {
        around
            .sources
            .iter()
            .find(|source| source.path == path)
            .map(|source| &source.bytes)
    };
    let Some(own) = bytes_of(name) else {
        return name;
    };
    iter::successors(Some(name), |path| {
        path.split_once('/').map(|(_, rest)| rest)
    })
    .skip(1)
    .find(|shorter| {
        around.resolves.iter().any(|resolved| resolved == shorter) && bytes_of(shorter) == Some(own)
    })
    .unwrap_or(name)
}

pub(super) fn staged_path(root: &Path, rel: &str) -> PathBuf {
    let mut path = root.to_path_buf();
    for component in Path::new(rel).components() {
        if let Component::Normal(part) = component {
            path.push(part);
        }
    }
    path
}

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
                | "schema_check"
                | "terraform"
                | "thrift"
                | "ty"
        ),
        "lint" => matches!(
            tool_id,
            "ast_grep"
                | "avro_tools"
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

pub(crate) fn reads_tool_files(tool_id: &str) -> bool {
    matches!(tool_id, "fsharplint" | "helm" | "sqlfluff" | "trivy_config")
}

pub(crate) fn reads_staged_names(tool_id: &str) -> bool {
    matches!(tool_id, "dialyzer" | "weeder")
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
            .map(|name| {
                let imported = schema_import_path(name, around);
                commands::capnp_check(binary, Path::new(imported), input.scratch_root)
            })
            .collect(),
        "flatc" => {
            let out = input.scratch_root.join(".dx-flatc-out");
            files
                .iter()
                .map(|name| {
                    let file = staged_path(input.scratch_root, name);
                    commands::flatc_check(
                        binary,
                        &file,
                        input.scratch_root,
                        &out,
                        input.capability == "lint",
                    )
                })
                .collect()
        }
        "thrift" => thrift_steps(input, files, root, &mut made)?,
        "trivy_image_config" => trivy_steps(input, files, root, &mut made)?,
        "container_structure_test" => structure_test_steps(input, files, root, &mut made)?,
        "cue" => return cue(input, files, around),
        "opa" => vec![opa_check_step(input, files, around.resolves)],
        "pkl" => pkl_steps(input, files),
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
            vec![commands::pmd_check(
                binary,
                &refs,
                required(tool_id, input)?,
            )]
        }
        "buf" => buf_steps(input, files, around, root, &mut made)?,
        "fortitude" => return Ok(fortitude(input, files)),
        "fsharplint" => fsharplint_steps(input, files, around)?,
        "pkl_lsp" => pkl_lsp_steps(input, files, root, &mut made)?,
        "qmllint" => qmllint_steps(input, files, around.sources, root, &mut made)?,
        "tflint" => return tflint(input, files),
        "ast_grep" => {
            let checked = with_python_scripts(tool_id, input, files, around, root, &mut made)?;
            let refs: Vec<&Path> = checked.iter().map(PathBuf::as_path).collect();
            vec![commands::ast_grep_check(
                binary,
                &refs,
                required(tool_id, input)?,
            )]
        }
        "ty" => ty_steps(input, files, around, root, &mut made)?,
        "redocly" => redocly_steps(input, files)?,
        "markdown_check" => vec![markdown_step(input, files, root, &mut made)?],
        "scalafix" => scalafix_steps(input, root, &mut made)?,
        "weeder" => weeder_step(input, root, &mut made)?,
        "dialyzer" => dialyzer_steps(input, root, &mut made)?,
        "spotbugs" => vec![super::jvm::spotbugs_invocation(
            tool_id,
            input.tool,
            input.staged,
            input.scratch_root,
            input.config,
        )?],
        "schema_check" => {
            let groups = serde_json::json!({"schemas": around.listed, "sources": files});
            vec![listed_files_step(
                tool_id,
                input,
                &groups,
                &[],
                root,
                &mut made,
            )?]
        }
        "sqlfluff" => return sqlfluff(input, files, root),
        "terraform" => return terraform(input, files, root),
        "helm" => return super::helm::plan(input, around.sources, root),
        "trivy_config" => return trivy_config(input, files, around, root),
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
    let checked = match tool_id {
        "avro_tools" | "capnp" | "flatc" | "pkl" | "redocly" | "thrift" => {
            files.iter().map(|name| Some(vec![name.clone()])).collect()
        }
        "buf" if input.capability == "format" => {
            files.iter().map(|name| Some(vec![name.clone()])).collect()
        }
        "regal" => vec![Some(files.to_vec())],
        _ => Vec::new(),
    };
    Ok(Explicit {
        checked,
        invocations,
        made,
        ..Explicit::default()
    })
}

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
        explicit.checked.push(Some(
            files
                .iter()
                .zip(&staged)
                .filter(|(_, path)| run.files.contains(path))
                .map(|(name, _)| name.clone())
                .collect(),
        ));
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
        &input.tool.args,
        &relative,
        config,
    )])
}

fn fortitude(input: &CheckInput<'_>, files: &[String]) -> Explicit {
    let free_form: Vec<&String> = files
        .iter()
        .filter(|name| super::fortran_free_form(Path::new(name)))
        .collect();
    if free_form.is_empty() {
        return Explicit::default();
    }
    let staged: Vec<PathBuf> = free_form
        .iter()
        .map(|name| staged_path(input.scratch_root, name))
        .collect();
    let refs: Vec<&Path> = staged.iter().map(PathBuf::as_path).collect();
    Explicit {
        checked: vec![Some(free_form.into_iter().cloned().collect())],
        invocations: vec![commands::fortitude_check(
            &input.tool.binary,
            &refs,
            input.config,
        )],
        ..Explicit::default()
    }
}

fn with_python_scripts(
    tool_id: &str,
    input: &CheckInput<'_>,
    files: &[String],
    around: &Surroundings<'_>,
    root: &str,
    made: &mut Made,
) -> Result<Vec<PathBuf>, RunnerError> {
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
            .ok_or_else(|| execution(tool_id, format!("{name}: the plan has no source text")))?;
        let body = from_utf8(bytes)
            .map_err(|err| execution(tool_id, format!("{name}: notebook is not UTF-8: {err}")))?;
        let _validated = quality_notebook::validate(body)
            .map_err(|err| execution(tool_id, format!("{name}: {err}")))?;
        let script = quality_notebook::Notebook::parse(body)
            .map_err(|err| execution(tool_id, format!("{name}: {err}")))?
            .python_script()
            .ok_or_else(|| execution(tool_id, format!("{name}: unreadable cell source")))?;
        let mut script_name = file.into_os_string();
        script_name.push(".py");
        let script_path = PathBuf::from(script_name);
        made.files.push((
            tokenized(tool_id, root, script_path.as_os_str())?,
            script.source,
        ));
        checked.push(script_path);
    }
    Ok(checked)
}

fn ty_steps(
    input: &CheckInput<'_>,
    files: &[String],
    around: &Surroundings<'_>,
    root: &str,
    made: &mut Made,
) -> Result<Vec<Invocation>, RunnerError> {
    let checked = with_python_scripts("ty", input, files, around, root, made)?;
    if checked.is_empty() {
        return Ok(Vec::new());
    }
    let resolved: Vec<PathBuf> = around
        .resolves
        .iter()
        .map(|name| staged_path(input.scratch_root, name))
        .collect();
    let extras: Vec<PathBuf> = input
        .tool
        .search_paths
        .iter()
        .map(|dir| staged_import_root(input.scratch_root, dir))
        .collect();
    let dirs = ty_search_dirs(&checked, &resolved, &extras);
    for dir in ty_config_dirs(input.tool.bound_config().unwrap_or_default()) {
        let path = staged_path(input.scratch_root, &dir);
        made.dirs.push(tokenized("ty", root, path.as_os_str())?);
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

fn ty_config_dirs(config: &[u8]) -> Vec<String> {
    let table: Option<toml::Table> = from_utf8(config).ok().and_then(|text| text.parse().ok());
    let environment = table.as_ref().and_then(|table| table.get("environment"));
    ["root", "extra-paths"]
        .iter()
        .filter_map(|key| environment?.get(key)?.as_array())
        .flatten()
        .filter_map(toml::Value::as_str)
        .filter(|dir| {
            Path::new(dir)
                .components()
                .all(|part| matches!(part, Component::CurDir | Component::Normal(_)))
        })
        .map(str::to_owned)
        .collect()
}

pub(super) fn staged_import_root(scratch: &Path, dir: &Path) -> PathBuf {
    match dir.strip_prefix(EXECROOT) {
        Ok(inside) if !inside.starts_with("bazel-out") && !inside.starts_with("external") => {
            staged_path(scratch, &inside.to_string_lossy())
        }
        Ok(_) | Err(_) => dir.to_path_buf(),
    }
}

pub(super) fn ty_search_dirs(
    checked: &[PathBuf],
    resolved: &[PathBuf],
    extras: &[PathBuf],
) -> Vec<PathBuf> {
    let packages: BTreeSet<&Path> = checked
        .iter()
        .chain(resolved)
        .filter(|file| {
            file.file_name()
                .is_some_and(|name| name == "__init__.py" || name == "__init__.pyi")
        })
        .filter_map(|file| file.parent())
        .collect();
    let import_root = |file: &PathBuf| {
        let dir = file
            .ancestors()
            .skip(1)
            .find(|dir| !packages.contains(dir))?;
        let inside_a_root = extras
            .iter()
            .any(|root| dir != root.as_path() && dir.starts_with(root));
        let is_a_root = extras.iter().any(|root| dir == root.as_path());
        (is_a_root || !inside_a_root).then(|| dir.to_path_buf())
    };
    let mut dirs: Vec<PathBuf> = Vec::new();
    for dir in checked.iter().filter_map(import_root) {
        if !dirs.contains(&dir) {
            dirs.push(dir);
        }
    }
    let mut dependencies: Vec<PathBuf> = Vec::new();
    for dir in resolved.iter().filter_map(import_root) {
        if !dirs.contains(&dir) && !dependencies.contains(&dir) {
            dependencies.push(dir);
        }
    }
    dependencies.sort_by_cached_key(|dir| dir.to_string_lossy().replace('\\', "/"));
    dirs.extend(dependencies);
    for extra in extras {
        if !dirs.contains(extra) {
            dirs.push(extra.clone());
        }
    }
    dirs
}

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
        assembly: &context.assembly,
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

fn buf_steps(
    input: &CheckInput<'_>,
    files: &[String],
    around: &Surroundings<'_>,
    root: &str,
    made: &mut Made,
) -> Result<Vec<Invocation>, RunnerError> {
    const TOOL: &str = "buf";
    let modules = if let Some(text) = buf_config_text(input, around)? {
        check_buf_config(TOOL, &text)?;
        buf_module_paths(TOOL, &text)?
    } else {
        Vec::new()
    };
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
    let mut module_roots = Vec::new();
    for name in files {
        let original = staged_path(scratch_root, name);
        if let Some(module) = module_of(&modules, name, &borrowed) {
            module_roots.push(module.clone());
            targets.push(original);
            continue;
        }
        let copy = matching_import(name, source(TOOL, name, around.sources)?, &borrowed);
        targets.push(copy.unwrap_or(original));
    }
    if let Some(first) = module_roots.first() {
        for import in &borrowed {
            let present = modules.iter().any(|module| {
                let path = format!("{module}/{}", import.0);
                around.sources.iter().any(|found| found.path == path)
            });
            if present {
                continue;
            }
            let staged = staged_path(&cwd, &format!("{first}/{}", import.0));
            made.files.push((
                tokenized(TOOL, root, staged.as_os_str())?,
                text(TOOL, import.0, &import.2)?,
            ));
        }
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
        let originals = originals_of_copies(input.scratch_root, around, &borrowed);
        let excluded: Vec<&Path> = originals
            .iter()
            .filter_map(|original| original.strip_prefix(&cwd).ok())
            .filter(|original| {
                !module_roots
                    .iter()
                    .any(|module| original.starts_with(module))
            })
            .collect();
        steps.push(commands::buf_breaking_check(
            binary,
            &image,
            &excluded,
            &cwd,
            input.config,
        ));
    }
    Ok(steps)
}

fn originals_of_copies(
    scratch_root: &Path,
    around: &Surroundings<'_>,
    copies: &[(&str, &Path, Vec<u8>)],
) -> Vec<PathBuf> {
    let mut originals = Vec::new();
    for found in around.sources {
        let staged = staged_path(scratch_root, &found.path);
        if matching_import(&found.path, &found.bytes, copies).is_some_and(|copy| copy != staged) {
            originals.push(staged);
        }
    }
    originals
}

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
        staged_path(input.scratch_root, PKL_LSP_HOME_REL).as_os_str(),
    )?);
    Ok(vec![super::scripting::pkl_lsp_invocation(
        input.tool,
        input.scratch_root,
        &refs,
    )?])
}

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

fn tflint(input: &CheckInput<'_>, files: &[String]) -> Result<Explicit, RunnerError> {
    let config = required("tflint", input)?;
    let staged: Vec<(String, PathBuf)> = files
        .iter()
        .map(|name| (name.clone(), staged_path(input.scratch_root, name)))
        .collect();
    let groups = group_by_parent(input.scratch_root, &staged);
    Ok(Explicit {
        checked: groups
            .values()
            .map(|members| Some(members.iter().map(|member| member.1.clone()).collect()))
            .collect(),
        invocations: groups
            .iter()
            .map(|(dir, members)| {
                let names: Vec<&Path> = members
                    .iter()
                    .map(|member| Path::new(member.0.as_str()))
                    .collect();
                commands::tflint_check(&input.tool.binary, dir, &names, config)
            })
            .collect(),
        ..Explicit::default()
    })
}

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

fn avro_steps(
    input: &CheckInput<'_>,
    files: &[String],
    around: &Surroundings<'_>,
    out: &Path,
) -> Vec<Invocation> {
    let staged: BTreeSet<&str> = files
        .iter()
        .chain(around.siblings)
        .chain(around.resolves)
        .map(String::as_str)
        .filter(|name| Path::new(name).extension().is_some_and(|ext| ext == "avsc"))
        .collect();
    let schemas: Vec<(&str, Option<&[u8]>)> = staged
        .into_iter()
        .map(|name| (name, source("avro_tools", name, around.sources).ok()))
        .collect();
    let needed = needed_schemas(&schemas);
    files
        .iter()
        .map(|name| {
            let deps: Vec<PathBuf> = needed
                .get(name.as_str())
                .into_iter()
                .flatten()
                .map(|dep| staged_path(input.scratch_root, dep))
                .collect();
            commands::avro_check(
                &input.tool.binary,
                &staged_path(input.scratch_root, name),
                &deps.iter().map(PathBuf::as_path).collect::<Vec<_>>(),
                out,
            )
        })
        .collect()
}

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
    commands::opa_check(&input.tool.binary, &input.tool.args, &refs)
}

fn cue(
    input: &CheckInput<'_>,
    files: &[String],
    around: &Surroundings<'_>,
) -> Result<Explicit, RunnerError> {
    const TOOL: &str = "cue";
    let modules = cue_module_roots(
        files
            .iter()
            .chain(around.resolves)
            .chain(around.siblings)
            .map(String::as_str),
    );
    let mut groups: BTreeMap<_, Vec<String>> = BTreeMap::new();
    for name in files.iter().filter(|name| !cue_module_file(name)) {
        let bytes = source(TOOL, name, around.sources)?;
        groups
            .entry(cue_vet_group(&modules, name, &text(TOOL, name, bytes)?))
            .or_default()
            .push(name.clone());
    }
    let mut explicit = Explicit::default();
    for ((root, dir, package), members) in groups {
        let target = cue_vet_spec(&root, &dir, &package);
        explicit.invocations.push(commands::cue_vet(
            &input.tool.binary,
            &[Path::new(&target)],
            &root,
        ));
        explicit.checked.push(Some(members));
    }
    Ok(explicit)
}

fn pkl_steps(input: &CheckInput<'_>, files: &[String]) -> Vec<Invocation> {
    files
        .iter()
        .map(|name| {
            commands::pkl_eval(
                &input.tool.binary,
                &staged_path(input.scratch_root, name),
                input.scratch_root,
            )
        })
        .collect()
}

fn markdown_step(
    input: &CheckInput<'_>,
    files: &[String],
    root: &str,
    made: &mut Made,
) -> Result<Invocation, RunnerError> {
    const TOOL: &str = "markdown_check";
    let kind_text = match input.tool.bound_config() {
        Some(bytes) => text(TOOL, "config", bytes)?,
        None => super::web::MARKDOWN_CHECK_DEFAULT_KINDS.to_owned(),
    };
    let options: Vec<&str> = kind_text
        .lines()
        .filter(|line| !line.trim().is_empty())
        .flat_map(|kind| ["--kind", kind])
        .collect();
    let groups = serde_json::json!({"sources": files});
    listed_files_step(TOOL, input, &groups, &options, root, made)
}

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

fn listed_files_step(
    tool_id: &str,
    input: &CheckInput<'_>,
    groups: &Value,
    options: &[&str],
    root: &str,
    made: &mut Made,
) -> Result<Invocation, RunnerError> {
    let list = staged_path(input.scratch_root, &format!(".dx-file-list/{tool_id}.json"));
    made.files.push((
        tokenized(tool_id, root, list.as_os_str())?,
        groups.to_string(),
    ));
    Ok(commands::listed_files_check(
        &input.tool.binary,
        input.scratch_root,
        &list,
        options,
    ))
}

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

pub(super) fn scalafix_args(tool: &RealTool) -> Vec<String> {
    let scala_2_imports = tool
        .tool_files
        .iter()
        .find(|entry| entry.0 == SCALAFIX_SCALAFMT_REL)
        .filter(|entry| super::scalafmt_dialect::declares_scala_2(&entry.1))
        .map(|_| "--settings.OrganizeImports.targetDialect=Scala2".to_owned());
    iter::once(format!("{IF_CHANGED}--syntactic"))
        .chain(tool.args.iter().cloned())
        .chain(scala_2_imports)
        .collect()
}

fn scalafix_steps(
    input: &CheckInput<'_>,
    root: &str,
    made: &mut Made,
) -> Result<Vec<Invocation>, RunnerError> {
    const TOOL: &str = "scalafix";
    let found = super::staging::scalafix_classpath(input.staged, input.scratch_root);
    made.extracts = scalafix_extracts(input.staged, input.scratch_root, root)?;
    let jars: Vec<&Path> = found.classpath.iter().map(PathBuf::as_path).collect();
    let context = commands::ScalafixContext {
        args: &scalafix_args(input.tool),
        config: required(TOOL, input)?,
        sourceroot: input.scratch_root,
        classpath: &jars,
    };
    commands::scalafix_check(&input.tool.binary, input.refs, &context)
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
    let config = staged_path(input.scratch_root, super::weeder::CONFIG_FILE);
    made.files.push((
        tokenized(TOOL, root, config.as_os_str())?,
        super::weeder::config(&input.tool.args, input.staged)
            .map_err(|message| execution(TOOL, message))?,
    ));
    let hie = staged_path(input.scratch_root, super::weeder::HIE_REL);
    Ok(vec![commands::weeder_check(
        &input.tool.binary,
        &config,
        &hie,
    )])
}

pub(super) fn source<'bytes>(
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
    let shipped_lints = shipped(super::ZANUDA_SHIPPED);
    let enabled = match input.tool.bound_config() {
        Some(bytes) => shipped(&text(TOOL, "config", bytes)?),
        None => shipped_lints.clone(),
    };
    let disabled: Vec<&str> = shipped_lints
        .iter()
        .map(String::as_str)
        .chain(super::ZANUDA_OPT_IN.iter().copied())
        .filter(|lint| !enabled.iter().any(|kept| kept == lint))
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
            staged_path(input.scratch_root, &rel).display()
        ));
    }
    if lines.is_empty() {
        return Ok(Explicit {
            invocations: Vec::new(),
            made: Made::default(),
            ..Explicit::default()
        });
    }
    let (work, report, mut made) = work_report(input, TOOL, ZANUDA_REPORT_REL, root)?;
    let list = work.join("list.tsv");
    made.files.push((
        tokenized(TOOL, root, list.as_os_str())?,
        tokenized(TOOL, root, OsStr::new(&format!("{}\n", lines.join("\n"))))?,
    ));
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

fn work_report(
    input: &CheckInput<'_>,
    tool_id: &str,
    report_rel: &str,
    root: &str,
) -> Result<(PathBuf, PathBuf, Made), RunnerError> {
    let report = staged_path(input.scratch_root, report_rel);
    let mut work = report.clone();
    let _parent = work.pop();
    let mut made = Made::default();
    made.dirs.push(tokenized(tool_id, root, work.as_os_str())?);
    made.outputs
        .push(tokenized(tool_id, root, report.as_os_str())?);
    Ok((work, report, made))
}

fn jet(input: &CheckInput<'_>, files: &[String], root: &str) -> Result<Explicit, RunnerError> {
    const TOOL: &str = "jet";
    if files.is_empty() {
        return Ok(Explicit {
            invocations: Vec::new(),
            made: Made::default(),
            ..Explicit::default()
        });
    }
    let (_, report, made) = work_report(input, TOOL, JET_REPORT_REL, root)?;
    Ok(Explicit {
        invocations: vec![commands::jet_check(
            &input.tool.binary,
            &staged_path(input.scratch_root, "dx-jet/config.toml"),
            input.scratch_root,
            &report,
        )],
        made,
        ..Explicit::default()
    })
}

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
    let (work, report, mut made) = work_report(input, TOOL, JULIALINT_REPORT_REL, root)?;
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
            input.scratch_root,
            &work,
            &report,
            &config,
            &refs,
        )],
        made,
        ..Explicit::default()
    })
}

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
    let failed = |detail: String| {
        execution(
            TOOL,
            format!("the luals config {}: {detail}", config.display()),
        )
    };
    let text = from_utf8(bytes).map_err(|err| failed(err.to_string()))?;
    let consumer = jsonc_parser::parse_to_serde_value::<Option<_>>(text, &ParseOptions::default())
        .map_err(|err| failed(err.to_string()))?
        .unwrap_or_default();
    let (work, report, mut made) = work_report(input, TOOL, LUALS_REPORT_REL, root)?;
    let library = input
        .staged
        .iter()
        .any(|name| name.starts_with("dx-luals/mod/"))
        .then(|| staged_path(Path::new(SCRATCH_JSON), "dx-luals/mod"));
    let luarc = work.join("luarc.json");
    made.files.push((
        tokenized(TOOL, root, luarc.as_os_str())?,
        commands::luals_luarc(&consumer, library.as_deref(), &["dx-luals", ".dx-luals"])
            .map_err(failed)?,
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
    for (dir, members) in &group_by_parent(input.scratch_root, &sources) {
        let checked: Vec<String> = members.iter().map(|member| member.1.clone()).collect();
        explicit.checked.extend(vec![Some(checked); 3]);
        let abs_dir = staged_path(input.scratch_root, dir);
        explicit.invocations.push(preflight_invocation(
            preflight,
            terraform_preflight::MODE_INIT,
            input.scratch_root,
            &[&abs_dir],
        ));
        explicit.if_ok.push(false);
        explicit.invocations.push(commands::terraform_init(
            &input.tool.binary,
            &abs_dir,
            &mirror_refs,
        ));
        explicit.if_ok.push(true);
        explicit
            .invocations
            .push(commands::terraform_validate(&input.tool.binary, &abs_dir));
        explicit.if_ok.push(true);
    }
    explicit.made = made;
    Ok(explicit)
}

fn bicep_scan(
    input: &CheckInput<'_>,
    files: &[String],
    bicep: &Path,
    cache: &Path,
    severities: &[&str],
    root: &str,
) -> Result<Explicit, RunnerError> {
    const TOOL: &str = "trivy_config";
    let arm_dir = staged_path(input.scratch_root, ARM_DIR_REL);
    let mut explicit = Explicit::default();
    for (index, name) in files.iter().enumerate() {
        explicit.invocations.push(commands::bicep_build_stdout(
            bicep,
            &staged_path(input.scratch_root, name),
        ));
        explicit.if_ok.push(false);
        explicit.checked.extend(vec![Some(vec![name.clone()]); 2]);
        let template = arm_dir.join(format!("{index}.json"));
        explicit.stdout_to.push(Some(StdoutTo {
            arm_template: true,
            path: tokenized(TOOL, root, template.as_os_str())?,
        }));
        explicit.invocations.push(commands::trivy_config_check(
            &input.tool.binary,
            &template,
            cache,
            severities,
        ));
        explicit.if_ok.push(true);
        explicit.stdout_to.push(None);
    }
    explicit
        .made
        .dirs
        .push(tokenized(TOOL, root, arm_dir.as_os_str())?);
    Ok(explicit)
}

const TRIVY_FILES_REL: &str = "dx-trivy-files";

fn trivy_config(
    input: &CheckInput<'_>,
    files: &[String],
    around: &Surroundings<'_>,
    root: &str,
) -> Result<Explicit, RunnerError> {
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
        return bicep_scan(input, files, &bicep.binary, &cache, &severities, root);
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
    let staged = |name: &String| staged_path(input.scratch_root, name);
    let paths: Vec<PathBuf> = files.iter().map(staged).collect();
    let around_paths: Vec<PathBuf> = around
        .siblings
        .iter()
        .chain(around.resolves)
        .map(staged)
        .collect();
    for scan in terraform_scans(&paths, &around_paths) {
        let checked: Vec<String> = files
            .iter()
            .filter(|name| scan.files.contains(&staged(name)))
            .cloned()
            .collect();
        explicit.checked.extend(vec![Some(checked); 2]);
        let read: Vec<&Path> = scan.files.iter().map(PathBuf::as_path).collect();
        explicit.invocations.push(preflight_invocation(
            preflight_binary(TOOL, input.tool)?,
            terraform_preflight::MODE_FILE,
            input.scratch_root,
            &read,
        ));
        explicit.if_ok.push(false);
        explicit.invocations.push(commands::trivy_config_check(
            &input.tool.binary,
            &scan.dir,
            &cache,
            &severities,
        ));
        explicit.if_ok.push(true);
    }
    let alone: Vec<(&String, &PathBuf)> = files
        .iter()
        .zip(&paths)
        .filter(|(_, path)| !terraform_preflight::is_terraform(path))
        .collect();
    if alone.is_empty() {
        return Ok(explicit);
    }
    let batch = staged_path(input.scratch_root, TRIVY_FILES_REL);
    for (index, (name, file)) in alone.iter().enumerate() {
        let base = Path::new(name.as_str()).file_name().unwrap_or_default();
        explicit.made.copies.push((
            tokenized(TOOL, root, file.as_os_str())?,
            tokenized(
                TOOL,
                root,
                batch.join(index.to_string()).join(base).as_os_str(),
            )?,
        ));
    }
    explicit.checked.push(Some(
        alone.iter().map(|(name, _)| (*name).clone()).collect(),
    ));
    explicit.invocations.push(commands::trivy_config_check(
        &input.tool.binary,
        &batch,
        &cache,
        &severities,
    ));
    explicit.if_ok.push(false);
    Ok(explicit)
}
