#[cfg(test)]
mod tests {
    use super::*;
    use core::cell::RefCell;

    struct Disk {
        code: i32,
        free: Option<u64>,
        probed: RefCell<Vec<PathBuf>>,
    }

    impl QueryRunner for Disk {
        fn free_disk_bytes(&self, path: &Path) -> Option<u64> {
            self.probed.borrow_mut().push(path.to_path_buf());
            self.free
        }
        fn run_query(&self, _argv: &[String], _cwd: &Path) -> io::Result<QueryResult> {
            Ok(QueryResult {
                code: Some(self.code),
                stdout: Vec::new(),
                stderr: b"ERROR: boom\n".to_vec(),
            })
        }
    }

    #[test]
    fn resolve_errors_map_to_dx_error_kinds() {
        use dx_error::{DxError, ErrorKind};
        let kind = |error: ResolveError| DxError::from(error).kind();
        assert_eq!(kind(ResolveError::EmptyScope), ErrorKind::Usage);
        assert_eq!(
            kind(ResolveError::NoTests { owners: vec![] }),
            ErrorKind::Failure
        );
        let query = |failure| ResolveError::QueryFailed {
            label: "x".to_owned(),
            failure,
        };
        assert_eq!(
            kind(query(QueryFailure::Prepare {
                detail: String::new()
            })),
            ErrorKind::Usage
        );
        assert_eq!(
            kind(query(QueryFailure::Launch {
                detail: String::new()
            })),
            ErrorKind::Infra
        );
    }

    #[test]
    fn launch_failure_says_how_to_install_a_missing_bazel() {
        let missing = io::Error::new(io::ErrorKind::NotFound, "no such file");
        let QueryFailure::Launch { detail } = QueryFailure::launch(&missing) else {
            panic!("launch failure");
        };
        assert_eq!(
            detail,
            "no such file; install Bazelisk as `bazel`, then run dx status"
        );
        let denied = io::Error::new(io::ErrorKind::PermissionDenied, "denied");
        let QueryFailure::Launch {
            detail: denied_detail,
        } = QueryFailure::launch(&denied)
        else {
            panic!("launch failure");
        };
        assert_eq!(denied_detail, "denied");
    }

    fn run(code: i32, free: Option<u64>) -> (Result<QueryResult, ResolveError>, Vec<PathBuf>) {
        let runner = Disk {
            code,
            free,
            probed: RefCell::new(Vec::new()),
        };
        let argv = vec!["--output_base=/ob".to_owned(), "query".to_owned()];
        let result = ResolveError::run(&runner, &argv, Path::new("/ws"), "q");
        (result, runner.probed.into_inner())
    }

    fn failure(result: Result<QueryResult, ResolveError>) -> QueryFailure {
        match result.expect_err("failed") {
            ResolveError::QueryFailed { failure, .. } => failure,
            other @ (ResolveError::EmptyScope
            | ResolveError::RelativeLabel { .. }
            | ResolveError::ExternalScope { .. }
            | ResolveError::OutsideWorkspace { .. }
            | ResolveError::PathNotFound { .. }
            | ResolveError::NoTargets { .. }
            | ResolveError::NotFileOrDir { .. }
            | ResolveError::NotAPackage { .. }
            | ResolveError::UnsupportedName { .. }
            | ResolveError::NoOwner { .. }
            | ResolveError::NoTests { .. }
            | ResolveError::NoRunnable { .. }
            | ResolveError::AmbiguousRunnable { .. }
            | ResolveError::ChooseRunnable { .. }
            | ResolveError::DeployCount { .. }
            | ResolveError::DeployScope { .. }
            | ResolveError::NotDeployable { .. }
            | ResolveError::Config { .. }
            | ResolveError::AllExcluded { .. }) => panic!("{other}"),
        }
    }

    #[test]
    fn exit_36_with_a_nearly_full_disk_is_disk_full() {
        let (result, probed) = run(36, Some(1 << 20i32));
        assert!(probed.contains(&PathBuf::from("/ob")), "{probed:?}");
        let QueryFailure::DiskFull {
            status,
            free,
            path: _path,
            excerpt: _excerpt,
        } = failure(result)
        else {
            panic!("expected DiskFull");
        };
        assert_eq!((status, free), (36i32, 1 << 20i32));
    }

