use super::{ImagesInputs, run_images};
use core::cell::RefCell;
use dx_audit::exception::load_security;
use dx_exec_reports::pinned_tool::QueryBazel;
use dx_output::Threshold;
use dx_plan::resolve::{QueryResult, QueryRunner};
use dx_process::{ChildStatus, PinnedVar, Runner};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

const TODAY: &str = "2026-01-15";

struct ImageQueries {
    calls: RefCell<Vec<Vec<String>>>,
    execroot: PathBuf,
}

impl QueryRunner for ImageQueries {
    fn run_query(&self, argv: &[String], _cwd: &Path) -> io::Result<QueryResult> {
        self.calls.borrow_mut().push(argv.to_vec());
        let last = argv.last().map_or("", String::as_str);
        let stdout = if last == "execution_root" {
            self.execroot.to_string_lossy().into_owned()
        } else if last.starts_with("--query_file=") {
            "//app:a_config\n//app:b_config\n".to_owned()
        } else {
            format!("bazel-out/{}.tar\n", last.trim_start_matches("//app:"))
        };
        Ok(QueryResult {
            code: Some(0),
            stdout: stdout.into_bytes(),
            stderr: Vec::new(),
        })
    }
}

struct Trivy {
    bin: PathBuf,
    calls: RefCell<Vec<Vec<String>>>,
}

impl Runner for Trivy {
    fn pinned_tool(&self, var: &str) -> PinnedVar {
        assert_eq!(var, "DX_TRIVY_BIN");
        PinnedVar::Path(self.bin.clone())
    }

    fn run(&self, argv: &[String], _cwd: &Path, _env: &[(&str, &str)]) -> io::Result<ChildStatus> {
        self.calls.borrow_mut().push(argv.to_vec());
        let after = |flag: &str| {
            argv.iter()
                .position(|arg| arg == flag)
                .and_then(|at| argv.get(at + 1))
                .map(PathBuf::from)
        };
        if argv.iter().any(|arg| arg == "--download-db-only") {
            let cache = after("--cache-dir").ok_or_else(|| io::Error::other("no --cache-dir"))?;
            fs::create_dir_all(cache.join("db"))?;
            fs::write(cache.join("db/metadata.json"), "{}")?;
        } else if let Some(report) = after("--output") {
            fs::write(report, r#"{"Results":[]}"#)?;
        }
        Ok(ChildStatus::exited(0))
    }
}

#[test]
fn every_image_reuses_one_execution_root_and_one_trivy_database() {
    let temp = dx_test_scratch::tempdir("dx-audit-images-");
    let workspace = temp.path().join("ws");
    fs::create_dir_all(&workspace).expect("workspace");
    let execroot = temp.path().join("execroot");
    let queries = ImageQueries {
        calls: RefCell::new(Vec::new()),
        execroot: execroot.clone(),
    };
    let trivy = Trivy {
        bin: temp.path().join("trivy"),
        calls: RefCell::new(Vec::new()),
    };
    let bazel = QueryBazel {
        query_runner: &queries,
        startup: &[],
        workspace: &workspace,
    };
    let policy = load_security(None).expect("shipped base");
    let result = run_images(&ImagesInputs {
        bazel: &bazel,
        bazel_options: &[],
        exceptions: &[],
        excludes: &[],
        fail_on: Threshold::Error,
        nonce: 7,
        offline: false,
        pid: 1,
        policy: &policy,
        runner: &trivy,
        scopes: &["//...".to_owned()],
        temp_dir: temp.path(),
        today: TODAY,
        workspace: &workspace,
    });
    assert_eq!(result.incomplete, None);
    let infos = queries
        .calls
        .borrow()
        .iter()
        .filter(|argv| argv.last().is_some_and(|arg| arg == "execution_root"))
        .count();
    assert_eq!(infos, 1);
    let calls = trivy.calls.borrow();
    let downloads = calls
        .iter()
        .filter(|argv| argv.iter().any(|arg| arg == "--download-db-only"))
        .count();
    assert_eq!(downloads, 1);
    let inputs: Vec<&str> = calls
        .iter()
        .filter_map(|argv| {
            let at = argv.iter().position(|arg| arg == "--input")?;
            argv.get(at + 1).map(String::as_str)
        })
        .collect();
    let expected: Vec<String> = ["a_config", "b_config"]
        .iter()
        .map(|name| {
            execroot
                .join(format!("bazel-out/{name}.tar"))
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    assert_eq!(inputs, expected);
}
