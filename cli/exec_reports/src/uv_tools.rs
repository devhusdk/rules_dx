use crate::pinned_tool::{PinnedTool, PinnedToolError, QueryBazel, resolve_pinned};
use dx_process::PinnedVar;
use dx_update::backend::UvClosure;
use std::fmt;
use std::path::Path;

type Resolved = (Option<String>, Option<String>);

pub struct UvTools<'input> {
    bazel: &'input dyn dx_tool_resolve::Bazel,
    cargo: Option<UvClosure>,
    offline: bool,
    python: Option<Resolved>,
    runner: &'input dyn dx_process::Runner,
    uv: Option<Resolved>,
    workspace: &'input Path,
}

impl fmt::Debug for UvTools<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("UvTools")
            .field("cargo", &self.cargo)
            .field("offline", &self.offline)
            .field("python", &self.python)
            .field("uv", &self.uv)
            .field("workspace", &self.workspace)
            .finish_non_exhaustive()
    }
}

impl<'input> UvTools<'input> {
    #[inline]
    pub fn closure(&mut self) -> UvClosure {
        use dx_update::backend as be;
        let runner = self.runner;
        let (uv, uv_detail) = if let Some(done) = self.uv.take() {
            done
        } else {
            let (path, detail) = self.resolve(be::UV_BIN_VAR, be::UV_LABEL);
            let usable = path.filter(|path| {
                runner.tool_version(Path::new(path)).is_some_and(|line| {
                    let name_and_version: Vec<&str> = line.split_whitespace().take(2).collect();
                    name_and_version.join(" ") == be::UV_VERSION_LINE
                })
            });
            (usable, detail)
        };
        self.uv = Some((uv.clone(), uv_detail.clone()));
        let (python, python_detail) = if uv.is_some() {
            let done = match self.python.take() {
                Some(done) => done,
                None => match be::uv_python_label(self.workspace) {
                    Ok(Some(label)) => self.resolve(be::UV_PYTHON_VAR, &label),
                    Err(error) => (None, Some(error.to_string())),
                    Ok(None) => (
                        None,
                        Some("python/lang.json names no python_interpreter command".to_owned()),
                    ),
                },
            };
            self.python = Some(done.clone());
            done
        } else {
            (None, None)
        };
        UvClosure {
            uv,
            python,
            uv_detail,
            python_detail,
            ..Default::default()
        }
    }

    #[inline]
    pub fn cargo_closure(&mut self, startup: &[String]) -> UvClosure {
        if let Some(done) = &self.cargo {
            return done.clone();
        }
        let done = self.resolve_cargo(startup);
        self.cargo = Some(done.clone());
        done
    }

    #[inline]
    pub fn new(
        runner: &'input dyn dx_process::Runner,
        bazel: &'input dyn dx_tool_resolve::Bazel,
        workspace: &'input Path,
        offline: bool,
    ) -> Self {
        UvTools {
            runner,
            bazel,
            cargo: None,
            offline,
            uv: None,
            python: None,
            workspace,
        }
    }

    fn resolve_cargo(&self, startup: &[String]) -> UvClosure {
        use dx_update::backend as be;
        let workspace = self.workspace;
        let failed = |detail: String| UvClosure {
            cargo_detail: Some(detail),
            ..Default::default()
        };
        let (cargo_label, rustc_label) = match be::cargo_tool_labels(workspace) {
            Ok(labels) => labels,
            Err(error) => return failed(error.to_string()),
        };
        if !matches!(
            self.runner.pinned_tool(be::RUSTC_BIN_VAR),
            PinnedVar::Path(_)
        ) {
            let mut argv = dx_process::BazelHead::default()
                .with_startup(startup.to_vec())
                .argv("build");
            argv.push(rustc_label.clone());
            match self.runner.run(&argv, workspace, &[]) {
                Ok(status) if status.code == Some(0i32) => {}
                Ok(status) => {
                    return failed(format!(
                        "`bazel build {rustc_label}` exited {:?}",
                        status.code
                    ));
                }
                Err(error) => {
                    return failed(format!(
                        "could not run `bazel build {rustc_label}`: {error}"
                    ));
                }
            }
        }
        let tool = |label: &str, var: &str| {
            resolve_pinned(
                self.runner,
                self.bazel,
                &PinnedTool { label, var },
                self.offline,
            )
            .map(|path| path.to_string_lossy().into_owned())
        };
        match (
            tool(&cargo_label, be::CARGO_BIN_VAR),
            tool(&rustc_label, be::RUSTC_BIN_VAR),
        ) {
            (Ok(cargo), Ok(rustc)) => UvClosure {
                cargo: Some(cargo),
                rustc: Some(rustc),
                ..Default::default()
            },
            (Err(error), _) | (_, Err(error)) => failed(match error {
                PinnedToolError::Invalid => {
                    "the pinned tool variable is not an absolute path".to_owned()
                }
                PinnedToolError::Unresolved { detail } => detail,
            }),
        }
    }