    #[test]
    fn exit_36_with_free_space_or_no_reading_stays_an_exit() {
        for free in [Some(100 << 30i32), None] {
            let (result, _) = run(36, free);
            assert!(matches!(
                failure(result),
                QueryFailure::Exit {
                    status: _status,
                    excerpt: _excerpt
                }
            ));
        }
    }

    #[test]
    fn other_exits_never_probe_the_disk() {
        let (result, probed) = run(7, Some(1 << 20i32));
        assert!(probed.is_empty(), "{probed:?}");
        assert!(matches!(
            failure(result),
            QueryFailure::Exit {
                status: _status,
                excerpt: _excerpt
            }
        ));
    }
}
use alloc::collections::{BTreeMap, BTreeSet};
use alloc::rc::Rc;
use core::fmt::Write as _;
use std::io;
use std::path::{Path, PathBuf};

use super::WatchMemo;
use super::client_env::ClientEnv;
use crate::disk;
use crate::disk::BAZEL_LOCAL_ENVIRONMENT_EXIT;
use dx_process::Scope;

const EXCERPT_LINES: usize = 20;
const EXCERPT_BYTES: usize = 4096;

pub(crate) const KEEP_GOING_PARTIAL: i32 = 3;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QueryResult {
    pub code: Option<i32>,
    pub stderr: Vec<u8>,
    pub stdout: Vec<u8>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SeedRepos {
    pub changed: BTreeSet<String>,
    pub mapping: BTreeMap<String, String>,
}

pub type GraphLoader = Box<dyn FnOnce() -> Option<Vec<u8>>>;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServedGraph {
    pub body: Rc<[u8]>,
    pub unchanged: bool,
}

pub trait QueryRunner {
    #[inline]
    fn bazel_runs(&self) -> usize {
        0
    }

    #[inline]
    fn fetch_registry_file(&self, _url: &str) -> Option<Vec<u8>> {
        None
    }

    #[inline]
    fn free_disk_bytes(&self, _path: &Path) -> Option<u64> {
        None
    }

    #[inline]
    fn build_options(&self) -> &[String] {
        &[]
    }

    #[inline]
    fn run_info(&self, argv: &[String], cwd: &Path) -> io::Result<QueryResult> {
        self.run_query(argv, cwd)
    }
    fn run_query(&self, argv: &[String], cwd: &Path) -> io::Result<QueryResult>;

    #[inline]
    fn effective_options(&self, _argv: &[String], _cwd: &Path) -> Option<dx_bep::ParsedOptions> {
        None
    }

    #[inline]
    fn run_query_added(
        &self,
        argv: &[String],
        cwd: &Path,
    ) -> io::Result<(QueryResult, Option<String>)> {
        self.run_query(argv, cwd).map(|result| (result, None))
    }

    #[inline]
    fn offer_graph(&self, _graph: GraphLoader, _repos: Option<SeedRepos>) {}

    #[inline]
    fn graph_timing(&self) -> Option<super::rule_graph::GraphTiming> {
        None
    }

    #[inline]
    fn served_graph(&self) -> Option<ServedGraph> {
        None
    }

    #[inline]
    fn watch_memo(&self) -> Option<&WatchMemo> {
        None
    }

    #[inline]
    fn client_env(&self) -> ClientEnv {
        ClientEnv::host()
    }

    #[inline]
    fn kept_graph_repos(&self, _argv: &[String], _cwd: &Path) -> Option<BTreeSet<String>> {
        None
    }
}

// LCOV_EXCL_START - reason: test guard, issue: 1055
#[cfg(test)]
#[derive(Clone, Copy, Debug)]
pub struct NeverQuery;

#[cfg(test)]
impl QueryRunner for NeverQuery {
    #[inline]
    fn run_query(&self, _argv: &[String], _cwd: &Path) -> io::Result<QueryResult> {
        Err(io::Error::other("resolve tests must not run queries"))
    }
}
// LCOV_EXCL_STOP - reason: end test guard, issue: 1055

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedScope {
    pub excluded: Vec<String>,
    pub kept: Vec<String>,
    pub scope: Scope,
    pub targets: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ResolveError {
    #[error(
        "every target in {scopes} is excluded by dx.toml [scope] exclude: name a label explicitly to run it anyway",
        scopes = scopes.join(" ")
    )]
    AllExcluded { scopes: Vec<String> },
    #[error(
        "multiple executable targets own the scope ({candidates}): pass one explicit runnable label",
        candidates = candidates.join(" ")
    )]
    AmbiguousRunnable { candidates: Vec<String> },
    #[error("pass one of: {list}", list = list_with_more(candidates, *total))]
    ChooseRunnable {
        candidates: Vec<String>,
        total: usize,
    },
    #[error("invalid dx.toml: {message}")]
    Config { message: String },
    #[error(
        "dx deploy needs exactly one label, got {count}: pass a deploy label such as //deploy:production"
    )]
    DeployCount { count: usize },
    #[error(
        "unsupported deploy scope {scope:?}: pass exactly one deploy label such as //deploy:production (patterns like //..., files, and directories are not deployable)"
    )]
    DeployScope { scope: String },
    #[error("empty scope: pass a label, pattern, file, or directory")]
    EmptyScope,
    #[error(
        "unsupported scope {scope:?}: workflow commands accept main-workspace labels, patterns, files, and directories only"
    )]
    ExternalScope { scope: String },
    #[error(
        "no Bazel target owns {files}: add the files to a target srcs list or pass explicit target labels (queried as {labels})",
        files = files.join(" "),
        labels = labels.join(" ")
    )]
    NoOwner {
        files: Vec<String>,
        labels: Vec<String>,
    },
    #[error(
        "no executable target owns {scopes}: add an executable rule owning the file or pass an explicit runnable label",
        scopes = scopes.join(" ")
    )]
    NoRunnable { scopes: Vec<String> },
    #[error(
        "no targets found for {scope:?}: no BUILD file exists under that package path{hint}",
        hint = did_you_mean(suggestions),
    )]
    NoTargets {
        scope: String,
        suggestions: Vec<String>,
    },
    #[error(
        "no test depends on {owners}: pass an explicit test label or pattern such as //pkg/...",
        owners = owners.join(" ")
    )]
    NoTests { owners: Vec<String> },
    #[error(
        "not a package {scope:?}: no enclosing Bazel package holds the file; add a BUILD file for its directory or pass an explicit target label"
    )]
    NotAPackage { scope: String },
    #[error(
        "not_deployable {label}: target provides no DeployInfo and is not executable; pass a deployment target or an executable"
    )]
    NotDeployable { label: String },
    #[error("unsupported path {scope:?}: scope paths must be regular files or directories")]
    NotFileOrDir { scope: String },
    #[error("unsupported scope {scope:?}: pass a workspace-relative path without .. escapes")]
    OutsideWorkspace { scope: String },
    #[error("unknown path {scope:?}: no such file or directory under the workspace")]
    PathNotFound { scope: String },
    #[error("query {label} failed: {failure}")]
    QueryFailed {
        label: String,
        failure: QueryFailure,
    },
    #[error(
        "unsupported scope {scope:?}: package-relative labels resolve against the current directory; spell the workspace label starting with //"
    )]
    RelativeLabel { scope: String },
    #[error(
        "unsupported path {scope:?}: filenames with control characters cannot resolve through Bazel query"
    )]
    UnsupportedName { scope: String },
}

