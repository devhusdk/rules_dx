use quality_adapter::parsers::helm::{
    Chart, parse_helm_lint, parse_helm_template_error, split_rendered,
};
use quality_finding::common::FileFinding;
use std::path::{Component, Path, PathBuf};

use quality_commands::commands;
use quality_exec_schema::scratch::Scratch;
use quality_finding::TextPosition;
use quality_manifest::kubernetes_preflight::{self, Document};
use quality_manifest::rendered::{RenderedFile, join_rel};
use quality_manifest::yaml_index::scan_yaml;

use super::check::ToolDef;
use super::explicit_steps::{Explicit, Gate, source};
use super::kubeconform::docs_dir;
use super::split::{CheckInput, tokenized};
use super::{RealBackend, RealTool, RunnerError, StagedScratch, execution, parsed};
use crate::FileInput;
use quality_exec_schema::schema::{FILES, Rendered};

const RENDERED_REL: &str = "dx-helm/rendered.yaml";
const CONTEXT_REL: &str = "dx-helm/context.json";
const STATE_REL: &str = "dx-helm";

pub(super) const TOOL: ToolDef = ToolDef {
    id: "helm",
    run: |backend, call| backend.check_helm(call.tool_id, call.tool, call.staged, call.config),
};

struct HelmContext {
    chart_root: String,
    namespace: String,
    release: String,
    values: Vec<String>,
}

type RenderedEntry = (String, String, Vec<Document>);

type PreflightEntries = (Vec<RenderedEntry>, Vec<(String, RenderedEntry)>);

impl RealBackend {
    pub(super) fn check_helm(
        &self,
        tool_id: &str,
        tool: &RealTool,
        staged: &StagedScratch,
        config: Option<&Path>,
    ) -> Result<Vec<FileFinding>, RunnerError> {
        let scratch = &staged.scratch;
        if !tool.upstream_diagnostics.is_empty() {
            return Err(execution(
                tool_id,
                "helm has no delegated mode; upstream diagnostics are not accepted".to_owned(),
            ));
        }
        let context = helm_context(tool_id, tool)?;
        let Some(config_path) = config else {
            return Err(execution(
                tool_id,
                "helm needs a kubernetes_schemas config".to_owned(),
            ));
        };
        let config_bytes = std::fs::read(config_path)
            .map_err(|err| execution(tool_id, format!("read config: {err}")))?;
        let (kube, kubeconform_binary) = kube_inputs(tool_id, tool, config_path, &config_bytes)?;
        let (chart_abs, value_paths) = chart_paths(tool_id, scratch, &context)?;
        let value_refs: Vec<&Path> = value_paths.iter().map(PathBuf::as_path).collect();
        let helm = helm_tool(tool_id, tool, scratch)?;
        let names: Vec<&str> = staged.pairs.iter().map(|pair| pair.0.as_str()).collect();
        let absolute_of = |workspace: &str| {
            staged
                .pairs
                .iter()
                .find(|pair| pair.0 == workspace)
                .map(|pair| pair.1.clone())
        };
        let value_texts: Vec<String> = value_paths
            .iter()
            .map(|path| path.to_string_lossy().into_owned())
            .collect();
        let values: Vec<(&str, &str)> = context
            .values
            .iter()
            .map(String::as_str)
            .zip(value_texts.iter().map(String::as_str))
            .collect();
        let chart = Chart {
            dir: &context.chart_root,
            files: &names,
            values: &values,
        };

        let lint = commands::helm_lint(
            &helm.binary,
            &chart_abs,
            &value_refs,
            &kube.kubernetes_version,
        );
        let out = self.run(tool_id, &helm, &lint, scratch)?;
        let mut findings = parsed(
            tool_id,
            parse_helm_lint(&out.stdout, &out.stderr, out.code, &chart),
        )?;
        let chart_bytes = std::fs::read(staged_chart_yaml(tool_id, staged, &context)?)
            .map_err(|err| execution(tool_id, format!("read Chart.yaml: {err}")))?;
        if is_library(&chart_bytes) {
            return Self::finish_helm(tool_id, staged, findings, &context);
        }

        let template = commands::helm_template(
            &helm.binary,
            &context.release,
            &context.namespace,
            &chart_abs,
            &value_refs,
            &kube.kubernetes_version,
        );
        let template_out = self.run(tool_id, &helm, &template, scratch)?;
        if template_out.code != Some(0i32) {
            findings.extend(parsed(
                tool_id,
                parse_helm_template_error(&template_out.stderr, &chart, &findings),
            )?);
            return Self::finish_helm(tool_id, staged, findings, &context);
        }
        let rendered = parsed(tool_id, split_rendered(&template_out.stdout))?;
        let chart_yaml = join_rel(&context.chart_root, "Chart.yaml");
        let (owned, unowned) = preflight_rendered(
            tool_id,
            &rendered,
            &chart_yaml,
            &context,
            &absolute_of,
            &mut findings,
        )?;
        let kubeconform = kubeconform_tool(kubeconform_binary);
        findings.extend(
            self.validate_documents("kubeconform", &kubeconform, scratch, config_path, &owned)?
                .into_iter()
                .map(reset_position),
        );
        for (path, entry) in unowned {
            let found = self.validate_documents(
                "kubeconform",
                &kubeconform,
                scratch,
                config_path,
                core::slice::from_ref(&entry),
            )?;
            findings.extend(found.into_iter().map(|item| moved_finding(item, &path)));
        }
        Self::finish_helm(tool_id, staged, findings, &context)
    }

