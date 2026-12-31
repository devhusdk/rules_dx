use std::path::{Component, Path, PathBuf};

use quality_commands::commands;
use quality_exec_schema::scratch::Scratch;
use quality_manifest::rendered::join_rel;
use quality_manifest::yaml_index::scan_yaml;

use super::explicit_steps::{Explicit, source, staged_path};
use super::kubeconform::docs_dir;
use super::split::{CheckInput, tokenized};
use super::{RealTool, RunnerError, execution};
use crate::FileInput;
use quality_exec_schema::schema::{FILES, Rendered};

const RENDERED_REL: &str = "dx-helm/rendered.yaml";
const CONTEXT_REL: &str = "dx-helm/context.json";
const STATE_REL: &str = "dx-helm";

struct HelmContext {
    chart_root: String,
    namespace: String,
    release: String,
    values: Vec<String>,
}

pub(crate) fn is_library(chart_yaml: &[u8]) -> bool {
    core::str::from_utf8(chart_yaml)
        .ok()
        .and_then(|text| scan_yaml(text, &["/type"]).ok())
        .and_then(|documents| documents.into_iter().next())
        .is_some_and(|chart| {
            chart
                .captured
                .get("/type")
                .is_some_and(|kind| kind == "library")
        })
}

fn clean_rel(value: &str, allow_empty: bool) -> bool {
    if value.is_empty() {
        return allow_empty;
    }
    !value.contains('\\')
        && Path::new(value)
            .components()
            .all(|part| matches!(part, Component::Normal(_)))
}

fn helm_state(scratch: &Scratch, tool_id: &str, name: &str) -> Result<String, RunnerError> {
    let dir = scratch
        .resolve(Path::new(&format!("{STATE_REL}/{name}")))
        .map_err(|err| execution(tool_id, format!("helm state: {err}")))?;
    Ok(dir.to_string_lossy().into_owned())
}

fn helm_tool(tool_id: &str, tool: &RealTool, scratch: &Scratch) -> Result<RealTool, RunnerError> {
    let state_dir = scratch
        .resolve(Path::new(STATE_REL))
        .map_err(|err| execution(tool_id, format!("helm state: {err}")))?;
    std::fs::create_dir_all(&state_dir)
        .map_err(|err| execution(tool_id, format!("helm state: {err}")))?;
    let mut helm = RealTool {
        binary: tool.binary.clone(),
        extra_env: tool.extra_env.clone(),
        config_rel: None,
        nested: false,
        dll_dirs: tool.dll_dirs.clone(),
        edition: None,
        dialect: None,
        args: Vec::new(),
        tool_files: Vec::new(),
        upstream_diagnostics: Vec::new(),
        search_paths: tool.search_paths.clone(),
        path_tools: Vec::new(),
    };
    for (key, name) in [
        ("HELM_CACHE_HOME", "cache"),
        ("HELM_CONFIG_HOME", "config"),
        ("HELM_DATA_HOME", "data"),
        ("HELM_REPOSITORY_CONFIG", "repositories.yaml"),
        ("HELM_REPOSITORY_CACHE", "repository"),
        ("HELM_REGISTRY_CONFIG", "registry.json"),
        ("HELM_PLUGINS", "plugins"),
        ("KUBECONFIG", "kubeconfig"),
    ] {
        helm.extra_env
            .push((key.to_owned(), helm_state(scratch, tool_id, name)?));
    }
    helm.extra_env
        .push(("HELM_NO_PLUGINS".to_owned(), "1".to_owned()));
    Ok(helm)
}

fn kube_inputs(
    tool_id: &str,
    tool: &RealTool,
    config_path: &Path,
    config_bytes: &[u8],
) -> Result<(commands::KubeconformConfig, PathBuf), RunnerError> {
    let kube = commands::kubeconform_config(config_path, config_bytes)
        .map_err(|err| execution(tool_id, err))?;
    let binary = tool
        .path_tools
        .iter()
        .find(|helper| helper.name == "kubeconform")
        .map(|helper| helper.binary.clone())
        .ok_or_else(|| {
            execution(
                tool_id,
                "helm needs the kubeconform companion binary; the aspect did not supply it"
                    .to_owned(),
            )
        })?;
    Ok((kube, binary))
}

fn chart_paths(
    tool_id: &str,
    scratch: &Scratch,
    context: &HelmContext,
) -> Result<(PathBuf, Vec<PathBuf>), RunnerError> {
    let chart_abs = if context.chart_root.is_empty() {
        scratch.root().to_path_buf()
    } else {
        scratch
            .resolve(Path::new(&context.chart_root))
            .map_err(|err| execution(tool_id, format!("chart root: {err}")))?
    };
    let mut value_paths: Vec<PathBuf> = Vec::new();
    for value in &context.values {
        value_paths.push(
            scratch
                .resolve(Path::new(value))
                .map_err(|err| execution(tool_id, format!("values file: {err}")))?,
        );
    }
    Ok((chart_abs, value_paths))
}

const fn kubeconform_tool(binary: PathBuf) -> RealTool {
    RealTool {
        binary,
        extra_env: Vec::new(),
        config_rel: None,
        nested: false,
        dll_dirs: Vec::new(),
        edition: None,
        dialect: None,
        args: Vec::new(),
        tool_files: Vec::new(),
        upstream_diagnostics: Vec::new(),
        search_paths: Vec::new(),
        path_tools: Vec::new(),
    }
}

