use core::cell::RefCell;
use core::slice;
use std::collections::BTreeSet;
use std::ffi::OsString;
use std::fmt;
use std::io;
use std::io::Write;
use std::path::{Path, PathBuf};

use dx_adopt::SourceTree;
use dx_error::DxError;
use dx_output::{NoticeEvent, OutputMode, notice_event};
use dx_path::state::IDE_LANGUAGES;
use dx_plan::resolve::{QueryResult, QueryRunner, ResolveError, languages_in_scope, quote_set};
use dx_source_stamp::{SourceStamp, WorkspaceStamp};
use tempfile::NamedTempFile;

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

fn universe_rc(universe: &[String]) -> io::Result<NamedTempFile> {
    let scope = format!("--universe_scope={}", universe.join(","));
    let mut file = NamedTempFile::new()?;
    writeln!(file, "aquery {}", dx_rc::quote(&scope))?;
    Ok(file)
}

impl dx_ide::Runner for BazelBuild<'_> {
    fn aquery(&self, expr: &str, universe: &[String]) -> Result<String, DxError> {
        let rc = universe_rc(universe).map_err(|error| {
            DxError::from_io(
                format!("could not write the targets of the aquery: {error}"),
                &error,
            )
        })?;
        let rc_option = format!("--bazelrc={}", rc.path().display());
        let startup = [slice::from_ref(&rc_option), self.startup].concat();
        let scoped = BazelBuild {
            startup: &startup,
            ..*self
        };
        let options = ["--output=jsonproto".to_owned()];
        scoped.run(&scoped.argv("aquery", &options, &[expr.to_owned()])?)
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
    pub vars: Vec<(OsString, OsString)>,
}

