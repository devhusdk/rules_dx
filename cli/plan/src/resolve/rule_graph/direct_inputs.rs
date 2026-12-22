use super::records::parse_inputs;
use crate::resolve::{QueryRunner, ResolveError};
use alloc::collections::BTreeMap;
use dx_process::SettinglessVerb;
use std::path::Path;

const EXPRESSION: &str = "//...";

const FLAGS: [&str; 6] = [
    "--output=streamed_jsonproto",
    "--proto:output_rule_attrs=tags",
    "--noproto:default_values",
    "--noproto:locations",
    "--noproto:instantiation_stack",
    "--",
];

#[inline]
pub fn direct_inputs(
    workspace: &Path,
    runner: &dyn QueryRunner,
    startup_options: &[String],
) -> Result<BTreeMap<String, Vec<String>>, ResolveError> {
    let mut argv = dx_process::settingless_argv(SettinglessVerb::Query, startup_options);
    argv.extend(FLAGS.map(str::to_owned));
    argv.push(EXPRESSION.to_owned());
    let result = ResolveError::run(runner, &argv, workspace, EXPRESSION)?;
    parse_inputs(&result.stdout, EXPRESSION)
}
