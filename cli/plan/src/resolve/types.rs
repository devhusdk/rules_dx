use std::io;
use std::path::{Path, PathBuf};

use dx_process::Scope;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QueryResult {
    pub code: Option<i32>,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
}

pub trait QueryRunner {
    fn run_query(&self, argv: &[String], cwd: &Path) -> io::Result<QueryResult>;

    fn run_info(&self, argv: &[String], cwd: &Path) -> io::Result<QueryResult> {
        self.run_query(argv, cwd)
    }

    fn free_disk_bytes(&self, _path: &Path) -> Option<u64> {
        None
    }

    fn fetch_registry_file(&self, _url: &str) -> Option<Vec<u8>> {
        None
    }
}

// LCOV_EXCL_START - reason: test guard, issue: 1055
#[cfg(test)]
pub struct NeverQuery;

#[cfg(test)]
impl QueryRunner for NeverQuery {
    #[expect(
        clippy::panic_in_result_fn,
        reason = "any query in a resolve test is a bug"
    )]
    fn run_query(&self, _argv: &[String], _cwd: &Path) -> io::Result<QueryResult> {
        panic!("resolve tests must not run queries");
    }
}
// LCOV_EXCL_STOP - reason: end test guard, issue: 1055

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedScope {
    pub scope: Scope,
    pub targets: Vec<String>,
    pub excluded: Vec<String>,
    pub kept: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ResolveError {
    #[error("empty scope: pass a label, pattern, file, or directory")]
    EmptyScope,
    #[error(
        "unsupported scope {scope:?}: package-relative labels resolve against the current directory; spell the workspace label starting with //"
    )]
    RelativeLabel { scope: String },
    #[error(
        "unsupported scope {scope:?}: workflow commands accept main-workspace labels, patterns, files, and directories only"
    )]
    ExternalScope { scope: String },
    #[error("unsupported scope {scope:?}: pass a workspace-relative path without .. escapes")]
    OutsideWorkspace { scope: String },
    #[error("unknown path {scope:?}: no such file or directory under the workspace")]
    PathNotFound { scope: String },
    #[error(
        "no targets found for {scope:?}: no BUILD file exists under that package path{hint}",
        hint = did_you_mean(suggestions),
    )]
    NoTargets {
        scope: String,
        suggestions: Vec<String>,
    },
    #[error("unsupported path {scope:?}: scope paths must be regular files or directories")]
    NotFileOrDir { scope: String },
    #[error(
        "not a package {scope:?}: no enclosing Bazel package holds the file; add a BUILD file for its directory or pass an explicit target label"
    )]
    NotAPackage { scope: String },
    #[error(
        "unsupported path {scope:?}: filenames with control characters cannot resolve through Bazel query"
    )]
    UnsupportedName { scope: String },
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
        "no test depends on {owners}: pass an explicit test label or pattern such as //pkg/...",
        owners = owners.join(" ")
    )]
    NoTests { owners: Vec<String> },
    #[error(
        "no executable target owns {scopes}: add an executable rule owning the file or pass an explicit runnable label",
        scopes = scopes.join(" ")
    )]
    NoRunnable { scopes: Vec<String> },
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
    #[error(
        "dx deploy needs exactly one label, got {count}: pass a deploy label such as //deploy:production"
    )]
    DeployCount { count: usize },
    #[error(
        "unsupported deploy scope {scope:?}: pass exactly one deploy label such as //deploy:production (patterns like //..., files, and directories are not deployable)"
    )]
    DeployScope { scope: String },
    #[error(
        "not_deployable {label}: target provides no DeployInfo and is not executable; pass a deployment target or an executable"
    )]
    NotDeployable { label: String },
    #[error("invalid dx.toml: {message}")]
    Config { message: String },
    #[error(
        "every target in {scopes} is excluded by dx.toml [scope] exclude: name a label explicitly to run it anyway",
        scopes = scopes.join(" ")
    )]
    AllExcluded { scopes: Vec<String> },
    #[error("query {label} failed: {failure}")]
    QueryFailed {
        label: String,
        failure: QueryFailure,
    },
}