impl Request<'_> {
    fn languages(&self) -> Result<BTreeSet<String>, ResolveError> {
        let workspace = self.tree.root();
        let sources = WorkspaceStamp::of_packages(workspace);
        let stamp = SourceStamp::new(
            &sources,
            IDE_LANGUAGES,
            &[IDE_LANGUAGES.to_owned()],
            self.startup,
            &[],
            self.vars.clone(),
        );
        if self.failed == Failed::Keep
            && let Some(recorded) = stamp
                .read_local()
                .and_then(|body| serde_json::from_slice(body).ok())
        {
            return Ok(recorded);
        }
        let excluded = dx_adopt::excluded_scopes(self.tree).map_err(ResolveError::Config)?;
        let languages =
            languages_in_scope(&[], &excluded, workspace, self.query_runner, self.startup)?;
        stamp.write_local(serde_json::json!(languages).to_string().as_bytes());
        Ok(languages.into_iter().map(str::to_owned).collect())
    }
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
    let languages = match request.languages() {
        Ok(languages) => languages,
        Err(error) => {
            return Some(DxError::failure(format!(
                "ide refresh failed: could not read the rules of the repository: {}",
                error.with_cause()
            )));
        }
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
        &languages.iter().map(String::as_str).collect(),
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
    use core::cell::Cell;
    use core::iter;
    use dx_ide::Runner as _;
    use dx_plan::args::BuildMode;
    use dx_plan::resolve::with_analysis_query;
    use dx_test_scratch::write_settled;
    use dx_testing::cli::{graph_rule_from, graph_stdout, strings};
    use std::fs;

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

    struct Graph {
        code: i32,
        queries: Cell<usize>,
        rule: &'static str,
    }

    impl QueryRunner for Graph {
        fn run_query(&self, _argv: &[String], _cwd: &Path) -> io::Result<QueryResult> {
            self.queries.set(self.queries.get().saturating_add(1));
            Ok(QueryResult {
                code: Some(self.code),
                stdout: graph_stdout(&[graph_rule_from("//app", self.rule, &[])]).into_bytes(),
                stderr: Vec::new(),
            })
        }
    }

    #[test]
    fn automatic_sync_asks_for_the_languages_only_after_a_package_change_or_a_failure() {
        const GO: &str = "@@rules_dx+//go/private:defs.bzl%go_library";
        const PYTHON: &str = "@@rules_dx+//python/private:defs.bzl%py_library";
        let scratch = dx_test_scratch::tempdir("dx-ide-languages-");
        let write = |path, text| write_settled(scratch.path(), path, text).expect("source");
        write("MODULE.bazel", "module(name = \"w\")\n");
        write("app/BUILD.bazel", "go()\n");
        write("app/main.go", "package main\n");
        let run = |failed, code, rule| {
            let graph = Graph {
                code,
                queries: Cell::new(0),
                rule,
            };
            let languages = Request {
                failed,
                program: "bazel",
                query_runner: &graph,
                startup: &[],
                tree: &SourceTree::changing(scratch.path()),
                vars: Vec::new(),
            }
            .languages()
            .ok()
            .map(|languages| languages.into_iter().collect::<Vec<_>>());
            (languages, graph.queries.get())
        };
        let ask = |code, rule| run(Failed::Keep, code, rule);
        let found = |language: &str| Some(vec![language.to_owned()]);
        assert_eq!(ask(1, GO), (None, 1));
        assert_eq!(ask(0, GO), (found("go"), 1));
        write("app/main.go", "package other\n");
        assert_eq!(ask(1, PYTHON), (found("go"), 0));
        assert_eq!(run(Failed::Retry, 0, PYTHON), (found("python"), 1));
        assert_eq!(ask(1, GO), (found("python"), 0));
        write("app/BUILD.bazel", "python()\n");
        assert_eq!(ask(1, PYTHON), (None, 1));
        assert_eq!(ask(0, PYTHON), (found("python"), 1));
        let linked = dx_test_scratch::tempdir("dx-ide-linked-");
        dx_os_sys_core::fs::link_dir(linked.path(), &scratch.path().join("linked")).expect("link");
        assert_eq!(ask(0, PYTHON), (found("python"), 1));
        for (root, rel) in [
            (scratch.path(), "MODULE.bazel"),
            (scratch.path(), "MODULE.bazel.lock"),
            (scratch.path(), ".bazelrc"),
            (scratch.path(), "app/defs.bzl"),
            (scratch.path(), "app/added.go"),
            (linked.path(), "BUILD.bazel"),
        ] {
            write_settled(root, rel, "# edit\n").expect("source");
            assert_eq!(ask(1, GO), (None, 1), "{rel}");
            assert_eq!(ask(0, PYTHON), (found("python"), 1), "{rel}");
        }
    }

    struct Rules(QueryResult);

    impl QueryRunner for Rules {
        fn run_query(&self, _argv: &[String], _cwd: &Path) -> io::Result<QueryResult> {
            Ok(self.0.clone())
        }
    }

    #[test]
    fn an_excluded_folder_adds_no_language_and_may_fail_to_load() {
        const EXCLUDED: &str = "# dx:exclude\n";
        let rules = graph_stdout(&[
            graph_rule_from("//app", "@@rules_dx+//go/private:defs.bzl%go_library", &[]),
            graph_rule_from(
                "//old",
                "@@rules_dx+//python/private:defs.bzl%py_library",
                &[],
            ),
        ]);
        let broken = "ERROR: error loading package 'old': bad syntax\n";
        for (old, code, stderr, want) in [
            ("", 0, "", Some(&["go", "python"][..])),
            (EXCLUDED, 0, "", Some(&["go"])),
            ("", 3, broken, None),
            (EXCLUDED, 3, broken, Some(&["go"])),
        ] {
            let scratch = dx_test_scratch::tempdir("dx-ide-excluded-");
            for (path, text) in [
                ("MODULE.bazel", "module(name = \"w\")\n"),
                ("app/BUILD.bazel", "go()\n"),
                ("old/BUILD.bazel", old),
            ] {
                write_settled(scratch.path(), path, text).expect("source");
            }
            let graph = Rules(QueryResult {
                code: Some(code),
                stdout: rules.clone().into_bytes(),
                stderr: stderr.as_bytes().to_vec(),
            });
            let languages = Request {
                failed: Failed::Keep,
                program: "bazel",
                query_runner: &graph,
                startup: &[],
                tree: &SourceTree::changing(scratch.path()),
                vars: Vec::new(),
            }
            .languages();
            let found: Option<Vec<String>> =
                languages.ok().map(|found| found.into_iter().collect());
            assert_eq!(
                found.as_deref(),
                want.map(|want| want.iter().map(|&name| name.to_owned()).collect::<Vec<_>>())
                    .as_deref(),
                "{old:?}, exit {code}"
            );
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
            ide.aquery("//a", &strings(&["//..."])).map(|_| built)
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

    struct RcOptions;

    impl QueryRunner for RcOptions {
        fn run_query(&self, argv: &[String], _cwd: &Path) -> io::Result<QueryResult> {
            const WINDOWS_COMMAND_LINE: usize = 32_767;
            let length: usize = argv.iter().map(|arg| arg.len().saturating_add(1)).sum();
            if length > WINDOWS_COMMAND_LINE {
                return Err(io::ErrorKind::ArgumentListTooLong.into());
            }
            let given = dx_rc::explicit_rc_files(&|_| None, argv);
            let read = |path: &Path| {
                given
                    .iter()
                    .any(|rc| rc == path)
                    .then(|| fs::read_to_string(path).expect("rc file"))
            };
            let options: Vec<String> =
                dx_rc::load_rc(&|_| None, Path::new("/w"), &read, true, argv)
                    .iter()
                    .filter(|line| line.command() == verb(argv))
                    .flat_map(|line| line.tokens().to_vec())
                    .collect();
            Ok(QueryResult {
                code: Some(0),
                stdout: options.join("\n").into_bytes(),
                stderr: Vec::new(),
            })
        }
    }

    #[test]
    fn an_aquery_can_leave_out_more_targets_than_a_command_line_holds() {
        let ide = BazelBuild {
            program: "bazel",
            query_runner: &RcOptions,
            startup: &strings(&["--bazelrc=/dev/null"]),
            workspace: Path::new("/w"),
        };
        let universe: Vec<String> = iter::once("//...".to_owned())
            .chain((0u32..4000u32).map(|n| format!("-//pkg{n}:every #{n} \"suite\"")))
            .collect();
        assert_eq!(
            ide.aquery("//...", &universe).expect("aquery"),
            format!("--universe_scope={}", universe.join(","))
        );
    }
}
