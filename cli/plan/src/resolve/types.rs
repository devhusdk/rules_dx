use std::io;
use std::path::{Path, PathBuf};

use crate::disk;
use crate::disk::BAZEL_LOCAL_ENVIRONMENT_EXIT;
use dx_process::Scope;

/// Query result.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QueryResult {
    /// Code.
    pub code: Option<i32>,
    /// Stdout.
    pub stdout: Vec<u8>,
    /// Stderr.
    pub stderr: Vec<u8>,
}

/// Query runner.
pub trait QueryRunner {
    /// Run query.
    ///
    /// # Errors
    ///
    /// Returns an error when the operation fails.
    fn run_query(&self, argv: &[String], cwd: &Path) -> io::Result<QueryResult>;

    /// Run info.
    #[inline]
    ///
    /// # Errors
    ///
    /// Returns an error when the operation fails.
    fn run_info(&self, argv: &[String], cwd: &Path) -> io::Result<QueryResult> {
        self.run_query(argv, cwd)
    }

    /// Free disk bytes.
    #[inline]
    fn free_disk_bytes(&self, _path: &Path) -> Option<u64> {
        None
    }

    /// Fetch registry file.
    #[inline]
    fn fetch_registry_file(&self, _url: &str) -> Option<Vec<u8>> {
        None
    }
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
    /// Scope.
    pub scope: Scope,
    /// Targets.
    pub targets: Vec<String>,
    /// Excluded.
    pub excluded: Vec<String>,
    /// Kept.
    pub kept: Vec<String>,
}

/// Resolve error.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ResolveError {
    /// Empty scope.
    #[error("empty scope: pass a label, pattern, file, or directory")]
    EmptyScope,
    #[error(
        "unsupported scope {scope:?}: package-relative labels resolve against the current directory; spell the workspace label starting with //"
    )]
    /// Relative label.
    RelativeLabel { scope: String },
    #[error(
        "unsupported scope {scope:?}: workflow commands accept main-workspace labels, patterns, files, and directories only"
    )]
    /// External scope.
    ExternalScope { scope: String },
    /// Outside workspace.
    #[error("unsupported scope {scope:?}: pass a workspace-relative path without .. escapes")]
    OutsideWorkspace { scope: String },
    /// Path not found.
    #[error("unknown path {scope:?}: no such file or directory under the workspace")]
    PathNotFound { scope: String },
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
    /// Not file or dir.
    #[error("unsupported path {scope:?}: scope paths must be regular files or directories")]
    NotFileOrDir { scope: String },
    #[error(
        "not a package {scope:?}: no enclosing Bazel package holds the file; add a BUILD file for its directory or pass an explicit target label"
    )]
    /// Not apackage.
    NotAPackage { scope: String },
    #[error(
        "unsupported path {scope:?}: filenames with control characters cannot resolve through Bazel query"
    )]
    /// Unsupported name.
    UnsupportedName { scope: String },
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
        "no test depends on {owners}: pass an explicit test label or pattern such as //pkg/...",
        owners = owners.join(" ")
    )]
    /// No tests.
    NoTests { owners: Vec<String> },
    #[error(
        "no executable target owns {scopes}: add an executable rule owning the file or pass an explicit runnable label",
        scopes = scopes.join(" ")
    )]
    /// No runnable.
    NoRunnable { scopes: Vec<String> },
    #[error(
        "multiple executable targets own the scope ({candidates}): pass one explicit runnable label",
        candidates = candidates.join(" ")
    )]
    /// Ambiguous runnable.
    AmbiguousRunnable { candidates: Vec<String> },
    /// Choose runnable.
    #[error("pass one of: {list}", list = list_with_more(candidates, *total))]
    ChooseRunnable {
        /// Candidates.
        candidates: Vec<String>,
        /// Total.
        total: usize,
    },
    #[error(
        "dx deploy needs exactly one label, got {count}: pass a deploy label such as //deploy:production"
    )]
    /// Deploy count.
    DeployCount { count: usize },
    #[error(
        "unsupported deploy scope {scope:?}: pass exactly one deploy label such as //deploy:production (patterns like //..., files, and directories are not deployable)"
    )]
    /// Deploy scope.
    DeployScope { scope: String },
    #[error(
        "not_deployable {label}: target provides no DeployInfo and is not executable; pass a deployment target or an executable"
    )]
    /// Not deployable.
    NotDeployable { label: String },
    /// Config.
    #[error("invalid dx.toml: {message}")]
    Config { message: String },
    #[error(
        "every target in {scopes} is excluded by dx.toml [scope] exclude: name a label explicitly to run it anyway",
        scopes = scopes.join(" ")
    )]
    /// All excluded.
    AllExcluded { scopes: Vec<String> },
    /// Query failed.
    #[error("query {label} failed: {failure}")]
    QueryFailed {
        /// Label.
        label: String,
        /// Failure.
        failure: QueryFailure,
    },
}

