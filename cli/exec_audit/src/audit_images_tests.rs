use super::{ImagesInputs, ImagesResult, run_images};
use core::cell::RefCell;
use dx_audit::exception::load_security;
use dx_exec_reports::pinned_tool::QueryBazel;
use dx_output::Threshold;
use dx_plan::resolve::{QueryResult, QueryRunner};
use dx_process::{ChildStatus, PinnedVar, Runner};
use dx_testing::cli::strings;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

struct ImageQueries {
    calls: RefCell<Vec<Vec<String>>>,
    execroot: PathBuf,
    expressions: RefCell<Vec<String>>,
}

impl QueryRunner for ImageQueries {
    fn run_query(&self, argv: &[String], _cwd: &Path) -> io::Result<QueryResult> {
        self.calls.borrow_mut().push(argv.to_vec());
        let last = argv.last().map_or("", String::as_str);
        let stdout = if last == "execution_root" {
            self.execroot.to_string_lossy().into_owned()
        } else if let Some(file) = last.strip_prefix("--query_file=") {
            self.expressions
                .borrow_mut()
                .push(fs::read_to_string(file)?);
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
    bin: PinnedVar,
    scan: ChildStatus,
    calls: RefCell<Vec<Vec<String>>>,
    read: RefCell<Vec<(String, String)>>,
}

impl Runner for Trivy {
    fn pinned_tool(&self, var: &str) -> PinnedVar {
        assert_eq!(var, "DX_TRIVY_BIN");
        self.bin.clone()
    }

    fn run(&self, argv: &[String], cwd: &Path, _env: &[(&str, &str)]) -> io::Result<ChildStatus> {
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
            let input = after("--input").ok_or_else(|| io::Error::other("no --input"))?;
            let image = cwd.join(&input);
            if image.is_dir() {
                if input.is_absolute() {
                    return Ok(ChildStatus::exited(1));
                }
                for (name, blob) in dx_tool_sys::tree::files(&image)? {
                    if fs::symlink_metadata(&blob)?.is_symlink() {
                        return Ok(ChildStatus::exited(1));
                    }
                    self.read
                        .borrow_mut()
                        .push((name, fs::read_to_string(blob)?));
                }
            }
            fs::write(report, r#"{"Results":[]}"#)?;
            return Ok(self.scan);
        }
        Ok(ChildStatus::exited(0))
    }
}

struct Audit {
    execroot: PathBuf,
    queries: ImageQueries,
    temp: dx_test_scratch::TempDir,
    trivy: Trivy,
}

impl Audit {
    fn new() -> Self {
        let temp = dx_test_scratch::tempdir("dx-audit-images-");
        fs::create_dir_all(temp.path().join("ws")).expect("workspace");
        fs::create_dir_all(temp.path().join("tmp")).expect("temp dir");
        let execroot = temp.path().join("execroot");
        Self {
            queries: ImageQueries {
                calls: RefCell::new(Vec::new()),
                execroot: execroot.clone(),
                expressions: RefCell::new(Vec::new()),
            },
            trivy: Trivy {
                bin: PinnedVar::Path(temp.path().join("trivy")),
                calls: RefCell::new(Vec::new()),
                read: RefCell::new(Vec::new()),
                scan: ChildStatus::exited(0),
            },
            execroot,
            temp,
        }
    }

    fn run(&self) -> ImagesResult {
        self.run_in(&["//..."], &[])
    }

    fn run_in(&self, scopes: &[&str], excludes: &[&str]) -> ImagesResult {
        let workspace = self.temp.path().join("ws");
        run_images(&ImagesInputs {
            advisory_base: Some("file:///dx-test-advisory-mirror-absent"),
            bazel: &QueryBazel {
                query_runner: &self.queries,
                startup: &[],
                workspace: &workspace,
            },
            bazel_options: &[],
            exceptions: &[],
            excludes: &strings(excludes),
            fail_on: Threshold::Error,
            nonce: 7,
            offline: false,
            pid: 1,
            policy: &load_security(None).expect("shipped base"),
            runner: &self.trivy,
            scopes: &strings(scopes),
            temp_dir: &self.temp.path().join("tmp"),
            workspace: &workspace,
        })
    }
}

#[test]
fn every_image_reuses_one_execution_root_and_one_trivy_database() {
    let audit = Audit::new();
    let result = audit.run();
    assert_eq!(result.incomplete, None);
    let infos = audit
        .queries
        .calls
        .borrow()
        .iter()
        .filter(|argv| argv.last().is_some_and(|arg| arg == "execution_root"))
        .count();
    assert_eq!(infos, 1);
    let calls = audit.trivy.calls.borrow();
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
            audit
                .execroot
                .join(format!("bazel-out/{name}.tar"))
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    assert_eq!(inputs, expected);
}

#[test]
fn trivy_reads_a_layout_whose_blobs_are_links_and_no_copy_is_left() {
    let audit = Audit::new();
    let blob = audit.execroot.join("base/blob");
    fs::create_dir_all(audit.execroot.join("base")).expect("base");
    fs::write(&blob, "layer").expect("blob");
    let blobs = audit.execroot.join("bazel-out/a_config.tar/blobs/sha256");
    fs::create_dir_all(&blobs).expect("layout");
    dx_testing::symlink(&blob, &blobs.join("0a"), &blob);
    assert_eq!(audit.run().incomplete, None);
    assert_eq!(
        *audit.trivy.read.borrow(),
        [("blobs/sha256/0a".to_owned(), "layer".to_owned())]
    );
    let left = fs::read_dir(audit.temp.path().join("tmp")).expect("temp dir");
    assert_eq!(left.count(), 0);
}

#[test]
fn trivy_is_asked_for_under_the_name_the_workspace_gives_rules_dx() {
    let mut audit = Audit::new();
    audit.trivy.bin = PinnedVar::Unset;
    let module = "bazel_dep(name = \"rules_dx\", version = \"1.0.0\", repo_name = \"dx\")\n";
    fs::write(audit.temp.path().join("ws/MODULE.bazel"), module).expect("module");
    drop(audit.run());
    let want = dx_families::TRIVY.replace("@rules_dx//", "@dx//");
    let calls = audit.queries.calls.borrow();
    assert!(
        calls.iter().any(|argv| argv.contains(&want)),
        "{want}: {calls:?}"
    );
}

#[test]
fn an_excluded_image_is_scanned_when_a_scope_names_it_and_named_when_none_does() {
    let images = |labels: &[&str]| -> Vec<String> {
        labels
            .iter()
            .map(|label| format!("image {label}: 0 critical, 0 high, 0 medium, 0 low, 0 unscored"))
            .collect()
    };
    let both = ["//app:a", "//app:b"];
    for (scopes, excludes, scanned, left_out) in [
        (&["//..."][..], &["//app/..."][..], &[][..], &both[..]),
        (&["//..."], &["//other/..."], &both, &[]),
        (&["//app/..."], &["//app/..."], &both, &[]),
        (
            &["//...", "//app:a"],
            &["//app/..."],
            &["//app:a"],
            &["//app:b"],
        ),
        (
            &["//app:b_config"],
            &["//app/..."],
            &["//app:b"],
            &["//app:a"],
        ),
    ] {
        let result = Audit::new().run_in(scopes, excludes);
        assert_eq!(result.incomplete, None, "{scopes:?}");
        assert_eq!(result.rows, images(scanned), "{scopes:?}");
        assert_eq!(result.excluded, strings(left_out), "{scopes:?}");
    }
}

#[test]
fn a_deploy_target_is_followed_to_its_image_and_a_folder_is_not() {
    for (scopes, expected) in [
        (
            &["//app/..."][..],
            r#"kind("_oci_config", set("//app/..."))"#,
        ),
        (
            &["//app:a", "//lib/..."],
            r#"kind("_oci_config", set("//app:a" "//lib/...") + labels(config, set("//app:a")))"#,
        ),
    ] {
        let audit = Audit::new();
        assert_eq!(audit.run_in(scopes, &[]).incomplete, None, "{scopes:?}");
        assert_eq!(*audit.queries.expressions.borrow(), [expected]);
    }
}

#[test]
fn a_failed_scan_says_how_trivy_ended() {
    for (scan, said) in [
        (ChildStatus::exited(2), "trivy failed with exit 2"),
        (
            ChildStatus::signalled(Some(9)),
            "trivy was killed by signal 9",
        ),
    ] {
        let mut audit = Audit::new();
        audit.trivy.scan = scan;
        let incomplete = audit.run().incomplete.expect("the scan failed");
        assert_eq!(
            incomplete.message(),
            format!("failed to scan image //app:a: {said}")
        );
    }
}
