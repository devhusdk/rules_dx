use std::path::{Path, PathBuf};

use quality_commands::commands;

use super::split::{SplitCheck, required_config};
use super::{RunnerError, Scratch, execution};

pub(super) fn docs_dir(tool_id: &str, scratch: &Scratch) -> Result<PathBuf, RunnerError> {
    scratch
        .resolve(Path::new(quality_plan_types::KUBECONFORM_DOCS_REL))
        .map_err(|err| execution(tool_id, format!("scratch docs: {err}")))
}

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
