use quality_commands::commands;

use super::execution;
use super::split::SplitCheck;

pub(super) const SPLIT: SplitCheck = SplitCheck {
    each_file: true,
    id: "bicep",
    invocation: Some(|input| {
        let Some(file) = super::sole(input.refs) else {
            return Err(execution(
                "bicep",
                "bicep checks one file per spawn".to_owned(),
            ));
        };
        Ok(if input.capability == "format" {
            commands::bicep_format_check(&input.tool.binary, file)
        } else {
            commands::bicep_lint_check(&input.tool.binary, file)
        })
    }),
    per_file_on_failure: |_| false,
};

pub(super) fn parsers(capability: &str) -> &'static [&'static str] {
    if capability == "format" {
        &["bicep_format", "bicep_syntax"]
    } else {
        &["bicep"]
    }
}
