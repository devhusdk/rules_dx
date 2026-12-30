#[cfg(test)]
mod tests {
    use super::*;
    use crate::resolve::{
        CachedInfo, FakeQuery, LazyGraphQuery, MemoizedGraphQuery, RepositoryOptionsQuery,
    };
    use core::cell::RefCell;
    use dx_testing::cli::strings;

    struct Base {
        options: Vec<String>,
    }

    impl QueryRunner for Base {
        fn bazel_runs(&self) -> usize {
            3
        }
        fn fetch_registry_files(&self, urls: &[String]) -> Vec<Option<Vec<u8>>> {
            urls.iter()
                .map(|url| Some(url.clone().into_bytes()))
                .collect()
        }
        fn free_disk_bytes(&self, _path: &Path) -> Option<u64> {
            Some(7)
        }
        fn build_options(&self) -> &[String] {
            &self.options
        }
        fn run_info(&self, argv: &[String], _cwd: &Path) -> io::Result<QueryResult> {
            Ok(FakeQuery::ok(&argv.join(" ")))
        }
        fn run_query(&self, _argv: &[String], _cwd: &Path) -> io::Result<QueryResult> {
            Err(io::Error::other("only run_info may run"))
        }
    }

    #[test]
    fn a_wrapper_answers_what_the_runner_it_wraps_answers() {
        let base = Base {
            options: strings(&["--config=base"]),
        };
        let info = strings(&["bazel", "info", "release"]);
        let own = strings(&["--config=own"]);
        let wrappers: [(&str, &dyn QueryRunner, &[String]); 4] = [
            ("CachedInfo", &CachedInfo::new(&base), &base.options),
            (
                "LazyGraphQuery",
                &LazyGraphQuery::new(&base).with_build_options(own.clone()),
                &own,
            ),
            (
                "MemoizedGraphQuery",
                &MemoizedGraphQuery::new(&base),
                &base.options,
            ),
            (
                "RepositoryOptionsQuery",
                &RepositoryOptionsQuery::new(&base, &[]),
                &base.options,
            ),
        ];
        for (name, wrapper, options) in wrappers {
            assert_eq!(wrapper.bazel_runs(), 3, "{name}");
            assert_eq!(
                wrapper.fetch_registry_files(&strings(&["u", "v"])),
                [Some(b"u".to_vec()), Some(b"v".to_vec())],
                "{name}"
            );
            assert_eq!(wrapper.free_disk_bytes(Path::new("/w")), Some(7), "{name}");
            assert_eq!(wrapper.build_options(), options, "{name}");
            assert_eq!(
                wrapper.run_info(&info, Path::new("/w")).unwrap(),
                FakeQuery::ok("bazel info release"),
                "{name}"
            );
        }
    }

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
            | ResolveError::Incompatible { .. }
            | ResolveError::Config(_)
            | ResolveError::MissingCheck { .. }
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
                    excerpt: _excerpt,
                    location: _location
                }
            ));
        }
    }

    #[test]
    fn the_cause_is_the_error_line_bazel_printed() {
        let exited = |excerpt: &str| {
            ResolveError::query("//...", QueryFailure::exit_for_test(7, excerpt)).with_cause()
        };
        for (excerpt, want) in [
            (
                "INFO: loading\nERROR: app/BUILD:1:1: name 'x' is not defined\nERROR: later",
                "query //... failed: Bazel exited 7: app/BUILD:1:1: name 'x' is not defined",
            ),
            ("INFO: loading", "query //... failed: Bazel exited 7"),
        ] {
            assert_eq!(exited(excerpt), want);
        }
        assert_eq!(
            ResolveError::EmptyScope.with_cause(),
            ResolveError::EmptyScope.to_string()
        );
    }

    #[test]
    fn a_folder_without_packages_is_no_targets_whatever_the_exit() {
        let stderr = "ERROR: no targets found beneath 'plain'\n";
        let argv = strings(&["bazel", "query"]);
        for (code, partial) in [
            (1, false),
            (2, true),
            (KEEP_GOING_PARTIAL, true),
            (7, false),
        ] {
            let query = FakeQuery::new(vec![QueryResult {
                code: Some(code),
                ..FakeQuery::failed(stderr)
            }]);
            let run = if partial {
                ResolveError::run_partial
            } else {
                ResolveError::run
            };
            assert_eq!(
                run(&query, &argv, Path::new("/ws"), "q"),
                Err(ResolveError::NoTargets {
                    scope: "//plain/...".to_owned(),
                    suggestions: Vec::new(),
                }),
                "exit {code}"
            );
        }
    }

    #[test]
    fn a_folder_whose_package_does_not_load_keeps_the_error_from_bazel() {
        let plain = "ERROR: error loading package 'app': cannot load '//:no.bzl': no such file\nERROR: no targets found beneath 'app'\n";
        let argv = strings(&["bazel", "query"]);
        for stderr in [plain.to_owned(), FakeQuery::coloured(plain)] {
            let answer = |code| QueryResult {
                code: Some(code),
                ..FakeQuery::failed(&stderr)
            };
            let failed = ResolveError::run(
                &FakeQuery::new(vec![answer(7)]),
                &argv,
                Path::new("/ws"),
                "q",
            )
            .expect_err("a broken package");
            assert!(
                failed.with_cause().contains("cannot load '//:no.bzl'"),
                "{failed:?}"
            );
            assert_eq!(
                ResolveError::run_partial(
                    &FakeQuery::new(vec![answer(KEEP_GOING_PARTIAL)]),
                    &argv,
                    Path::new("/ws"),
                    "q",
                )
                .map(|result| result.code),
                Ok(Some(KEEP_GOING_PARTIAL))
            );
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
                excerpt: _excerpt,
                location: _location
            }
        ));
    }
}
use core::fmt::Write as _;
use std::io;
use std::path::{Path, PathBuf};

