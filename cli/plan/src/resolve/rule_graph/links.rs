use super::records::{is_test_kind, parse_linked_rules};
use crate::resolve::{QueryRunner, ResolveError};
use dx_process::SettinglessVerb;
use std::path::Path;

pub(super) const LINK_ATTRS: [&str; 16] = [
    "actual",
    "app",
    "archive",
    "binary",
    "crate",
    "deps",
    "embed",
    "exports",
    "implementation_deps",
    "library",
    "link_deps",
    "main",
    "native_deps",
    "runtime_deps",
    "src",
    "upstream",
];

const EXPRESSION: &str = "kind(rule, //...)";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinkedRule {
    pub class: String,
    pub links: Vec<String>,
    pub name: String,
    pub outputs: Vec<String>,
}

impl LinkedRule {
    #[inline]
    #[must_use]
    pub fn is_program(&self) -> bool {
        is_test_kind(&self.class) || self.class.ends_with("_binary")
    }
}

#[inline]
pub fn linked_rules(
    workspace: &Path,
    runner: &dyn QueryRunner,
    startup_options: &[String],
) -> Result<Vec<LinkedRule>, ResolveError> {
    let mut argv = dx_process::settingless_argv(SettinglessVerb::Query, startup_options);
    argv.extend(
        [
            "--keep_going",
            "--output=streamed_jsonproto",
            "--noproto:default_values",
            "--noproto:locations",
            "--noproto:instantiation_stack",
        ]
        .map(str::to_owned),
    );
    argv.push(format!(
        "--proto:output_rule_attrs={}",
        LINK_ATTRS.join(",")
    ));
    argv.extend(["--", EXPRESSION].map(str::to_owned));
    let result = ResolveError::run_partial(runner, &argv, workspace, EXPRESSION)?;
    parse_linked_rules(&result.stdout, EXPRESSION)
}