    fn finish_helm(
        tool_id: &str,
        staged: &StagedScratch,
        mut findings: Vec<FileFinding>,
        context: &HelmContext,
    ) -> Result<Vec<FileFinding>, RunnerError> {
        let fallback = staged_chart_yaml(tool_id, staged, context)?
            .to_string_lossy()
            .into_owned();
        for found in &mut findings {
            "helm".clone_into(&mut found.finding.tool_id);
            if let Some(pair) = staged.pairs.iter().find(|entry| entry.0 == found.file) {
                found.file = pair.1.to_string_lossy().into_owned();
            } else if !staged
                .pairs
                .iter()
                .any(|entry| entry.1.to_string_lossy() == found.file.as_str())
            {
                found.finding.message = format!("{} ({})", found.finding.message, found.file);
                found.file.clone_from(&fallback);
                found.finding.start = TextPosition::FILE;
            }
        }
        Ok(findings)
    }
}

fn staged_chart_yaml<'staged>(
    tool_id: &str,
    staged: &'staged StagedScratch,
    context: &HelmContext,
) -> Result<&'staged Path, RunnerError> {
    let chart_yaml = join_rel(&context.chart_root, "Chart.yaml");
    staged
        .pairs
        .iter()
        .find(|pair| pair.0 == chart_yaml)
        .map(|pair| pair.1.as_path())
        .ok_or_else(|| {
            execution(
                tool_id,
                format!("{chart_yaml} is not among the staged files"),
            )
        })
}

fn is_library(chart_yaml: &[u8]) -> bool {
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

fn moved_finding(mut found: FileFinding, rendered: &str) -> FileFinding {
    found.finding.message = format!("rendered {rendered}: {}", found.finding.message);
    found.finding.start = TextPosition::FILE;
    found
}

const fn reset_position(mut found: FileFinding) -> FileFinding {
    found.finding.start = TextPosition::FILE;
    found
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

fn preflight_rendered(
    tool_id: &str,
    rendered: &[RenderedFile],
    chart_yaml: &str,
    context: &HelmContext,
    absolute_of: &dyn Fn(&str) -> Option<PathBuf>,
    findings: &mut Vec<FileFinding>,
) -> Result<PreflightEntries, RunnerError> {
    let mut owned: Vec<RenderedEntry> = Vec::new();
    let mut unowned: Vec<(String, RenderedEntry)> = Vec::new();
    for file in rendered {
        let candidate = join_rel(&context.chart_root, &file.path);
        let known = absolute_of(&candidate);
        let has_owner = known.is_some();
        let (workspace, absolute) = if let Some(absolute) = known {
            (candidate, absolute)
        } else {
            let absolute = absolute_of(chart_yaml).ok_or_else(|| {
                execution(
                    tool_id,
                    format!("{chart_yaml} is not among the staged files"),
                )
            })?;
            (chart_yaml.to_owned(), absolute)
        };
        let checked = kubernetes_preflight::check_file(&file.path, file.text.as_bytes());
        let entry = (
            workspace,
            absolute.to_string_lossy().into_owned(),
            checked.documents,
        );
        if has_owner {
            findings.extend(checked.problems.into_iter().map(|problem| {
                reset_position(quality_parse::preflight_finding(
                    "kubeconform",
                    &absolute.to_string_lossy(),
                    problem,
                ))
            }));
            owned.push(entry);
        } else {
            for problem in checked.problems {
                findings.push(moved_finding(
                    quality_parse::preflight_finding(
                        "kubeconform",
                        &absolute.to_string_lossy(),
                        problem,
                    ),
                    &file.path,
                ));
            }
            unowned.push((file.path.clone(), entry));
        }
    }
    Ok((owned, unowned))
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
    let Some(config_path) = input.config else {
        return Err(execution(
            TOOL,
            "helm needs a kubernetes_schemas config".to_owned(),
        ));
    };
    let config_bytes = tool
        .bound_config()
        .ok_or_else(|| execution(TOOL, "helm has no bound config".to_owned()))?;
    let (kube, kubeconform_binary) = kube_inputs(TOOL, tool, config_path, config_bytes)?;
    let (chart_abs, value_paths) = chart_paths(TOOL, input.scratch, &context)?;
    let value_refs: Vec<&Path> = value_paths.iter().map(PathBuf::as_path).collect();
    let helm = helm_tool(TOOL, tool, input.scratch)?;
    let lint = commands::helm_lint(
        &helm.binary,
        &chart_abs,
        &value_refs,
        &kube.kubernetes_version,
    );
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
        &kube.kubernetes_version,
    );
    let documents = commands::kubeconform_check(&kubeconform_binary, &kube, &[Path::new(FILES)])
        .map_err(|err| execution(TOOL, err))?;
    let rendered_at = tokenized(
        TOOL,
        root,
        input.scratch_root.join(RENDERED_REL).as_os_str(),
    )?;
    let docs = tokenized(TOOL, root, docs_dir(TOOL, input.scratch)?.as_os_str())?;
    let documents_of_template = Rendered {
        chart_root: context.chart_root,
        docs,
        from: rendered_at.clone(),
    };
    Ok(Explicit {
        gates: vec![
            Gate::default(),
            Gate::default(),
            Gate {
                if_ok: true,
                optional: false,
            },
        ],
        invocations: vec![lint, template, documents],
        rendered: vec![None, None, Some(documents_of_template)],
        stdout_to: vec![None, Some(rendered_at), None],
        tools: vec![
            Some((TOOL, helm.clone())),
            Some((TOOL, helm)),
            Some(("kubeconform", kubeconform_tool(kubeconform_binary))),
        ],
        ..Explicit::default()
    })
}