impl From<ResolveError> for dx_error::DxError {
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

const EXCERPT_LINES: usize = 20;
const EXCERPT_BYTES: usize = 4096;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum QueryFailure {
    #[error("{detail}")]
    Prepare { detail: String },
    #[error("could not launch Bazel: {detail}")]
    Launch { detail: String },
    #[error("{}", exit_text(*.status, .excerpt.as_ref()))]
    Exit {
        status: Option<i32>,
        excerpt: Option<dx_output::Excerpt>,
    },
    #[error("{}", crate::disk::full_message(*.status, .path, *.free))]
    DiskFull {
        status: i32,
        path: PathBuf,
        free: u64,
        excerpt: Option<dx_output::Excerpt>,
    },
    #[error("{detail}")]
    Output { detail: String },
}

fn exit_text(status: Option<i32>, excerpt: Option<&dx_output::Excerpt>) -> String {
    let head = match status {
        Some(code) => format!("Bazel exited {code}"),
        None => "Bazel terminated by signal".to_owned(),
    };
    match excerpt {
        Some(_) => head,
        None => format!("{head}; cause unknown: Bazel printed no diagnostic"),
    }
}

impl QueryFailure {
    fn exited(result: &QueryResult) -> Self {
        QueryFailure::Exit {
            status: result.code,
            excerpt: dx_output::diagnostic_excerpt(&result.stderr, EXCERPT_LINES, EXCERPT_BYTES),
        }
    }

    #[must_use]
    pub fn launch(error: &io::Error) -> Self {
        let mut detail = error.to_string();
        if error.kind() == io::ErrorKind::NotFound {
            detail.push_str(
                "; run dx through tools/dx, which fetches a pinned Bazelisk, then run dx status",
            );
        }
        QueryFailure::Launch { detail }
    }
}

fn did_you_mean(suggestions: &[String]) -> String {
    if suggestions.is_empty() {
        String::new()
    } else {
        format!("; did you mean {}?", suggestions.join(", "))
    }
}

#[cfg(test)]
impl QueryFailure {
    pub(in crate) fn exit_for_test(status: i32, excerpt: &str) -> Self {
        QueryFailure::Exit {
            status: Some(status),
            excerpt: Some(dx_output::Excerpt {
                text: excerpt.to_owned(),
                truncated: false,
            }),
        }
    }
}

impl ResolveError {
    #[must_use]
    pub fn query(label: &str, failure: QueryFailure) -> Self {
        ResolveError::QueryFailed {
            label: label.to_owned(),
            failure,
        }
    }

    fn classify(
        runner: &dyn QueryRunner,
        argv: &[String],
        cwd: &Path,
        result: &QueryResult,
    ) -> QueryFailure {
        let failure = QueryFailure::exited(result);
        let (Some(status), QueryFailure::Exit { excerpt, .. }) = (result.code, &failure) else {
            return failure;
        };
        if status != crate::disk::BAZEL_LOCAL_ENVIRONMENT_EXIT {
            return failure;
        }
        match crate::disk::shortage(&|path| runner.free_disk_bytes(path), cwd, argv) {
            Some((path, free)) => QueryFailure::DiskFull {
                status,
                path,
                free,
                excerpt: excerpt.clone(),
            },
            None => failure,
        }
    }

    pub fn run(
        runner: &dyn QueryRunner,
        argv: &[String],
        cwd: &Path,
        label: &str,
    ) -> Result<QueryResult, ResolveError> {
        let result = runner
            .run_query(argv, cwd)
            .map_err(|error| ResolveError::query(label, QueryFailure::launch(&error)))?;
        if result.code != Some(0) {
            return Err(ResolveError::query(
                label,
                Self::classify(runner, argv, cwd, &result),
            ));
        }
        Ok(result)
    }