fn helm_context(tool_id: &str, tool: &RealTool) -> Result<HelmContext, RunnerError> {
    let bytes = tool
        .tool_files
        .iter()
        .find(|entry| entry.0 == CONTEXT_REL)
        .map(|entry| &entry.1)
        .ok_or_else(|| {
            execution(
                tool_id,
                "helm needs the chart context; the aspect did not supply it".to_owned(),
            )
        })?;
    let doc: serde_json::Value = serde_json::from_slice(bytes)
        .map_err(|err| execution(tool_id, format!("helm context: {err}")))?;
    if doc
        .get("schema_version")
        .and_then(serde_json::Value::as_u64)
        != Some(1)
    {
        return Err(execution(
            tool_id,
            "helm context schema_version must be 1".to_owned(),
        ));
    }
    let text = |key: &str| -> Result<String, RunnerError> {
        doc.get(key)
            .and_then(serde_json::Value::as_str)
            .map(str::to_owned)
            .ok_or_else(|| execution(tool_id, format!("helm context: missing {key}")))
    };
    let chart_root = text("chart_root")?;
    if !clean_rel(&chart_root, true) {
        return Err(execution(
            tool_id,
            format!("helm context: chart_root {chart_root:?} must stay inside the workspace"),
        ));
    }
    let values = doc
        .get("values")
        .and_then(serde_json::Value::as_array)
        .ok_or_else(|| execution(tool_id, "helm context: missing values".to_owned()))?
        .iter()
        .map(|value| {
            value
                .as_str()
                .filter(|path| clean_rel(path, false))
                .map(str::to_owned)
                .ok_or_else(|| execution(tool_id, "helm context: bad values path".to_owned()))
        })
        .collect::<Result<Vec<_>, _>>()?;
    let release = text("release")?;
    let namespace = text("namespace")?;
    for (label, value) in [("release", &release), ("namespace", &namespace)] {
        if value.is_empty() || value.starts_with('-') || value.chars().any(char::is_whitespace) {
            return Err(execution(
                tool_id,
                format!("helm context: bad {label} {value:?}"),
            ));
        }
    }
    Ok(HelmContext {
        chart_root,
        namespace,
        release,
        values,
    })
}

pub(super) fn plan(
    input: &CheckInput<'_>,
    sources: &[FileInput],
    root: &str,
) -> Result<Explicit, RunnerError> {
    const TOOL: &str = "helm";
    let tool = input.tool;
    let context = helm_context(TOOL, tool)?;
    let schemas = input
        .config
        .map(|path| {
            let bytes = tool
                .bound_config()
                .ok_or_else(|| execution(TOOL, "helm has no bound config".to_owned()))?;
            kube_inputs(TOOL, tool, path, bytes)
        })
        .transpose()?;
    let kube_version = schemas
        .as_ref()
        .map(|(kube, _)| kube.kubernetes_version.as_str());
    let (chart_abs, value_paths) = chart_paths(TOOL, input.scratch, &context)?;
    let value_refs: Vec<&Path> = value_paths.iter().map(PathBuf::as_path).collect();
    let helm = helm_tool(TOOL, tool, input.scratch)?;
    let lint = commands::helm_lint(&helm.binary, &chart_abs, &value_refs, kube_version);
    let chart_yaml = join_rel(&context.chart_root, "Chart.yaml");
    if is_library(source(TOOL, &chart_yaml, sources)?) {
        return Ok(Explicit {
            invocations: vec![lint],
            tools: vec![Some((TOOL, helm))],
            ..Explicit::default()
        });
    }
    let template = commands::helm_template(
        &helm.binary,
        &context.release,
        &context.namespace,
        &chart_abs,
        &value_refs,
        kube_version,
    );
    let Some((kube, kubeconform_binary)) = schemas else {
        return Ok(Explicit {
            invocations: vec![lint, template],
            tools: vec![Some((TOOL, helm.clone())), Some((TOOL, helm))],
            ..Explicit::default()
        });
    };
    let documents = commands::kubeconform_check(&kubeconform_binary, &kube, &[Path::new(FILES)])
        .map_err(|err| execution(TOOL, err))?;
    let rendered_at = tokenized(
        TOOL,
        root,
        staged_path(input.scratch_root, RENDERED_REL).as_os_str(),
    )?;
    let docs = tokenized(TOOL, root, docs_dir(TOOL, input.scratch)?.as_os_str())?;
    let documents_of_template = Rendered {
        chart_root: context.chart_root,
        docs,
        from: rendered_at.clone(),
    };
    Ok(Explicit {
        if_ok: vec![false, false, true],
        invocations: vec![lint, template, documents],
        rendered: vec![None, None, Some(documents_of_template)],
        stdout_to: vec![None, Some(rendered_at.into()), None],
        tools: vec![
            Some((TOOL, helm.clone())),
            Some((TOOL, helm)),
            Some(("kubeconform", kubeconform_tool(kubeconform_binary))),
        ],
        ..Explicit::default()
    })
}
