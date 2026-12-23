use std::path::{Path, PathBuf};

use quality_commands::commands;
use quality_preflight::cloudformation_preflight;

use super::execution;
use super::split::SplitCheck;

const EMPTY_CONFIG_REL: &str = "dx-cfn-lint/empty.yaml";

pub(super) fn empty_config(scratch_root: &Path) -> PathBuf {
    let mut path = scratch_root.to_path_buf();
    path.extend(Path::new(EMPTY_CONFIG_REL).components());
    path
}

pub(super) const SPLIT: SplitCheck = SplitCheck {
    each_file: false,
    id: "cfn_lint",
    invocation: Some(|input| {
        let empty = empty_config(input.scratch_root);
        let config = match input.config {
            Some(path) => {
                let text = input
                    .tool
                    .bound_config()
                    .map(String::from_utf8_lossy)
                    .ok_or_else(|| {
                        execution("cfn_lint", "cfn_lint has no bound config".to_owned())
                    })?;
                cloudformation_preflight::check_config(&text)
                    .map_err(|err| execution("cfn_lint", err))?;
                path
            }
            None => empty.as_path(),
        };
        Ok(commands::cfn_lint_check(
            &input.tool.binary,
            input.refs,
            config,
        ))
    }),
    per_file_on_failure: |_| false,
};
