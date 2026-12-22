use quality_adapter::parsers::kubeconform::{KubeconformTarget, parse_kubeconform};
use quality_finding::common::FileFinding;
use std::path::{Path, PathBuf};

use quality_commands::commands;
use quality_commands::exec::ChildOutput;
use quality_manifest::kubernetes_preflight::{self, Document};

use super::check::ToolDef;
use super::split::{SplitCheck, required_config};
use super::{
    RealBackend, RealTool, RunnerError, Scratch, StagedScratch, execution, parse_child_in, parsed,
};

pub(super) fn docs_dir(tool_id: &str, scratch: &Scratch) -> Result<PathBuf, RunnerError> {
    scratch
        .resolve(Path::new(quality_parse::KUBECONFORM_DOCS_REL))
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
        if !tool.upstream_diagnostics.is_empty() {
            return Self::delegated_kubeconform(tool_id, tool, staged);
        }
        let Some(config_path) = config else {
            return Err(execution(tool_id, "kubeconform needs a config".to_owned()));
        };
        let mut findings = Vec::new();
        let mut inputs: Vec<(String, Vec<u8>)> = Vec::new();
        let mut names: Vec<String> = Vec::new();
        let mut documents: Vec<String> = Vec::new();
        for pair in &staged.pairs {
            let (workspace, absolute) = (&pair.0, &pair.1);
            let bytes = fs::read(absolute)
                .map_err(|err| execution(tool_id, format!("read {workspace}: {err}")))?;
            let name = absolute.to_string_lossy().into_owned();
            findings.extend(quality_parse::preflight(TOOL.id, workspace, &name, &bytes));
            documents.extend(
                kubernetes_preflight::check_file(workspace, &bytes)
                    .documents
                    .into_iter()
                    .map(|document| document.text),
            );
            names.push(name);
            inputs.push((workspace.clone(), bytes));
        }
        if documents.is_empty() {
            return Ok(findings);
        }
        let out = self.run_documents(tool_id, tool, scratch, config_path, &documents)?;
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        let rels: Vec<&str> = inputs.iter().map(|input| input.0.as_str()).collect();
        let texts: Vec<&[u8]> = inputs.iter().map(|input| input.1.as_slice()).collect();
        findings.extend(parse_child_in(
            tool_id,
            "kubeconform",
            out,
            &quality_parse::Batch {
                around: &[],
                config: None,
                cwd: scratch.root(),
                docs: &[],
                names: &names,
                rels: &rels,
                staged: &names,
                subject: None,
                texts: &texts,
            },
        )?);
        Ok(findings)
    }

    fn delegated_kubeconform(
        tool_id: &str,
        tool: &RealTool,
        staged: &StagedScratch,
    ) -> Result<Vec<FileFinding>, RunnerError> {
        use std::fs;
        let mut owned: Vec<(String, String, Vec<Document>)> = Vec::new();
        for pair in &staged.pairs {
            let (workspace, absolute) = (&pair.0, &pair.1);
            let bytes = fs::read(absolute)
                .map_err(|err| execution(tool_id, format!("read {workspace}: {err}")))?;
            owned.push((
                workspace.clone(),
                absolute.to_string_lossy().into_owned(),
                kubernetes_preflight::check_file(workspace, &bytes).documents,
            ));
        }
        let targets: Vec<KubeconformTarget<'_>> = owned
            .iter()
            .map(|entry| KubeconformTarget {
                reported: &entry.0,
                file: &entry.1,
                documents: &entry.2,
            })
            .collect();
        let mut findings = Vec::new();
        for path in &tool.upstream_diagnostics {
            let bytes = fs::read(path)
                .map_err(|err| execution(tool_id, format!("upstream diagnostics: {err}")))?;
            let code = i32::from(failing_upstream(&bytes));
            findings.extend(parsed(
                tool_id,
                parse_kubeconform(&bytes, &[], Some(code), &targets),
            )?);
        }
        Ok(findings)
    }

    pub(super) fn run_documents(
        &self,
        tool_id: &str,
        tool: &RealTool,
        scratch: &Scratch,
        config_path: &Path,
        texts: &[String],
    ) -> Result<ChildOutput, RunnerError> {
        use std::fs;
        let config_bytes = fs::read(config_path)
            .map_err(|err| execution(tool_id, format!("read config: {err}")))?;
        let config = commands::kubeconform_config(config_path, &config_bytes)
            .map_err(|err| execution(tool_id, err))?;
        let docs = docs_dir(tool_id, scratch)?;
        fs::create_dir_all(&docs)
            .map_err(|err| execution(tool_id, format!("scratch docs: {err}")))?;
        let mut written: Vec<PathBuf> = Vec::with_capacity(texts.len());
        for (at, text) in texts.iter().enumerate() {
            let path = docs.join(format!("{at}.yaml"));
            fs::write(&path, text)
                .map_err(|err| execution(tool_id, format!("write document: {err}")))?;
            written.push(path);
        }
        let refs: Vec<&Path> = written.iter().map(PathBuf::as_path).collect();
        let invocation = commands::kubeconform_check(&tool.binary, &config, &refs)
            .map_err(|err| execution(tool_id, err))?;
        self.run(tool_id, tool, &invocation, scratch)
    }
}
fn failing_upstream(bytes: &[u8]) -> bool {
    let text = String::from_utf8_lossy(bytes);
    text.contains("\"statusInvalid\"") || text.contains("\"statusError\"")
}
