use super::commands;
use super::split::{SplitCheck, required_config};

pub(super) const SPLIT_CHECKS: &[SplitCheck] = &[
    SplitCheck {
        each_file: false,
        id: "hlint",
        invocation: Some(|input| {
            Ok(commands::hlint_check(
                &input.tool.binary,
                input.refs,
                required_config(input, "hlint")?,
            ))
        }),
        per_file_on_failure: |_| false,
    },
    SplitCheck {
        each_file: false,
        id: "jsonnet_lint",
        invocation: Some(|input| Ok(commands::jsonnet_lint_check(&input.tool.binary, input.refs))),
        per_file_on_failure: |_| false,
    },
    SplitCheck {
        each_file: false,
        id: "jsonnetfmt",
        invocation: Some(|input| Ok(commands::jsonnetfmt_check(&input.tool.binary, input.refs))),
        per_file_on_failure: |capability| capability == "format",
    },
    SplitCheck {
        each_file: false,
        id: "perlcritic",
        invocation: Some(|input| {
            Ok(commands::perlcritic_check(
                &input.tool.binary,
                input.refs,
                required_config(input, "perlcritic")?,
            ))
        }),
        per_file_on_failure: |_| false,
    },
    SplitCheck {
        each_file: false,
        id: "typstyle",
        invocation: Some(|input| Ok(commands::typstyle_check(&input.tool.binary, input.refs))),
        per_file_on_failure: |_| false,
    },
    SplitCheck {
        each_file: false,
        id: "xml_check",
        invocation: Some(|input| Ok(commands::xml_check(&input.tool.binary, input.refs))),
        per_file_on_failure: |_| false,
    },
];

pub(super) fn parser(tool_id: &str) -> Option<&'static str> {
    SPLIT_CHECKS
        .iter()
        .map(|tool| tool.id)
        .find(|id| *id == tool_id)
}