    fn resolve(&self, var: &str, label: &str) -> Resolved {
        let tool = PinnedTool { label, var };
        match resolve_pinned(self.runner, self.bazel, &tool, self.offline) {
            Ok(path) => (Some(path.to_string_lossy().into_owned()), None),
            Err(PinnedToolError::Invalid) => (None, None),
            Err(PinnedToolError::Unresolved { detail }) => (None, Some(detail)),
        }
    }
}

#[inline]
pub fn configured_uv_closure(
    runner: &dyn dx_process::Runner,
    query_runner: &dyn dx_plan::resolve::QueryRunner,
    workspace: &Path,
    startup: &[String],
    offline: bool,
) -> UvClosure {
    let bazel = QueryBazel {
        query_runner,
        startup,
        workspace,
    };
    UvTools::new(runner, &bazel, workspace, offline).closure()
}

#[inline]
pub fn configured_cargo_closure(
    runner: &dyn dx_process::Runner,
    query_runner: &dyn dx_plan::resolve::QueryRunner,
    workspace: &Path,
    startup: &[String],
) -> UvClosure {
    let bazel = QueryBazel {
        query_runner,
        startup,
        workspace,
    };
    UvTools::new(runner, &bazel, workspace, false).cargo_closure(startup)
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::cell::RefCell;
    use dx_plan::resolve::{CachedInfo, QueryResult, QueryRunner};
    use dx_update::backend as be;
    use std::fs;
    use std::io;

    struct Calls {
        infos: RefCell<Vec<Vec<String>>>,
        queries: RefCell<Vec<Vec<String>>>,
        root: String,
        python: String,
    }

    impl QueryRunner for Calls {
        fn run_info(&self, argv: &[String], _cwd: &Path) -> io::Result<QueryResult> {
            self.infos.borrow_mut().push(argv.to_vec());
            Ok(ok(format!(
                "output_base: {root}\nexecution_root: {root}\n",
                root = self.root
            )))
        }

        fn run_query(&self, argv: &[String], _cwd: &Path) -> io::Result<QueryResult> {
            self.queries.borrow_mut().push(argv.to_vec());
            let python = argv.last() == Some(&self.python);
            Ok(ok(if python {
                "external/py/bin/python\n".to_owned()
            } else {
                "external/uv/uv\n".to_owned()
            }))
        }
    }

    struct VersionRunner;

    impl dx_process::Runner for VersionRunner {
        fn run(
            &self,
            _argv: &[String],
            _cwd: &Path,
            _env: &[(&str, &str)],
        ) -> io::Result<dx_process::ChildStatus> {
            Err(io::Error::other("unexpected run"))
        }

        fn tool_version(&self, _path: &Path) -> Option<String> {
            Some(format!("{} (test)", be::UV_VERSION_LINE))
        }
    }

    fn ok(stdout: String) -> QueryResult {
        QueryResult {
            code: Some(0),
            stdout: stdout.into_bytes(),
            stderr: Vec::new(),
        }
    }

    fn calls_in(module: &str) -> Calls {
        let dir = dx_test_scratch::tempdir("dx-uv-tools-");
        fs::write(dir.path().join("MODULE.bazel"), module).expect("module");
        for rel in ["external/uv/uv", "external/py/bin/python"] {
            let file = dir.path().join(rel);
            fs::create_dir_all(file.parent().expect("parent")).expect("dir");
            fs::write(&file, b"").expect("file");
        }
        let calls = Calls {
            root: dir.path().to_string_lossy().into_owned(),
            python: be::uv_python_label(dir.path())
                .expect("module")
                .expect("python label"),
            queries: RefCell::new(Vec::new()),
            infos: RefCell::new(Vec::new()),
        };
        let cached = CachedInfo::new(&calls);
        let closure = configured_uv_closure(&VersionRunner, &cached, dir.path(), &[], false);
        assert!(closure.uv.is_some(), "{:?}", closure.uv_detail);
        assert!(closure.python.is_some(), "{:?}", closure.python_detail);
        calls
    }

    #[test]
    fn uv_and_python_share_one_info_process() {
        let calls = calls_in("");
        assert_eq!(calls.queries.borrow().len(), 2);
        assert_eq!(calls.infos.borrow().len(), 1);
    }

    #[test]
    fn a_renamed_rules_dx_names_the_python_label() {
        let calls =
            calls_in("bazel_dep(name = \"rules_dx\", version = \"1.0.0\", repo_name = \"dx\")\n");
        let asked = calls.queries.borrow();
        let python = asked
            .iter()
            .filter_map(|argv| argv.last())
            .find(|label| **label == calls.python)
            .expect("python query");
        assert!(python.starts_with("@dx//"), "{python}");
    }
}
