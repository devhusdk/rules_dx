use quality_adapter::parsers::kubeconform::{KubeconformTarget, parse_kubeconform};
use quality_finding::common::FileFinding;
use std::path::{Path, PathBuf};

use quality_commands::commands;
use quality_finding::{ColumnEncoding, Finding, TextPosition, ToolSeverity};
use quality_manifest::kubernetes_preflight::{self, Document, Problem};

use super::check::ToolDef;
use super::split::{SplitCheck, required_config};
use super::{RealBackend, RealTool, RunnerError, Scratch, StagedScratch, execution, parsed};

const DOCS_REL: &str = "dx-kubeconform/docs";

pub(super) fn docs_dir(tool_id: &str, scratch: &Scratch) -> Result<PathBuf, RunnerError> {
    scratch
        .resolve(Path::new(DOCS_REL))
        .map_err(|err| execution(tool_id, format!("scratch docs: {err}")))
}

pub(super) const TOOL: ToolDef = ToolDef {
    id: "kubeconform",
    run: |backend, call| {
        backend.check_kubeconform(call.tool_id, call.tool, call.staged, call.config)
    },
};

pub(super) const SPLIT: SplitCheck = SplitCheck {
    each_file: false,
    id: "kubeconform",
    invocation: Some(|input| {
        let config_path = required_config(input, "kubeconform")?;
        let bytes = input.tool.bound_config().ok_or_else(|| {
            execution("kubeconform", "kubeconform has no bound config".to_owned())
        })?;
        let config = commands::kubeconform_config(config_path, bytes)
            .map_err(|err| execution("kubeconform", err))?;
        let docs = docs_dir("kubeconform", input.scratch)?;
        let written: Vec<PathBuf> = (0..input.documents.len())
            .map(|at| docs.join(format!("{at}.yaml")))
            .collect();
        let refs: Vec<&Path> = written.iter().map(PathBuf::as_path).collect();
        commands::kubeconform_check(&input.tool.binary, &config, &refs)
            .map_err(|err| execution("kubeconform", err))
    }),
    per_file_on_failure: |_| false,
};

impl RealBackend {
    pub(super) fn check_kubeconform(
        &self,
        tool_id: &str,
        tool: &RealTool,
        staged: &StagedScratch,
        config: Option<&Path>,
    ) -> Result<Vec<FileFinding>, RunnerError> {
        use std::fs;
        let scratch = &staged.scratch;
        let delegated = !tool.upstream_diagnostics.is_empty();
        let mut findings = Vec::new();
        let mut owned: Vec<(String, String, Vec<Document>)> = Vec::new();
        for pair in &staged.pairs {
            let (workspace, absolute) = (&pair.0, &pair.1);
            let bytes = fs::read(absolute)
                .map_err(|err| execution(tool_id, format!("read {workspace}: {err}")))?;
            let checked = kubernetes_preflight::check_file(workspace, &bytes);
            if !delegated {
                findings.extend(
                    checked
                        .problems
                        .into_iter()
                        .map(|problem| preflight_finding(absolute, problem)),
                );
            }
            owned.push((
                workspace.clone(),
                absolute.to_string_lossy().into_owned(),
                checked.documents,
            ));
        }
        if delegated {
            let targets: Vec<KubeconformTarget<'_>> = owned
                .iter()
                .map(|entry| KubeconformTarget {
                    reported: &entry.0,
                    file: &entry.1,
                    documents: &entry.2,
                })
                .collect();
            for path in &tool.upstream_diagnostics {
                let bytes = fs::read(path)
                    .map_err(|err| execution(tool_id, format!("upstream diagnostics: {err}")))?;
                let code = i32::from(failing_upstream(&bytes));
                findings.extend(parsed(
                    tool_id,
                    parse_kubeconform(&bytes, &[], Some(code), &targets),
                )?);
            }
            return Ok(findings);
        }
        let Some(config_path) = config else {
            return Err(execution(tool_id, "kubeconform needs a config".to_owned()));
        };
        findings.extend(self.validate_documents(tool_id, tool, scratch, config_path, &owned)?);
        Ok(findings)
    }

    pub(super) fn validate_documents(
        &self,
        tool_id: &str,
        tool: &RealTool,
        scratch: &Scratch,
        config_path: &Path,
        owned: &[(String, String, Vec<Document>)],
    ) -> Result<Vec<FileFinding>, RunnerError> {
        use core::slice;
        use std::fs;
        let config_bytes = fs::read(config_path)
            .map_err(|err| execution(tool_id, format!("read config: {err}")))?;
        let config = commands::kubeconform_config(config_path, &config_bytes)
            .map_err(|err| execution(tool_id, err))?;
        let docs = docs_dir(tool_id, scratch)?;
        fs::create_dir_all(&docs)
            .map_err(|err| execution(tool_id, format!("scratch docs: {err}")))?;
        let mut written: Vec<(String, usize, usize)> = Vec::new();
        for (index, entry) in owned.iter().enumerate() {
            for (at, document) in entry.2.iter().enumerate() {
                let path: PathBuf = docs.join(format!("{}.yaml", written.len()));
                fs::write(&path, &document.text)
                    .map_err(|err| execution(tool_id, format!("write document: {err}")))?;
                written.push((path.to_string_lossy().into_owned(), index, at));
            }
        }
        if written.is_empty() {
            return Ok(Vec::new());
        }
        let targets: Vec<KubeconformTarget<'_>> = written
            .iter()
            .filter_map(|entry| {
                let owned_entry = owned.get(entry.1)?;
                let document = owned_entry.2.get(entry.2)?;
                Some(KubeconformTarget {
                    reported: &entry.0,
                    file: &owned_entry.1,
                    documents: slice::from_ref(document),
                })
            })
            .collect();
        let refs: Vec<&Path> = written
            .iter()
            .map(|entry| Path::new(entry.0.as_str()))
            .collect();
        let invocation = commands::kubeconform_check(&tool.binary, &config, &refs)
            .map_err(|err| execution(tool_id, err))?;
        let out = self.run(tool_id, tool, &invocation, scratch)?;
        parsed(
            tool_id,
            parse_kubeconform(&out.stdout, &out.stderr, out.code, &targets),
        )
    }
}

pub(super) fn preflight_finding(file: &Path, problem: Problem) -> FileFinding {
    FileFinding {
        file: file.to_string_lossy().into_owned(),
        finding: Finding {
            tool_id: "kubeconform".to_owned(),
            rule_id: problem.rule.to_owned(),
            message: problem.message,
            severity: ToolSeverity::Error,
            start: TextPosition {
                line: problem.line,
                column: problem.column,
            },
            end: None,
            suggestions: Vec::new(),
            encoding: ColumnEncoding::Scalars,
            related: Vec::new(),
        },
    }
}

fn failing_upstream(bytes: &[u8]) -> bool {
    let text = String::from_utf8_lossy(bytes);
    text.contains("\"statusInvalid\"") || text.contains("\"statusError\"")
}