use super::no_targets;
use crate::disk;
use crate::disk::BAZEL_LOCAL_ENVIRONMENT_EXIT;
use dx_error::{DxError, Location};
use dx_output::{EXCERPT_BYTES, EXCERPT_LINES, diagnostic_excerpt};
use dx_process::{Scope, bazel_place};

pub(crate) const KEEP_GOING_PARTIAL: i32 = 3;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QueryResult {
    pub code: Option<i32>,
    pub stderr: Vec<u8>,
    pub stdout: Vec<u8>,
}

pub trait QueryRunner {
    #[inline]
    fn inner(&self) -> Option<&dyn QueryRunner> {
        None
    }

    #[inline]
    fn bazel_runs(&self) -> usize {
        self.inner().map_or(0, QueryRunner::bazel_runs)
    }

    #[inline]
    fn fetch_registry_files(&self, urls: &[String]) -> Vec<Option<Vec<u8>>> {
        self.inner().map_or_else(
            || vec![None; urls.len()],
            |inner| inner.fetch_registry_files(urls),
        )
    }

    #[inline]
    fn free_disk_bytes(&self, path: &Path) -> Option<u64> {
        self.inner()?.free_disk_bytes(path)
    }

    #[inline]
    fn build_options(&self) -> &[String] {
        self.inner().map_or(&[], QueryRunner::build_options)
    }

    #[inline]
    fn run_info(&self, argv: &[String], cwd: &Path) -> io::Result<QueryResult> {
        match self.inner() {
            Some(inner) => inner.run_info(argv, cwd),
            None => self.run_query(argv, cwd),
        }
    }
    fn run_query(&self, argv: &[String], cwd: &Path) -> io::Result<QueryResult>;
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
        "every target in {scopes} is excluded by `# dx:exclude`: name a label explicitly to run it anyway",
        scopes = scopes.join(" ")
    )]
    AllExcluded { scopes: Vec<String> },
    #[error("{label} is tagged dx-has-checks but has no {kind} check; remove the tag")]
    MissingCheck { kind: &'static str, label: String },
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
    #[error("{0}")]
    Config(DxError),
    #[error(
        "dx deploy needs exactly one label, got {count}: pass a deploy label such as //deploy:production"
    )]
    DeployCount { count: usize },
    #[error(
        "unsupported deploy scope {scope:?}: pass exactly one deploy label such as //deploy:production (a pattern like //... only dry runs, and files and directories are not deployable)"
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
        "no targets found for {scope:?}: Bazel finds no package under that path{hint}",
        hint = did_you_mean(suggestions),
    )]
    NoTargets {
        scope: String,
        suggestions: Vec<String>,
    },
    #[error(
        "no test in the same package uses {owners}: tests in other packages need their own label or pattern, such as //tests/...",
        owners = owners.join(" ")
    )]
    NoTests { owners: Vec<String> },
    #[error(
        "not a package {scope:?}: no enclosing Bazel package holds the file; add a BUILD file for its directory or pass an explicit target label"
    )]
    NotAPackage { scope: String },
    #[error(
        "not deployable {label}: target provides no DeployInfo and is not executable; pass a deployment target or an executable"
    )]
    NotDeployable { label: String },
    #[error(
        "not deployable {label}: it is incompatible with this platform; its target_compatible_with, or that of a dependency, excludes it"
    )]
    Incompatible { label: String },
    #[error("unsupported path {scope:?}: scope paths must be regular files or directories")]
    NotFileOrDir { scope: String },
    #[error("unsupported scope {scope:?}: pass a workspace-relative path without .. escapes")]
    OutsideWorkspace { scope: String },
    #[error(
        "unknown path {scope:?}: no such file or directory under the workspace; paths are relative to the workspace root, not the current directory"
    )]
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