    pub(in crate) fn run_partial(
        runner: &dyn QueryRunner,
        argv: &[String],
        cwd: &Path,
        label: &str,
    ) -> Result<QueryResult, ResolveError> {
        let result = runner
            .run_query(argv, cwd)
            .map_err(|error| ResolveError::query(label, QueryFailure::launch(&error)))?;
        if !matches!(result.code, Some(0 | KEEP_GOING_PARTIAL)) {
            return Err(ResolveError::query(
                label,
                Self::classify(runner, argv, cwd, &result),
            ));
        }
        Ok(result)
    }
}

const KEEP_GOING_PARTIAL: i32 = 3;

fn list_with_more(candidates: &[String], total: usize) -> String {
    let mut text = candidates.join(", ");
    if total > candidates.len() {
        text.push_str(&format!(", and {} more", total - candidates.len()));
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::cell::RefCell;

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
            "no such file; run dx through tools/dx, which fetches a pinned Bazelisk, then run dx status"
        );
        let denied = io::Error::new(io::ErrorKind::PermissionDenied, "denied");
        let QueryFailure::Launch { detail } = QueryFailure::launch(&denied) else {
            panic!("launch failure");
        };
        assert_eq!(detail, "denied");
    }

    struct Disk {
        code: i32,
        free: Option<u64>,
        probed: RefCell<Vec<PathBuf>>,
    }

    impl QueryRunner for Disk {
        fn run_query(&self, _argv: &[String], _cwd: &Path) -> io::Result<QueryResult> {
            Ok(QueryResult {
                code: Some(self.code),
                stdout: Vec::new(),
                stderr: b"ERROR: boom\n".to_vec(),
            })
        }

        fn free_disk_bytes(&self, path: &Path) -> Option<u64> {
            self.probed.borrow_mut().push(path.to_path_buf());
            self.free
        }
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
        let (result, probed) = run(36, Some(1 << 20));
        assert!(probed.contains(&PathBuf::from("/ob")), "{probed:?}");
        let QueryFailure::DiskFull { status, free, .. } = failure(result) else {
            panic!("expected DiskFull");
        };
        assert_eq!((status, free), (36, 1 << 20));
    }

    #[test]
    fn exit_36_with_free_space_or_no_reading_stays_an_exit() {
        for free in [Some(100 << 30), None] {
            let (result, _) = run(36, free);
            assert!(matches!(failure(result), QueryFailure::Exit { .. }));
        }
    }

    #[test]
    fn other_exits_never_probe_the_disk() {
        let (result, probed) = run(7, Some(1 << 20));
        assert!(probed.is_empty(), "{probed:?}");
        assert!(matches!(failure(result), QueryFailure::Exit { .. }));
    }
}
use std::io;
use std::path::{Path, PathBuf};

use crate::disk;
use crate::disk::BAZEL_LOCAL_ENVIRONMENT_EXIT;
use dx_process::Scope;

const EXCERPT_LINES: usize = 20;
const EXCERPT_BYTES: usize = 4096;

const KEEP_GOING_PARTIAL: i32 = 3;

/// Query result.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QueryResult {
    /// Code.
    pub code: Option<i32>,
    /// Stderr.
    pub stderr: Vec<u8>,
    /// Stdout.
    pub stdout: Vec<u8>,
}

/// Query runner.
pub trait QueryRunner {
    /// Fetch registry file.
    #[inline]
    fn fetch_registry_file(&self, _url: &str) -> Option<Vec<u8>> {
        None
    }

    /// Free disk bytes.
    #[inline]
    fn free_disk_bytes(&self, _path: &Path) -> Option<u64> {
        None
    }

