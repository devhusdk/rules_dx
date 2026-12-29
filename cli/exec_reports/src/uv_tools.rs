use crate::pinned_tool::{PinnedTool, PinnedToolError, QueryBazel, resolve_pinned};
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
            let (path, detail) = match be::uv_label(self.workspace) {
                Ok(label) => self.resolve(dx_env_vars::UV_BIN, &label),
                Err(error) => (None, Some(error.to_string())),
            };
            match path.map(|path| checked_uv(runner, path)) {
                Some(Ok(path)) => (Some(path), None),
                Some(Err(rejected)) => (None, Some(rejected)),
                None => (None, detail),
            }
        };
        self.uv = Some((uv.clone(), uv_detail.clone()));
        let (python, python_detail) = if uv.is_some() {
            let done = match self.python.take() {
                Some(done) => done,
                None => match be::uv_python_label(self.workspace) {
                    Ok(Some(label)) => self.resolve(dx_env_vars::UV_PYTHON, &label),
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
    pub fn cargo_closure(&mut self) -> UvClosure {
        if let Some(done) = &self.cargo {
            return done.clone();
        }
        let done = self.resolve_cargo();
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

    fn resolve_cargo(&self) -> UvClosure {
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
            tool(&cargo_label, dx_env_vars::CARGO_BIN),
            tool(&rustc_label, dx_env_vars::RUSTC_BIN),
        ) {
            (Ok(cargo), Ok(rustc)) => UvClosure {
                cargo: Some(cargo),
                rustc: Some(rustc),
                ..Default::default()
            },
            (Err(error), _) | (_, Err(error)) => failed(failure_detail(error)),
        }
    }

    fn resolve(&self, var: &str, label: &str) -> Resolved {
        let tool = PinnedTool { label, var };
        match resolve_pinned(self.runner, self.bazel, &tool, self.offline) {
            Ok(path) => (Some(path.to_string_lossy().into_owned()), None),
            Err(PinnedToolError::Invalid) => (None, None),
            Err(error) => (None, Some(failure_detail(error))),
        }
    }
}

fn failure_detail(error: PinnedToolError) -> String {
    match error {
        PinnedToolError::Invalid => "the pinned tool variable is not an absolute path".to_owned(),
        PinnedToolError::Unresolved { detail } => detail,
    }
}

fn checked_uv(runner: &dyn dx_process::Runner, path: String) -> Result<String, String> {
    let wanted = dx_update::backend::UV_VERSION_LINE;
    let Some(line) = runner.tool_version(Path::new(&path)) else {
        return Err(format!("{path} did not run"));
    };
    let reported: Vec<&str> = line.split_whitespace().take(2).collect();
    if reported.join(" ") == wanted {
        Ok(path)
    } else {
        Err(format!("{path} reports `{line}`, not `{wanted}`"))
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
    UvTools::new(runner, &bazel, workspace, false).cargo_closure()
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

    fn closure_in(module: &str, runner: &dyn dx_process::Runner) -> (Calls, UvClosure) {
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
        let closure = configured_uv_closure(runner, &cached, dir.path(), &[], false);
        (calls, closure)
    }

    fn calls_in(module: &str) -> Calls {
        let (calls, closure) = closure_in(module, &VersionRunner);
        assert!(closure.uv.is_some(), "{:?}", closure.uv_detail);
        assert!(closure.python.is_some(), "{:?}", closure.python_detail);
        calls
    }

    struct Answers(Option<&'static str>);

    impl dx_process::Runner for Answers {
        fn run(
            &self,
            _argv: &[String],
            _cwd: &Path,
            _env: &[(&str, &str)],
        ) -> io::Result<dx_process::ChildStatus> {
            Err(io::Error::other("unexpected run"))
        }

        fn tool_version(&self, _path: &Path) -> Option<String> {
            self.0.map(str::to_owned)
        }
    }

    #[test]
    fn a_uv_that_is_found_but_rejected_says_why() {
        for (answer, why) in [
            (None, "did not run"),
            (Some("uv 0.0.0 (old)"), "reports `uv 0.0.0 (old)`"),
        ] {
            let (_calls, closure) = closure_in("", &Answers(answer));
            assert_eq!(closure.uv, None);
            let detail = closure.uv_detail.expect("why");
            let uv = Path::new("external").join("uv").join("uv");
            assert!(
                detail.contains(&*uv.to_string_lossy()) && detail.contains(why),
                "{detail}"
            );
        }
    }

    #[test]
    fn uv_and_python_share_one_info_process() {
        let calls = calls_in("");
        assert_eq!(calls.queries.borrow().len(), 4);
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
