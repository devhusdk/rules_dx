use std::io;
use std::io::Write;
use std::path::{Path, PathBuf};

use dx_adopt::SourceTree;
use dx_error::DxError;
use dx_output::{NoticeEvent, OutputMode, notice_event};
use dx_plan::resolve::{QueryResult, QueryRunner, quote_set};

use dx_error::notice::NoticeCode;
use dx_exec_core::common::{emit_built, flush_out};
use dx_plan::plan;
use dx_process_core::{launcher_argv0, with_program};

struct BazelBuild<'input> {
    program: &'input str,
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
        let options = [self.query_runner.build_options(), options].concat();
        plan::bazel_argv(verb, &options, &[], &[], labels, self.startup)
            .map(|argv| with_program(self.program, argv))
            .map_err(|error| DxError::infra(format!("could not build the {verb} argv: {error}")))
    }

    fn build_files(&self, labels: &[String], options: &[String]) -> Result<Vec<PathBuf>, DxError> {
        drop(self.run(&self.argv("build", options, labels)?)?);
        let mut cquery_options = options.to_vec();
        cquery_options.push("--output=files".to_owned());
        let expression = format!("set({})", quote_set(labels));
        let files = self.run(&self.argv("cquery", &cquery_options, &[expression])?)?;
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
        let head = dx_process::settingless_argv(dx_process::SettinglessVerb::Info, self.startup);
        let mut argv = with_program(self.program, head);
        argv.push(key.to_owned());
        let text = stdout_of(self.query_runner.run_info(&argv, self.workspace))?;
        Ok(PathBuf::from(text.trim()))
    }

    fn run(&self, argv: &[String]) -> Result<String, DxError> {
        stdout_of(self.query_runner.run_query(argv, self.workspace))
    }
}

fn stdout_of(launched: io::Result<QueryResult>) -> Result<String, DxError> {
    let result =
        launched.map_err(|error| DxError::infra(format!("could not run bazel: {error}")))?;
    if result.code != Some(0i32) {
        return Err(DxError::failure(dx_tool_resolve::exit_detail(
            result.code,
            &result.stderr,
        )));
    }
    Ok(String::from_utf8_lossy(&result.stdout).into_owned())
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
    program: &str,
    startup: &[String],
) -> Option<DxError> {
    let bazel = BazelBuild {
        program,
        query_runner,
        startup,
        workspace: tree.root(),
    };
    let extensions = match dx_adopt::file_extensions(tree) {
        Ok(extensions) => extensions,
        Err(error) => return Some(DxError::failure(format!("ide refresh failed: {error}"))),
    };
    let tools = match dx_adopt::selected_tools(tree) {
        Ok(tools) => tools,
        Err(error) => return Some(DxError::failure(format!("ide refresh failed: {error}"))),
    };
    match dx_ide::refresh(tree.root(), &extensions, &tools, &bazel) {
        Ok(report) => report.warning().map(DxError::failure),
        Err(error) => Some(DxError::new(
            error.kind(),
            format!("ide refresh failed: {error}"),
        )),
    }
}

fn warning_event(message: &str) -> Result<serde_json::Value, dx_output::OutputError> {
    notice_event(&NoticeEvent::warning(NoticeCode::IdeRefreshFailed, message))
}

pub(crate) fn refresh_and_warn(
    tree: &SourceTree,
    query_runner: &dyn QueryRunner,
    startup: &[String],
    output: OutputMode,
    out: &mut dyn Write,
    err: &mut dyn Write,
) {
    let Some(error) = refresh(tree, query_runner, launcher_argv0(), startup) else {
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
            format_args!("dx: {}: {message}\n", NoticeCode::IdeRefreshFailed.name()),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::cell::RefCell;
    use dx_ide::Runner as _;
    use dx_plan::args::BuildMode;
    use dx_plan::resolve::with_analysis_query;
    use dx_testing::cli::strings;

    #[derive(Default)]
    struct Bazel(RefCell<Vec<Vec<String>>>);

    impl QueryRunner for Bazel {
        fn run_query(&self, argv: &[String], _cwd: &Path) -> io::Result<QueryResult> {
            self.0.borrow_mut().push(argv.to_vec());
            let stdout: &[u8] = match verb(argv) {
                "cquery" => b"bazel-out/bin/tool\nexternal/repo/lib\nsrc/a.py\n",
                "info" => b"output_base: /base\nexecution_root: /base/execroot/_main\n",
                _ => b"",
            };
            Ok(QueryResult {
                code: Some(0),
                stdout: stdout.to_vec(),
                stderr: Vec::new(),
            })
        }
    }

    fn verb(argv: &[String]) -> &str {
        argv.iter()
            .skip(1)
            .find(|arg| !arg.starts_with('-'))
            .map_or("", String::as_str)
    }

    #[test]
    fn every_ide_build_keeps_the_configuration_of_the_run_and_asks_for_the_roots_once() {
        let options = strings(&["--repo_env=SET=rust", "--config=team", "--copt=-g"]);
        let bazel = Bazel::default();
        let files = with_analysis_query(&bazel, &options, BuildMode::Release, |query_runner| {
            let ide = BazelBuild {
                program: "/opt/bazelisk",
                query_runner,
                startup: &[],
                workspace: Path::new("/w"),
            };
            let built = ide.build(&strings(&["//ide:tool"]))?;
            assert_eq!(ide.build_group(&strings(&["//b", "//a"]), "group")?, built);
            assert_eq!(ide.execution_root()?, Path::new("/base/execroot/_main"));
            ide.aquery("//a").map(|_| built)
        });
        assert_eq!(
            files.expect("files"),
            [
                "/base/execroot/_main/bazel-out/bin/tool",
                "/base/external/repo/lib",
                "/w/src/a.py",
            ]
            .map(PathBuf::from)
        );
        let launches = bazel.0.into_inner();
        assert_eq!(
            launches.iter().map(|argv| verb(argv)).collect::<Vec<_>>(),
            ["build", "cquery", "info", "build", "cquery", "aquery"]
        );
        assert_eq!(
            launches[4].last().map(String::as_str),
            Some("set(\"//a\" \"//b\")")
        );
        for argv in &launches {
            assert_eq!(argv[0], "/opt/bazelisk", "{argv:?}");
        }
        let shared = [strings(&["--config=dx_build_release"]), options].concat();
        for argv in launches.iter().filter(|argv| verb(argv) != "info") {
            let given: Vec<&String> = argv.iter().filter(|arg| shared.contains(arg)).collect();
            assert_eq!(given, shared.iter().collect::<Vec<_>>(), "{argv:?}");
        }
    }
}