impl From<ResolveError> for dx_error::DxError {
    #[inline]
    fn from(error: ResolveError) -> Self {
        let message = error.to_string();
        match error {
            ResolveError::EmptyScope
            | ResolveError::RelativeLabel { .. }
            | ResolveError::ExternalScope { .. }
            | ResolveError::OutsideWorkspace { .. }
            | ResolveError::PathNotFound { .. }
            | ResolveError::NoTargets { .. }
            | ResolveError::NotFileOrDir { .. }
            | ResolveError::NotAPackage { .. }
            | ResolveError::UnsupportedName { .. }
            | ResolveError::DeployCount { .. }
            | ResolveError::DeployScope { .. }
            | ResolveError::QueryFailed {
                failure: QueryFailure::Prepare { .. },
                ..
            } => Self::usage(message),
            ResolveError::NoOwner { .. }
            | ResolveError::NoTests { .. }
            | ResolveError::NoRunnable { .. }
            | ResolveError::AmbiguousRunnable { .. }
            | ResolveError::ChooseRunnable { .. }
            | ResolveError::NotDeployable { .. }
            | ResolveError::Config { .. }
            | ResolveError::AllExcluded { .. } => Self::failure(message),
            ResolveError::QueryFailed { .. } => Self::infra(message),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum QueryFailure {
    #[error("{}", disk::full_message(*.status, .path, *.free))]
    DiskFull {
        status: i32,
        path: PathBuf,
        free: u64,
        excerpt: Option<dx_output::Excerpt>,
    },
    #[error("{}", exit_text(*.status, .excerpt.as_ref()))]
    Exit {
        status: Option<i32>,
        excerpt: Option<dx_output::Excerpt>,
    },
    #[error("could not launch Bazel: {detail}")]
    Launch { detail: String },
    #[error("{detail}")]
    Output { detail: String },
    #[error("{detail}")]
    Prepare { detail: String },
}

impl QueryFailure {
    pub(crate) fn exited(result: &QueryResult) -> Self {
        Self::Exit {
            status: result.code,
            excerpt: dx_output::diagnostic_excerpt(&result.stderr, EXCERPT_LINES, EXCERPT_BYTES),
        }
    }

    #[must_use]
    #[inline]
    pub fn launch(error: &io::Error) -> Self {
        let mut detail = error.to_string();
        if error.kind() == io::ErrorKind::NotFound {
            detail.push_str("; install Bazelisk as `bazel`, then run dx status");
        }
        Self::Launch { detail }
    }
}

#[cfg(test)]
impl QueryFailure {
    pub(crate) fn exit_for_test(status: i32, excerpt: &str) -> Self {
        Self::Exit {
            status: Some(status),
            excerpt: Some(dx_output::Excerpt {
                text: excerpt.to_owned(),
                truncated: false,
            }),
        }
    }
}

impl ResolveError {
    fn classify(
        runner: &dyn QueryRunner,
        argv: &[String],
        cwd: &Path,
        result: &QueryResult,
    ) -> QueryFailure {
        let failure = QueryFailure::exited(result);
        let Some(status) = result.code else {
            return failure;
        };
        let QueryFailure::Exit {
            ref excerpt,
            status: ref _status,
        } = failure
        else {
            return failure;
        };
        if status != BAZEL_LOCAL_ENVIRONMENT_EXIT {
            return failure;
        }
        match disk::shortage(&|path| runner.free_disk_bytes(path), cwd, argv) {
            Some((path, free)) => QueryFailure::DiskFull {
                status,
                path,
                free,
                excerpt: excerpt.clone(),
            },
            None => failure,
        }
    }
    #[must_use]
    #[inline]
    pub fn query(label: &str, failure: QueryFailure) -> Self {
        Self::QueryFailed {
            label: label.to_owned(),
            failure,
        }
    }

    #[inline]
    pub fn run(
        runner: &dyn QueryRunner,
        argv: &[String],
        cwd: &Path,
        label: &str,
    ) -> Result<QueryResult, Self> {
        let result = runner
            .run_query(argv, cwd)
            .map_err(|error| Self::query(label, QueryFailure::launch(&error)))?;
        if result.code != Some(0i32) {
            return Err(Self::query(
                label,
                Self::classify(runner, argv, cwd, &result),
            ));
        }
        Ok(result)
    }

    pub(crate) fn run_partial(
        runner: &dyn QueryRunner,
        argv: &[String],
        cwd: &Path,
        label: &str,
    ) -> Result<QueryResult, Self> {
        let result = runner
            .run_query(argv, cwd)
            .map_err(|error| Self::query(label, QueryFailure::launch(&error)))?;
        if !matches!(result.code, Some(0i32 | KEEP_GOING_PARTIAL)) {
            return Err(Self::query(
                label,
                Self::classify(runner, argv, cwd, &result),
            ));
        }
        Ok(result)
    }
}

fn exit_text(status: Option<i32>, excerpt: Option<&dx_output::Excerpt>) -> String {
    let head = status.map_or_else(
        || "Bazel terminated by signal".to_owned(),
        |code| format!("Bazel exited {code}"),
    );
    match excerpt {
        Some(_) => head,
        None => format!("{head}; cause unknown: Bazel printed no diagnostic"),
    }
}

fn did_you_mean(suggestions: &[String]) -> String {
    if suggestions.is_empty() {
        String::new()
    } else {
        format!("; did you mean {}?", suggestions.join(", "))
    }
}

fn list_with_more(candidates: &[String], total: usize) -> String {
    let mut text = candidates.join(", ");
    if total > candidates.len() {
        write!(
            text,
            ", and {} more",
            total.saturating_sub(candidates.len())
        )
        .unwrap_or_default();
    }
    text
}