impl From<ResolveError> for dx_error::DxError {
    #[inline]
    fn from(error: ResolveError) -> Self {
        let message = error.to_string();
        match error {
            ResolveError::EmptyScope
            | ResolveError::RelativeLabel { scope: _ }
            | ResolveError::ExternalScope { scope: _ }
            | ResolveError::OutsideWorkspace { scope: _ }
            | ResolveError::PathNotFound { scope: _ }
            | ResolveError::NoTargets {
                scope: _,
                suggestions: _,
            }
            | ResolveError::NotFileOrDir { scope: _ }
            | ResolveError::NotAPackage { scope: _ }
            | ResolveError::UnsupportedName { scope: _ }
            | ResolveError::DeployCount { count: _ }
            | ResolveError::DeployScope { scope: _ }
            | ResolveError::QueryFailed {
                failure: QueryFailure::Prepare { detail: _ },
                label: _,
            } => Self::usage(message),
            ResolveError::NoOwner {
                files: _,
                labels: _,
            }
            | ResolveError::NoTests { owners: _ }
            | ResolveError::NoRunnable { scopes: _ }
            | ResolveError::AmbiguousRunnable { candidates: _ }
            | ResolveError::ChooseRunnable {
                candidates: _,
                total: _,
            }
            | ResolveError::NotDeployable { label: _ }
            | ResolveError::Config { message: _ }
            | ResolveError::AllExcluded { scopes: _ } => Self::failure(message),
            ResolveError::QueryFailed {
                label: _,
                failure: _,
            } => Self::infra(message),
        }
    }
}

const EXCERPT_LINES: usize = 20;
const EXCERPT_BYTES: usize = 4096;

/// Query failure.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum QueryFailure {
    /// Prepare.
    #[error("{detail}")]
    Prepare { detail: String },
    /// Launch.
    #[error("could not launch Bazel: {detail}")]
    Launch { detail: String },
    /// Exit.
    #[error("{}", exit_text(*.status, .excerpt.as_ref()))]
    Exit {
        /// Status.
        status: Option<i32>,
        /// Excerpt.
        excerpt: Option<dx_output::Excerpt>,
    },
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
    /// Output.
    #[error("{detail}")]
    Output { detail: String },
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

fn did_you_mean(suggestions: &[String]) -> String {
    if suggestions.is_empty() {
        String::new()
    } else {
        format!("; did you mean {}?", suggestions.join(", "))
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
    /// Query.
    #[must_use]
    #[inline]
    pub fn query(label: &str, failure: QueryFailure) -> Self {
        Self::QueryFailed {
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
        let (Some(status), QueryFailure::Exit { excerpt, status: _ }) = (result.code, &failure)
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
        if result.code != Some(0_i32) {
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
        if !matches!(result.code, Some(0_i32 | KEEP_GOING_PARTIAL)) {
            return Err(Self::query(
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
            ResolveError::QueryFailed { failure, label: _ } => failure,
            other @ (ResolveError::EmptyScope
            | ResolveError::RelativeLabel { scope: _ }
            | ResolveError::ExternalScope { scope: _ }
            | ResolveError::OutsideWorkspace { scope: _ }
            | ResolveError::PathNotFound { scope: _ }
            | ResolveError::NoTargets {
                scope: _,
                suggestions: _,
            }
            | ResolveError::NotFileOrDir { scope: _ }
            | ResolveError::NotAPackage { scope: _ }
            | ResolveError::UnsupportedName { scope: _ }
            | ResolveError::NoOwner {
                files: _,
                labels: _,
            }
            | ResolveError::NoTests { owners: _ }
            | ResolveError::NoRunnable { scopes: _ }
            | ResolveError::AmbiguousRunnable { candidates: _ }
            | ResolveError::ChooseRunnable {
                candidates: _,
                total: _,
            }
            | ResolveError::DeployCount { count: _ }
            | ResolveError::DeployScope { scope: _ }
            | ResolveError::NotDeployable { label: _ }
            | ResolveError::Config { message: _ }
            | ResolveError::AllExcluded { scopes: _ }) => panic!("{other}"),
        }
    }

    #[test]
    fn exit_36_with_a_nearly_full_disk_is_disk_full() {
        let (result, probed) = run(36, Some(1 << 20_i32));
        assert!(probed.contains(&PathBuf::from("/ob")), "{probed:?}");
        let QueryFailure::DiskFull {
            status,
            free,
            path: _,
            excerpt: _,
        } = failure(result)
        else {
            panic!("expected DiskFull");
        };
        assert_eq!((status, free), (36_i32, 1 << 20_i32));
    }

    #[test]
    fn exit_36_with_free_space_or_no_reading_stays_an_exit() {
        for free in [Some(100 << 30_i32), None] {
            let (result, _) = run(36, free);
            assert!(matches!(
                failure(result),
                QueryFailure::Exit {
                    status: _,
                    excerpt: _
                }
            ));
        }
    }

    #[test]
    fn other_exits_never_probe_the_disk() {
        let (result, probed) = run(7, Some(1 << 20_i32));
        assert!(probed.is_empty(), "{probed:?}");
        assert!(matches!(
            failure(result),
            QueryFailure::Exit {
                status: _,
                excerpt: _
            }
        ));
    }
}
