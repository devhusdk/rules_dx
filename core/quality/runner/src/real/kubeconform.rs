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
        let mut owned: Vec<(String, String, Vec<Document>)> = Vec::new();
        for pair in &staged.pairs {
            let (workspace, absolute) = (&pair.0, &pair.1);
            let bytes = fs::read(absolute)
                .map_err(|err| execution(tool_id, format!("read {workspace}: {err}")))?;
            let name = absolute.to_string_lossy().into_owned();
            findings.extend(quality_parse::preflight(TOOL.id, workspace, &name, &bytes));
            let documents = kubernetes_preflight::check_file(workspace, &bytes).documents;
            owned.push((workspace.clone(), name, documents));
            inputs.push((workspace.clone(), bytes));
        }
        let Some((out, _)) = self.run_documents(tool_id, tool, scratch, config_path, &owned)?
        else {
            return Ok(findings);
        };
        let names: Vec<&str> = owned.iter().map(|entry| entry.1.as_str()).collect();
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

    pub(super) fn validate_documents(
        &self,
        tool_id: &str,
        tool: &RealTool,
        scratch: &Scratch,
        config_path: &Path,
        owned: &[(String, String, Vec<Document>)],
    ) -> Result<Vec<FileFinding>, RunnerError> {
        use core::slice;
        let Some((out, written)) =
            self.run_documents(tool_id, tool, scratch, config_path, owned)?
        else {
            return Ok(Vec::new());
        };
        let targets: Vec<KubeconformTarget<'_>> = written
            .iter()
            .filter_map(|entry| {
                let owned_entry = owned.get(entry.file)?;
                let document = owned_entry.2.get(entry.document)?;
                Some(KubeconformTarget {
                    reported: &entry.path,
                    file: &owned_entry.1,
                    documents: slice::from_ref(document),
                })
            })
            .collect();
        parsed(
            tool_id,
            parse_kubeconform(&out.stdout, &out.stderr, out.code, &targets),
        )
    }

    fn run_documents(
        &self,
        tool_id: &str,
        tool: &RealTool,
        scratch: &Scratch,
        config_path: &Path,
        owned: &[(String, String, Vec<Document>)],
    ) -> Result<Option<(ChildOutput, Vec<Written>)>, RunnerError> {
        use std::fs;
        let config_bytes = fs::read(config_path)
            .map_err(|err| execution(tool_id, format!("read config: {err}")))?;
        let config = commands::kubeconform_config(config_path, &config_bytes)
            .map_err(|err| execution(tool_id, err))?;
        let docs = docs_dir(tool_id, scratch)?;
        fs::create_dir_all(&docs)
            .map_err(|err| execution(tool_id, format!("scratch docs: {err}")))?;
        let mut written: Vec<Written> = Vec::new();
        for (index, entry) in owned.iter().enumerate() {
            for (at, document) in entry.2.iter().enumerate() {
                let path: PathBuf = docs.join(format!("{}.yaml", written.len()));
                fs::write(&path, &document.text)
                    .map_err(|err| execution(tool_id, format!("write document: {err}")))?;
                written.push(Written {
                    path: path.to_string_lossy().into_owned(),
                    file: index,
                    document: at,
                });
            }
        }
        if written.is_empty() {
            return Ok(None);
        }
        let refs: Vec<&Path> = written
            .iter()
            .map(|entry| Path::new(entry.path.as_str()))
            .collect();
        let invocation = commands::kubeconform_check(&tool.binary, &config, &refs)
            .map_err(|err| execution(tool_id, err))?;
        let out = self.run(tool_id, tool, &invocation, scratch)?;
        Ok(Some((out, written)))
    }
}

struct Written {
    path: String,
    file: usize,
    document: usize,
}

fn failing_upstream(bytes: &[u8]) -> bool {
    let text = String::from_utf8_lossy(bytes);
    text.contains("\"statusInvalid\"") || text.contains("\"statusError\"")
}
