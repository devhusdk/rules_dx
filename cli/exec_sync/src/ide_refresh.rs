use std::io::Write;
use std::path::{Path, PathBuf};

use dx_adopt::SourceTree;
use dx_error::DxError;
use dx_output::{NoticeEvent, OutputMode, notice_event};
use dx_plan::resolve::QueryRunner;

use dx_exec_core::common::{emit_built, flush_out};
use dx_exec_core::notice_codes::CODE_IDE_REFRESH_FAILED;
use dx_plan::plan;

struct BazelBuild<'input> {
    query_runner: &'input dyn QueryRunner,
    startup: &'input [String],
    workspace: &'input Path,
}

impl BazelBuild<'_> {
    fn argv(
        &self,
        verb: &str,
        options: &[String],
        labels: &[String],
    ) -> Result<Vec<String>, DxError> {
        plan::bazel_argv(verb, options, &[], &[], labels, self.startup)
            .map_err(|error| DxError::infra(format!("could not build the {verb} argv: {error}")))
    }

    fn build_files(&self, labels: &[String], options: &[String]) -> Result<Vec<PathBuf>, DxError> {
        drop(self.run(&self.argv("build", options, labels)?)?);
        let mut cquery_options = options.to_vec();
        cquery_options.push("--output=files".to_owned());
        let files = self.run(&self.argv("cquery", &cquery_options, labels)?)?;
        let output_base = self.info("output_base")?;
        let execution_root = self.info("execution_root")?;
        Ok(files
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .map(|line| {
                if line.starts_with("external/") {
                    dx_tool_resolve::join_under(&output_base.to_string_lossy(), line)
                } else if line.starts_with("bazel-out/") {
                    dx_tool_resolve::join_under(&execution_root.to_string_lossy(), line)
                } else {
                    self.workspace.join(line)
                }
            })
            .collect())
    }

    fn info(&self, key: &str) -> Result<PathBuf, DxError> {
        let mut argv =
            dx_process::settingless_argv(dx_process::SettinglessVerb::Info, self.startup);
        argv.push(key.to_owned());
        let text = self.run(&argv)?;
        Ok(PathBuf::from(text.trim()))
    }

    fn run(&self, argv: &[String]) -> Result<String, DxError> {
        let result = self
            .query_runner
            .run_query(argv, self.workspace)
            .map_err(|error| DxError::infra(format!("could not run bazel: {error}")))?;
        if result.code != Some(0i32) {
            return Err(DxError::failure(dx_tool_resolve::exit_detail(
                result.code,
                &result.stderr,
            )));
        }
        Ok(String::from_utf8_lossy(&result.stdout).into_owned())
    }
}

impl dx_ide::Runner for BazelBuild<'_> {
    fn aquery(&self, expr: &str) -> Result<String, DxError> {
        let options = ["--output=jsonproto".to_owned()];
        let argv = self.argv("aquery", &options, &[expr.to_owned()])?;
        self.run(&argv)
    }

    fn build(&self, labels: &[String]) -> Result<Vec<PathBuf>, DxError> {
        let rule_labels: Vec<String> = labels
            .iter()
            .map(|label| plan::rules_dx_label(label))
            .collect();
        self.build_files(&rule_labels, &[])
    }

    fn build_group(&self, labels: &[String], group: &str) -> Result<Vec<PathBuf>, DxError> {
        self.build_files(labels, &[format!("--output_groups={group}")])
    }

    fn execution_root(&self) -> Result<PathBuf, DxError> {
        self.info("execution_root")
    }
}

#[must_use]
#[inline]
pub fn refresh(
    tree: &SourceTree,
    query_runner: &dyn QueryRunner,
    startup: &[String],
) -> Option<DxError> {
    let bazel = BazelBuild {
        query_runner,
        startup,
        workspace: tree.root(),
    };
    match dx_ide::refresh(tree.root(), &dx_adopt::file_extensions(tree), &bazel) {
        Ok(report) => report.warning().map(DxError::failure),
        Err(error) => Some(DxError::new(
            error.kind(),
            format!("ide refresh failed: {error}"),
        )),
    }
}

#[inline]
pub fn warning_event(message: &str) -> Result<serde_json::Value, dx_output::OutputError> {
    notice_event(&NoticeEvent::warning(CODE_IDE_REFRESH_FAILED, message))
}

pub(crate) fn refresh_and_warn(
    tree: &SourceTree,
    query_runner: &dyn QueryRunner,
    startup: &[String],
    output: OutputMode,
    out: &mut dyn Write,
    err: &mut dyn Write,
) {
    let Some(error) = refresh(tree, query_runner, startup) else {
        return;
    };
    let message = error.message();
    if output == OutputMode::Json {
        if emit_built(out, warning_event(message)).is_ok()
            && let Err(code) = flush_out(out)
        {
            tracing::info!(code, "cannot flush the warning event");
        }
    } else {
        dx_output::write_stderr(
            err,
            format_args!("dx: {CODE_IDE_REFRESH_FAILED}: {message}\n"),
        );
    }
}
