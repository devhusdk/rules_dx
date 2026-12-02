use crate::pinned_tool::{
    PinnedTool, PinnedToolError, QueryBazel, cquery_args, error_detail, resolve_pinned,
};

pub fn configured_uv_closure(
    runner: &dyn dx_process::Runner,
    query_runner: &dyn dx_plan::resolve::QueryRunner,
    workspace: &std::path::Path,
    startup: &[String],
    offline: bool,
) -> dx_update::backend::UvClosure {
    let bazel = QueryBazel {
        query_runner,
        workspace,
        startup,
    };
    UvTools::new(runner, &bazel, offline).closure()
}

type Resolved = (Option<String>, Option<String>);

pub struct UvTools<'a> {
    runner: &'a dyn dx_process::Runner,
    bazel: &'a dyn dx_tool_resolve::Bazel,
    offline: bool,
    uv: Option<Resolved>,
    python: Option<Resolved>,
}

impl<'a> UvTools<'a> {
    pub fn new(
        runner: &'a dyn dx_process::Runner,
        bazel: &'a dyn dx_tool_resolve::Bazel,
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
        let tool = PinnedTool { var, label };
        match resolve_pinned(self.runner, self.bazel, &tool, self.offline) {
            Ok(path) => (Some(path.to_string_lossy().into_owned()), None),
            Err(PinnedToolError::Invalid) => (None, None),
            Err(PinnedToolError::Unresolved { detail }) => (None, Some(detail)),
        }
    }

    fn is_pinned_uv(&self, path: &std::path::Path) -> bool {
        self.runner.tool_version(path).is_some_and(|line| {
            let name_and_version: Vec<&str> = line.split_whitespace().take(2).collect();
            name_and_version.join(" ") == dx_update::backend::UV_VERSION_LINE
        })
    }

    fn resolve_together(&self) -> Option<(Resolved, Option<Resolved>)> {
        use dx_update::backend as be;
        let python_label = be::uv_python_label()?;
        let unpinned = [be::UV_BIN_VAR, be::UV_PYTHON_VAR]
            .iter()
            .all(|var| matches!(self.runner.pinned_tool(var), dx_process::PinnedVar::Unset));
        if !unpinned {
            return None;
        }
        let both = format!("{} + {python_label}", be::UV_LABEL);
        let failed =
            |error: dx_tool_resolve::ResolveError| Some(((None, Some(error_detail(&error))), None));
        let stdout = match self.bazel.cquery_files(&both, &cquery_args(self.offline)) {
            Ok(stdout) => stdout,
            Err(error) => return failed(error),
        };
        let rels: Vec<&str> = stdout
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .collect();
        if rels.len() != 2 {
            return None;
        }
        let mut paths = Vec::new();
        for rel in rels {
            match dx_tool_resolve::resolve_artifact(self.bazel, &both, rel) {
                Ok(path) => paths.push(path),
                Err(error) => return failed(error),
            }
        }
        let Some(uv_index) = paths.iter().position(|path| self.is_pinned_uv(path)) else {
            return Some(((None, None), None));
        };
        let render = |path: &std::path::Path| Some(path.to_string_lossy().into_owned());
        let uv = paths.get(uv_index).and_then(|path| render(path));
        let python = paths.get(1 - uv_index).and_then(|path| render(path));
        Some(((uv, None), Some((python, None))))
    }

