use quality_commands::commands;

use super::explicit_steps::staged_path;
use super::split::{SplitCheck, required_config};
use super::{Invocation, Path, PathBuf, RealTool, RunnerError, execution};
use quality_exec_schema::schema::FILES_COMMA_JOINED;

const PARSED: &[&str] = &[
    "csharpier",
    "detekt",
    "fantomas",
    "google_java_format",
    "ktfmt",
    "scalafmt",
];

pub(super) fn parser(tool_id: &str) -> Option<&'static str> {
    PARSED.iter().copied().find(|id| *id == tool_id)
}

pub(super) const SPLIT_CHECKS: &[SplitCheck] = &[
    SplitCheck {
        each_file: false,
        id: "detekt",
        invocation: Some(|input| {
            let baseline = input
                .staged
                .iter()
                .find(|name| super::has_extension(name, "xml"))
                .map(|name| staged_path(input.scratch_root, name));
            let classpath: Vec<PathBuf> = input
                .staged
                .iter()
                .filter(|name| {
                    name.starts_with("dx-detekt/aux/") && super::has_extension(name, "jar")
                })
                .map(|name| staged_path(input.scratch_root, name))
                .collect();
            let classpath: Vec<&Path> = classpath.iter().map(PathBuf::as_path).collect();
            commands::detekt_check(
                &input.tool.binary,
                &[Path::new(FILES_COMMA_JOINED)],
                required_config(input, "detekt")?,
                baseline.as_deref(),
                &detekt_report(input.scratch_root),
                &classpath,
            )
            .map_err(|err| execution("detekt", err.to_string()))
        }),
        per_file_on_failure: |_| false,
    },
    SplitCheck {
        each_file: false,
        id: "csharpier",
        invocation: Some(|input| {
            Ok(commands::csharpier_check(
                &input.tool.binary,
                input.refs,
                input.config,
            ))
        }),
        per_file_on_failure: |_| false,
    },
    SplitCheck {
        each_file: false,
        id: "fantomas",
        invocation: Some(|input| Ok(commands::fantomas_check(&input.tool.binary, input.refs))),
        per_file_on_failure: |_| false,
    },
    SplitCheck {
        each_file: false,
        id: "google_java_format",
        invocation: Some(|input| {
            Ok(commands::google_java_format_check(
                &input.tool.binary,
                input.refs,
            ))
        }),
        per_file_on_failure: |_| false,
    },
    SplitCheck {
        each_file: false,
        id: "ktfmt",
        invocation: Some(|input| Ok(commands::ktfmt_check(&input.tool.binary, input.refs))),
        per_file_on_failure: |_| false,
    },
    SplitCheck {
        each_file: false,
        id: "scalafmt",
        invocation: Some(|input| {
            Ok(commands::scalafmt_check(
                &input.tool.binary,
                input.refs,
                input.config,
            ))
        }),
        per_file_on_failure: |_| false,
    },
];

pub(super) fn spotbugs_invocation(
    tool_id: &str,
    tool: &RealTool,
    staged: &[&str],
    scratch_root: &Path,
    config: Option<&Path>,
) -> Result<Invocation, RunnerError> {
    let jars = |prefix: &str| -> Vec<PathBuf> {
        staged
            .iter()
            .filter(|name| name.starts_with(prefix) && super::has_extension(name, "jar"))
            .map(|name| staged_path(scratch_root, name))
            .collect()
    };
    let owned = jars("dx-spotbugs/owned/");
    let auxiliary = jars("dx-spotbugs/aux/");
    let targets: Vec<&Path> = owned.iter().map(PathBuf::as_path).collect();
    let aux_refs: Vec<&Path> = auxiliary.iter().map(PathBuf::as_path).collect();
    commands::spotbugs_check(
        &tool.binary,
        &targets,
        &aux_refs,
        tool.args.first().map_or("default", String::as_str),
        config,
    )
    .map_err(|err| execution(tool_id, err.to_string()))
}

pub(super) fn detekt_report(scratch_root: &Path) -> PathBuf {
    staged_path(scratch_root, quality_plan_types::DETEKT_REPORT_REL)
}