impl ResolveError {
    #[inline]
    #[must_use]
    pub fn adopt(error: &dx_adopt::AdoptError) -> Self {
        Self::Config(DxError::failure(error.to_string()).with_location(error.location()))
    }

    #[inline]
    #[must_use]
    pub fn location(&self) -> Option<&Location> {
        match *self {
            Self::Config(ref problem) => problem.location(),
            Self::QueryFailed {
                failure: QueryFailure::Exit { ref location, .. },
                ..
            } => location.as_ref(),
            _ => None,
        }
    }

    #[inline]
    #[must_use]
    pub fn with_cause(&self) -> String {
        const ERROR: &str = "ERROR: ";
        let cause = match *self {
            Self::QueryFailed {
                failure:
                    QueryFailure::Exit {
                        excerpt: Some(ref excerpt),
                        ..
                    },
                ..
            } => excerpt
                .text
                .lines()
                .find_map(|line| line.strip_prefix(ERROR).map(str::to_owned)),
            _ => None,
        };
        cause.map_or_else(|| self.to_string(), |cause| format!("{self}: {cause}"))
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum QueryFailure {
    #[error("{}", disk::full_message(Some(*.status), .path, *.free))]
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
        location: Option<Location>,
    },
    #[error("could not launch Bazel: {detail}")]
    Launch { detail: String },
    #[error("{detail}")]
    Options { detail: String },
    #[error("{detail}")]
    Output { detail: String },
    #[error("{detail}")]
    Prepare { detail: String },
}

impl QueryFailure {
    pub(crate) fn exited(result: &QueryResult, cwd: &Path) -> Self {
        Self::Exit {
            location: bazel_place::first_error(&String::from_utf8_lossy(&result.stderr), cwd),
            status: result.code,
            excerpt: diagnostic_excerpt(&result.stderr, EXCERPT_LINES, EXCERPT_BYTES),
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
            location: None,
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
        let failure = QueryFailure::exited(result, cwd);
        let Some(status) = result.code else {
            return failure;
        };
        let QueryFailure::Exit {
            ref excerpt,
            location: ref _location,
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
        Self::run_accepting(&[0], runner, argv, cwd, label)
    }

    fn run_accepting(
        accepted: &[i32],
        runner: &dyn QueryRunner,
        argv: &[String],
        cwd: &Path,
        label: &str,
    ) -> Result<QueryResult, Self> {
        let result = runner
            .run_query(argv, cwd)
            .map_err(|error| Self::query(label, QueryFailure::launch(&error)))?;
        if result.code != Some(0)
            && let Some(error) = no_targets(&String::from_utf8_lossy(&result.stderr), cwd)
        {
            return Err(error);
        }
        if result.code.is_some_and(|code| accepted.contains(&code)) {
            return Ok(result);
        }
        Err(Self::query(
            label,
            Self::classify(runner, argv, cwd, &result),
        ))
    }

    pub(crate) fn run_partial(
        runner: &dyn QueryRunner,
        argv: &[String],
        cwd: &Path,
        label: &str,
    ) -> Result<QueryResult, Self> {
        Self::run_accepting(&[0, KEEP_GOING_PARTIAL], runner, argv, cwd, label)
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