    pub fn closure(&mut self) -> dx_update::backend::UvClosure {
        use dx_update::backend as be;
        if self.uv.is_none()
            && self.python.is_none()
            && let Some((uv, python)) = self.resolve_together()
        {
            self.uv = Some(uv);
            self.python = python;
        }
        let (uv, uv_detail) = if let Some(done) = self.uv.take() {
            done
        } else {
            let (path, detail) = self.resolve(be::UV_BIN_VAR, be::UV_LABEL);
            let path = path.filter(|path| self.is_pinned_uv(std::path::Path::new(path)));
            (path, detail)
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
        be::UvClosure {
            uv,
            python,
            uv_detail,
            python_detail,
            ..Default::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dx_plan::resolve::{CachedInfo, QueryResult, QueryRunner};
    use dx_update::backend as be;
    use std::cell::RefCell;
    use std::io;
    use std::path::Path;

    struct Calls {
        root: String,
        both: String,
        queries: RefCell<Vec<Vec<String>>>,
        infos: RefCell<Vec<Vec<String>>>,
    }

    fn ok(stdout: String) -> io::Result<QueryResult> {
        Ok(QueryResult {
            code: Some(0),
            stdout: stdout.into_bytes(),
            stderr: Vec::new(),
        })
    }

    impl QueryRunner for Calls {
        fn run_query(&self, argv: &[String], _cwd: &Path) -> io::Result<QueryResult> {
            self.queries.borrow_mut().push(argv.to_vec());
            let stdout = match argv.last().map(String::as_str) {
                Some(last) if Some(last) == be::uv_python_label() => "external/py/bin/python\n",
                Some(last) if last == self.both => "external/py/bin/python\nexternal/uv/uv\n",
                _ => "external/uv/uv\n",
            };
            ok(stdout.to_owned())
        }

        fn run_info(&self, argv: &[String], _cwd: &Path) -> io::Result<QueryResult> {
            self.infos.borrow_mut().push(argv.to_vec());
            ok(format!(
                "output_base: {root}\nexecution_root: {root}\n",
                root = self.root
            ))
        }
    }

    struct VersionRunner {
        pinned_python: bool,
    }

    impl dx_process::Runner for VersionRunner {
        fn run(
            &self,
            _argv: &[String],
            _cwd: &Path,
            _env: &[(&str, &str)],
        ) -> io::Result<dx_process::ChildStatus> {
            Err(io::Error::other("unexpected run"))
        }

        fn pinned_tool(&self, var: &str) -> dx_process::PinnedVar {
            if self.pinned_python && var == be::UV_PYTHON_VAR {
                dx_process::PinnedVar::Path(std::path::PathBuf::from("/pinned/python"))
            } else {
                dx_process::PinnedVar::Unset
            }
        }

        fn tool_version(&self, path: &Path) -> Option<String> {
            path.ends_with("uv")
                .then(|| format!("{} (test)", be::UV_VERSION_LINE))
        }
    }

    fn closure_with(pinned_python: bool) -> (be::UvClosure, Calls) {
        let dir = dx_test_scratch::scratch("dx-uv-tools-").expect("scratch");
        for rel in ["external/uv/uv", "external/py/bin/python"] {
            let file = dir.path().join(rel);
            std::fs::create_dir_all(file.parent().expect("parent")).expect("dir");
            std::fs::write(&file, b"").expect("file");
        }
        let calls = Calls {
            root: dir.path().to_string_lossy().into_owned(),
            both: format!(
                "{} + {}",
                be::UV_LABEL,
                be::uv_python_label().expect("python label")
            ),
            queries: RefCell::new(Vec::new()),
            infos: RefCell::new(Vec::new()),
        };
        let cached = CachedInfo::new(&calls);
        let closure = configured_uv_closure(
            &VersionRunner { pinned_python },
            &cached,
            dir.path(),
            &[],
            false,
        );
        (closure, calls)
    }

    #[test]
    fn uv_and_python_share_one_query_and_one_info_process() {
        let (closure, calls) = closure_with(false);
        assert!(
            closure
                .uv
                .as_deref()
                .is_some_and(|path| path.ends_with("uv")),
            "{:?}",
            closure.uv_detail
        );
        assert!(
            closure
                .python
                .as_deref()
                .is_some_and(|path| path.ends_with("python")),
            "{:?}",
            closure.python_detail
        );
        assert_eq!(calls.queries.borrow().len(), 1);
        assert_eq!(calls.infos.borrow().len(), 1);
    }

    #[test]
    fn a_pinned_python_leaves_a_plain_uv_query() {
        let (closure, calls) = closure_with(true);
        assert!(closure.uv.is_some(), "{:?}", closure.uv_detail);
        assert_eq!(closure.python.as_deref(), Some("/pinned/python"));
        assert_eq!(calls.queries.borrow().len(), 1);
        assert!(
            calls
                .queries
                .borrow()
                .iter()
                .flatten()
                .all(|arg| arg != &calls.both),
            "uv is queried alone"
        );
    }
}