    /// Run info.
    #[inline]
    ///
    /// # Errors
    ///
    /// Returns an error when the operation fails.
    fn run_info(&self, argv: &[String], cwd: &Path) -> io::Result<QueryResult> {
        self.run_query(argv, cwd)
    }
    /// Run query.
    ///
    /// # Errors
    ///
    /// Returns an error when the operation fails.
    fn run_query(&self, argv: &[String], cwd: &Path) -> io::Result<QueryResult>;
}

// LCOV_EXCL_START - reason: test guard, issue: 1055
/// Never query.
#[cfg(test)]
pub struct NeverQuery;

#[cfg(test)]
impl QueryRunner for NeverQuery {
    #[expect(
        clippy::panic_in_result_fn,
        reason = "any query in a resolve test is a bug"
    )]
    #[inline]
    fn run_query(&self, _argv: &[String], _cwd: &Path) -> io::Result<QueryResult> {
        panic!("resolve tests must not run queries");
    }
}
// LCOV_EXCL_STOP - reason: end test guard, issue: 1055

/// Resolved scope.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedScope {
    /// Excluded.
    pub excluded: Vec<String>,
    /// Kept.
    pub kept: Vec<String>,
    /// Scope.
    pub scope: Scope,
    /// Targets.
    pub targets: Vec<String>,
}

/// Resolve error.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ResolveError {
    #[error(
        "multiple executable targets own the scope ({candidates}): pass one explicit runnable label",
        candidates = candidates.join(" ")
    )]
    /// Ambiguous runnable.
    AmbiguousRunnable {
        /// Candidates.
        candidates: Vec<String>,
    },
    /// Choose runnable.
    #[error("pass one of: {list}", list = list_with_more(candidates, *total))]
    ChooseRunnable {
        /// Candidates.
        candidates: Vec<String>,
        /// Total.
        total: usize,
    },
    /// Config.
    #[error("invalid dx.toml: {message}")]
    Config {
        /// Message.
        message: String,
    },
    #[error(
        "dx deploy needs exactly one label, got {count}: pass a deploy label such as //deploy:production"
    )]
    /// Deploy count.
    DeployCount {
        /// Count.
        count: usize,
    },
    #[error(
        "unsupported deploy scope {scope:?}: pass exactly one deploy label such as //deploy:production (patterns like //..., files, and directories are not deployable)"
    )]
    /// Deploy scope.
    DeployScope {
        /// Scope.
        scope: String,
    },
    /// Empty scope.
    #[error("empty scope: pass a label, pattern, file, or directory")]
    EmptyScope,
    #[error(
        "unsupported scope {scope:?}: workflow commands accept main-workspace labels, patterns, files, and directories only"
    )]
    /// External scope.
    ExternalScope {
        /// Scope.
        scope: String,
    },
    #[error(
        "no Bazel target owns {files}: add the files to a target srcs list or pass explicit target labels (queried as {labels})",
        files = files.join(" "),
        labels = labels.join(" ")
    )]
    /// No owner.
    NoOwner {
        /// Files.
        files: Vec<String>,
        /// Labels.
        labels: Vec<String>,
    },
    #[error(
        "no executable target owns {scopes}: add an executable rule owning the file or pass an explicit runnable label",
        scopes = scopes.join(" ")
    )]
    /// No runnable.
    NoRunnable {
        /// Scopes.
        scopes: Vec<String>,
    },
    #[error(
        "no targets found for {scope:?}: no BUILD file exists under that package path{hint}",
        hint = did_you_mean(suggestions),
    )]
    /// No targets.
    NoTargets {
        /// Scope.
        scope: String,
        /// Suggestions.
        suggestions: Vec<String>,
    },
    #[error(
        "no test depends on {owners}: pass an explicit test label or pattern such as //pkg/...",
        owners = owners.join(" ")
    )]
    /// No tests.
    NoTests {
        /// Owners.
        owners: Vec<String>,
    },
    #[error(
        "not a package {scope:?}: no enclosing Bazel package holds the file; add a BUILD file for its directory or pass an explicit target label"
    )]
    /// Not apackage.
    NotAPackage {
        /// Scope.
        scope: String,
    },
    #[error(
        "not_deployable {label}: target provides no DeployInfo and is not executable; pass a deployment target or an executable"
    )]
    /// Not deployable.
    NotDeployable {
        /// Label.
        label: String,
    },
    /// Not file or dir.
    #[error("unsupported path {scope:?}: scope paths must be regular files or directories")]
    NotFileOrDir {
        /// Scope.
        scope: String,
    },
    /// Outside workspace.
    #[error("unsupported scope {scope:?}: pass a workspace-relative path without .. escapes")]
    OutsideWorkspace {
        /// Scope.
        scope: String,
    },
    /// Path not found.
    #[error("unknown path {scope:?}: no such file or directory under the workspace")]
    PathNotFound {
        /// Scope.
        scope: String,
    },
    /// Query failed.
    #[error("query {label} failed: {failure}")]
    QueryFailed {
        /// Label.
        label: String,
        /// Failure.
        failure: QueryFailure,
    },
    #[error(
        "unsupported scope {scope:?}: package-relative labels resolve against the current directory; spell the workspace label starting with //"
    )]
    /// Relative label.
    RelativeLabel {
        /// Scope.
        scope: String,
    },
    #[error(
        "unsupported path {scope:?}: filenames with control characters cannot resolve through Bazel query"
    )]
    /// Unsupported name.
    UnsupportedName {
        /// Scope.
        scope: String,
    },
    #[error(
        "every target in {scopes} is excluded by dx.toml [scope] exclude: name a label explicitly to run it anyway",
        scopes = scopes.join(" ")
    )]
    /// All excluded.
    AllExcluded {
        /// Scopes.
        scopes: Vec<String>,
    },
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

