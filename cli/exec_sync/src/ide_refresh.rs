use core::cell::RefCell;
use std::fmt;
use std::io;
use std::io::Write;
use std::path::{Path, PathBuf};

use dx_adopt::SourceTree;
use dx_error::DxError;
use dx_output::{NoticeEvent, OutputMode, notice_event};
use dx_plan::resolve::{QueryResult, QueryRunner, quote_set};

pub use dx_ide::Failed;

use dx_error::notice::NoticeCode;
use dx_exec_core::common::{emit_built, flush_out};
use dx_plan::plan;
use dx_process_core::with_program;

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

    fn build_files(&self, labels: &[String]) -> Result<Vec<PathBuf>, DxError> {
        drop(self.run(&self.argv("build", &[], labels)?)?);
        let expression = format!("set({})", quote_set(labels));
        let options = ["--output=files".to_owned()];
        let files = self.run(&self.argv("cquery", &options, &[expression])?)?;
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
        self.build_files(&rule_labels)
    }

    fn build_label(&self, label: &str) -> Result<Vec<PathBuf>, DxError> {
        self.build_files(&[label.to_owned()])
    }

    fn execution_root(&self) -> Result<PathBuf, DxError> {
        self.info("execution_root")
    }

    fn query(&self, expr: &str) -> Result<Vec<String>, DxError> {
        let head = dx_process::settingless_argv(dx_process::SettinglessVerb::Query, self.startup);
        let mut argv = with_program(self.program, head);
        argv.push(expr.to_owned());
        Ok(self.run(&argv)?.lines().map(str::to_owned).collect())
    }
}

pub struct Request<'input> {
    pub failed: Failed,
    pub program: &'input str,
    pub query_runner: &'input dyn QueryRunner,
    pub startup: &'input [String],
    pub tree: &'input SourceTree,
}

impl fmt::Debug for Request<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Request")
            .field("failed", &self.failed)
            .field("program", &self.program)
            .field("startup", &self.startup)
            .finish_non_exhaustive()
    }
}

#[must_use]
#[inline]
pub fn refresh(request: &Request<'_>, announce: &dyn Fn(&str)) -> Option<DxError> {
    let tree = request.tree;
    let bazel = BazelBuild {
        program: request.program,
        query_runner: request.query_runner,
        startup: request.startup,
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
    let starting = |plugins: &[&str]| {
        announce(&format!(
            "updating the editor files for {}; this can download and install the locked packages",
            plugins.join(", ")
        ));
    };
    match dx_ide::refresh(
        tree.root(),
        &extensions,
        &tools,
        &bazel,
        request.failed,
        &starting,
    ) {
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

#[inline]
pub fn refresh_and_warn(
    request: &Request<'_>,
    output: OutputMode,
    progress: bool,
    out: &mut dyn Write,
    err: &mut dyn Write,
) {
    let stderr = RefCell::new(&mut *err);
    let announce = |line: &str| {
        if progress {
            dx_output::write_stderr(&mut **stderr.borrow_mut(), format_args!("dx: {line}\n"));
        }
    };
    let Some(error) = refresh(request, &announce) else {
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
        let next = match request.failed {
            Failed::Keep => "; next: dx sync",
            Failed::Retry => "",
        };
        dx_output::write_stderr(
            err,
            format_args!(
                "dx: {}: {message}{next}\n",
                NoticeCode::IdeRefreshFailed.name()
            ),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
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
                "query" => b"//g:one\n//g:two\n",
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
            let built = ide.build(&strings(&["ide:tool", "ide:other"]))?;
            assert_eq!(ide.build_label("//a")?, built);
            assert_eq!(ide.query("labels(srcs, //g)")?, ["//g:one", "//g:two"]);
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
            [
                "build", "cquery", "info", "build", "cquery", "query", "aquery"
            ]
        );
        let expression = |launch: usize| launches[launch].last().map(String::as_str);
        assert_eq!(
            expression(1),
            Some("set(\"@rules_dx//ide:other\" \"@rules_dx//ide:tool\")")
        );
        assert_eq!(expression(4), Some("set(\"//a\")"));
        for argv in &launches {
            assert_eq!(argv[0], "/opt/bazelisk", "{argv:?}");
        }
        let shared = [strings(&["--config=dx_build_release"]), options].concat();
        for argv in launches
            .iter()
            .filter(|argv| !["info", "query"].contains(&verb(argv)))
        {
            let given: Vec<&String> = argv.iter().filter(|arg| shared.contains(arg)).collect();
            assert_eq!(given, shared.iter().collect::<Vec<_>>(), "{argv:?}");
        }
    }
}
