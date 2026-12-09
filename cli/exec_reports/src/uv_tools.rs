use crate::pinned_tool::{PinnedTool, PinnedToolError, QueryBazel, resolve_pinned};
use dx_update::backend::UvClosure;
use std::fmt;
use std::path::Path;

type Resolved = (Option<String>, Option<String>);

/// The uv tools type.
pub struct UvTools<'input> {
    bazel: &'input dyn dx_tool_resolve::Bazel,
    offline: bool,
    python: Option<Resolved>,
    runner: &'input dyn dx_process::Runner,
    uv: Option<Resolved>,
}

impl fmt::Debug for UvTools<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("UvTools")
            .field("offline", &self.offline)
            .field("python", &self.python)
            .field("uv", &self.uv)
            .finish_non_exhaustive()
    }
}

impl<'input> UvTools<'input> {
    /// Closure.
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
                None => match be::uv_python_label() {
                    Some(label) => self.resolve(be::UV_PYTHON_VAR, label),
                    None => (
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

    /// New.
    #[inline]
    pub fn new(
        runner: &'input dyn dx_process::Runner,
        bazel: &'input dyn dx_tool_resolve::Bazel,
        offline: bool,
    ) -> Self {
        UvTools {
            runner,
            bazel,
            offline,
            uv: None,
            python: None,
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

/// Configured uv closure.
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
    UvTools::new(runner, &bazel, offline).closure()
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::cell::RefCell;
    use dx_plan::resolve::{CachedInfo, QueryResult, QueryRunner};
    use dx_update::backend as be;
    use std::fs;
    use std::io;
    use std::path::Path;

    struct Calls {
        infos: RefCell<Vec<Vec<String>>>,
        queries: RefCell<Vec<Vec<String>>>,
        root: String,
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
            let python = argv.last().map(String::as_str) == be::uv_python_label();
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

    #[test]
    fn uv_and_python_share_one_info_process() {
        let dir = dx_test_scratch::scratch("dx-uv-tools-").expect("scratch");
        for rel in ["external/uv/uv", "external/py/bin/python"] {
            let file = dir.path().join(rel);
            fs::create_dir_all(file.parent().expect("parent")).expect("dir");
            fs::write(&file, b"").expect("file");
        }
        let calls = Calls {
            root: dir.path().to_string_lossy().into_owned(),
            queries: RefCell::new(Vec::new()),
            infos: RefCell::new(Vec::new()),
        };
        let cached = CachedInfo::new(&calls);
        let closure = configured_uv_closure(&VersionRunner, &cached, dir.path(), &[], false);
        assert!(closure.uv.is_some(), "{:?}", closure.uv_detail);
        assert!(closure.python.is_some(), "{:?}", closure.python_detail);
        assert_eq!(calls.queries.borrow().len(), 2);
        assert_eq!(calls.infos.borrow().len(), 1);
    }
}