/// Query failure.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum QueryFailure {
    /// Disk full.
    #[error("{}", disk::full_message(*.status, .path, *.free))]
    DiskFull {
        /// Status.
        status: i32,
        /// Path.
        path: PathBuf,
        /// Free.
        free: u64,
        /// Excerpt.
        excerpt: Option<dx_output::Excerpt>,
    },
    /// Exit.
    #[error("{}", exit_text(*.status, .excerpt.as_ref()))]
    Exit {
        /// Status.
        status: Option<i32>,
        /// Excerpt.
        excerpt: Option<dx_output::Excerpt>,
    },
    /// Launch.
    #[error("could not launch Bazel: {detail}")]
    Launch {
        /// Detail.
        detail: String,
    },
    /// Output.
    #[error("{detail}")]
    Output {
        /// Detail.
        detail: String,
    },
    /// Prepare.
    #[error("{detail}")]
    Prepare {
        /// Detail.
        detail: String,
    },
}

impl QueryFailure {
    fn exited(result: &QueryResult) -> Self {
        Self::Exit {
            status: result.code,
            excerpt: dx_output::diagnostic_excerpt(&result.stderr, EXCERPT_LINES, EXCERPT_BYTES),
        }
    }

    /// Launch.
    #[must_use]
    #[inline]
    pub fn launch(error: &io::Error) -> Self {
        let mut detail = error.to_string();
        if error.kind() == io::ErrorKind::NotFound {
            detail.push_str(
                "; run dx through tools/dx, which fetches a pinned Bazelisk, then run dx status",
            );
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
        let (
            Some(status),
            &QueryFailure::Exit {
                ref excerpt,
                status: ref _status,
            },
        ) = (result.code, &failure)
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
    /// Query.
    #[must_use]
    #[inline]
    pub fn query(label: &str, failure: QueryFailure) -> Self {
        Self::QueryFailed {
            label: label.to_owned(),
            failure,
        }
    }

    /// Run.
    #[inline]
    ///
    /// # Errors
    ///
    /// Returns an error when the operation fails.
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
        text.push_str(&format!(
            ", and {} more",
            total.saturating_sub(candidates.len())
        ));
    }
    text
}
