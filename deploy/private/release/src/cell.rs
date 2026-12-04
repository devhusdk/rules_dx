//! Release matrix cells: qualification records and their verification.

use alloc::collections::{BTreeMap, BTreeSet};
use core::error::Error as StdError;
use core::fmt;
use core::iter;
use core::time::Duration;
use std::env::consts::{ARCH, OS};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::thread;

use dx_atomic_fs::path_io::{self, PathIoError};
use dx_deploy_tools::import_allowed;
use serde::{Deserialize, Serialize};

/// Check names every cell record lists, in order.
const CHECKS: [&str; 12] = [
    "format",
    "digest",
    "determinism",
    "extract",
    "members",
    "mode",
    "identity",
    "binary",
    "imports",
    "run",
    "relocate",
    "consumer",
];
const CONSUMER_CONFIG_BUILD: &str = "alias(
    name = \"toolchains_on\",
    actual = \"@rules_dx//config:toolchains_on\",
    visibility = [\"//visibility:public\"],
)
";
const CONSUMER_DIR: &str = "consumer";
/// Template files copied into the consumer workspace, as source and destination.
pub const CONSUMER_FILES: [(&str, &str); 2] = [
    ("consumer.BUILD.bazel", "BUILD.bazel"),
    ("lib.rs", "src/lib.rs"),
];
const CONSUMER_MODULE: &str = "dx_release_consumer";
const FORMATS: [&str; 2] = ["tar.gz", "zip"];
const FROM_SOURCE: &str = "dx_prebuilt_source = use_extension(\"@rules_dx//core:extensions.bzl\", \"dx_prebuilt\")\ndx_prebuilt_source.from_source()\ndx_gazelle_source = use_extension(\"@rules_dx//core:extensions.bzl\", \"dx_gazelle\")\ndx_gazelle_source.from_source()\nphp_launcher_source = use_extension(\"@rules_dx//php:extensions.bzl\", \"php\")\nphp_launcher_source.from_source()\nqt_launcher_source = use_extension(\"@rules_dx//qt:extensions.bzl\", \"qt\")\nqt_launcher_source.from_source()\n";
const INSTALL_DIR: &str = "dx install \u{e9} \u{fc}";
const MACHINES: [&str; 2] = ["x86_64", "aarch64"];
const MATRIX_SCHEMA: &str = "release-matrix/v1";
const MOVED_DIR: &str = "moved \u{fc}";
/// Usage line for the `qualify` subcommand.
pub const QUALIFY_USAGE: &str = "qualify --matrix <release_matrix.json> --cell <name> --archive <path> --rebuild <path> --work <dir> --sha <commit> --version <version> --workflow-ref <ref> --workflow-sha <commit> --run-id <id> --job <name> --out <record.json> [--consumer <template dir> --checkout <rules_dx dir> [--accept-licenses <id,id>]] [--symbols <zip> --symbols-rebuild <zip>]";
const OSES: [&str; 3] = ["linux", "macos", "windows"];
const RENAME_ATTEMPTS: u32 = 8;
const RENAME_BACKOFF: Duration = Duration::from_millis(100);
/// Schema tag of a cell record.
pub const RECORD_SCHEMA: &str = "release-cell/v1";
const STDOUT_HEAD: usize = 3000;
const STDOUT_TAIL: usize = 1000;
/// Usage line for the `verify` subcommand.
pub const VERIFY_USAGE: &str = "verify --matrix <release_matrix.json> --records <dir> --archives <dir> --sha <commit> --version <version> --workflow-ref <ref>";
/// Usage line for the `version` subcommand.
pub const VERSION_USAGE: &str = "version --exe <path>";
const WINDOWS_BAZELRC: &str = "startup --output_user_root=C:/bz
startup --windows_enable_symlinks
";

/// Facts about the archive a cell produced.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct ArchiveFacts {
    /// Size in bytes.
    pub bytes: u64,
    /// File name.
    pub name: String,
    /// Hex SHA-256 digest.
    pub sha256: String,
}

/// Facts about the shipped binary.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct BinaryFacts {
    /// Target ABI name.
    pub abi: String,
    /// Size in bytes.
    pub bytes: u64,
    /// Container format name.
    pub format: String,
    /// Machine architecture name.
    pub machine: String,
    /// Imported libraries.
    pub needed: Vec<String>,
    /// Hex SHA-256 digest.
    pub sha256: String,
}

/// One release matrix cell.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct Cell {
    /// Target architecture label.
    pub arch: String,
    /// Executable member name.
    pub exe: String,
    /// Archive format, `tar.gz` or `zip`.
    pub format: String,
    /// Machine architecture, `x86_64` or `aarch64`.
    pub machine: String,
    /// Cell name.
    pub name: String,
    /// Notice file names shipped under `notices/`.
    pub notices: Vec<String>,
    /// Operating system, `linux`, `macos` or `windows`.
    pub os: String,
    /// Runtime library member names.
    pub runtime: Vec<String>,
}

impl Cell {
    /// File name of the cell archive.
    #[inline]
    #[must_use]
    pub fn archive_name(&self) -> String {
        format!("{}.{}", self.name, self.format)
    }
}

/// Verdict of one qualification check.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[non_exhaustive]
pub enum Verdict {
    /// The check failed.
    Failed,
    /// The check passed.
    Ok,
    /// The check did not run.
    Skipped,
}

impl Verdict {
    /// Variant name as text.
    #[inline]
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Failed => "Failed",
            Self::Ok => "Ok",
            Self::Skipped => "Skipped",
        }
    }
}

/// One named qualification check.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct Check {
    /// Failure detail, empty when the check passed.
    pub detail: String,
    /// Check name.
    pub name: String,
    /// Check verdict.
    pub verdict: Verdict,
}

/// One archive member.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct Member {
    /// Unix mode bits.
    pub mode: u32,
    /// Member path.
    pub name: String,
    /// Hex SHA-256 digest.
    pub sha256: String,
}

/// The runner that qualified a cell.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct RunnerFacts {
    /// Runner architecture.
    pub arch: String,
    /// Runner operating system.
    pub os: String,
}

/// Measured record of one qualified cell.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct CellRecord {
    /// Archive facts.
    pub archive: ArchiveFacts,
    /// Binary facts.
    pub binary: BinaryFacts,
    /// Cell name.
    pub cell: String,
    /// Per-check verdicts.
    pub checks: Vec<Check>,
    /// Job name.
    pub job: String,
    /// Archive members.
    pub members: Vec<Member>,
    /// Overall verdict.
    pub result: Verdict,
    /// Run id.
    pub run_id: String,
    /// Runner facts.
    pub runner: RunnerFacts,
    /// Record schema tag.
    pub schema: String,
    /// Source commit.
    pub sha: String,
    /// Release version.
    pub version: String,
    /// Workflow ref.
    pub workflow_ref: String,
    /// Workflow commit.
    pub workflow_sha: String,
}

impl CellRecord {
    /// Renders the record as pretty JSON.
    ///
    /// # Errors
    ///
    /// Returns an error when the record cannot be rendered.
    #[inline]
    pub fn render(&self) -> Result<String, CellError> {
        crate::pretty_json(self).map_err(CellError::Render)
    }
}

/// Output of one command run.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct RunOutput {
    /// Standard error text.
    pub stderr: String,
    /// Standard output text.
    pub stdout: String,
    /// Whether the command exited successfully.
    pub success: bool,
}

impl RunOutput {
    /// Builds a command output.
    #[inline]
    #[must_use]
    pub const fn new(success: bool, stdout: String, stderr: String) -> Self {
        Self {
            stderr,
            stdout,
            success,
        }
    }
}

/// Runs commands for qualification.
pub trait Runner {
    /// Runs `program` with `args` in `cwd`.
    fn run(&self, program: &Path, args: &[&str], cwd: &Path) -> RunOutput;
}

#[derive(Debug, Clone)]
struct Consumer {
    accept_licenses: Vec<String>,
    checkout: PathBuf,
    template: PathBuf,
}

/// Expected provenance of every record.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Expected {
    /// Source commit.
    pub sha: String,
    /// Release version.
    pub version: String,
    /// Workflow ref.
    pub workflow_ref: String,
}

impl Expected {
    /// Builds the expected provenance.
    #[inline]
    #[must_use]
    pub const fn new(sha: String, version: String, workflow_ref: String) -> Self {
        Self {
            sha,
            version,
            workflow_ref,
        }
    }
}

/// Verification outcome of one matrix cell.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct CellOutcome {
    /// Cell name.
    pub cell: String,
    /// Rejection reasons, empty when qualified.
    pub reasons: Vec<String>,
    /// The cell record, when one was found.
    pub record: Option<CellRecord>,
}

impl CellOutcome {
    /// Whether the cell has no rejection reasons.
    #[inline]
    #[must_use]
    pub const fn qualified(&self) -> bool {
        self.reasons.is_empty()
    }
}

/// Verification outcome of a whole matrix.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Verification {
    /// Per-cell outcomes.
    pub cells: Vec<CellOutcome>,
    /// Problems not tied to a matrix cell.
    pub stray: Vec<String>,
}

impl Verification {
    /// Whether every cell qualified and nothing is stray.
    #[inline]
    #[must_use]
    pub fn ok(&self) -> bool {
        self.stray.is_empty() && self.cells.iter().all(CellOutcome::qualified)
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Matrix {
    cells: Vec<Cell>,
    schema: String,
}

#[derive(Debug, Clone)]
struct QualifyInputs {
    archive: PathBuf,
    cell: Cell,
    consumer: Option<Consumer>,
    job: String,
    rebuild: PathBuf,
    run_id: String,
    runner_arch: String,
    runner_os: String,
    sha: String,
    symbols: Option<Symbols>,
    version: String,
    work: PathBuf,
    workflow_ref: String,
    workflow_sha: String,
}

#[derive(Debug, Clone)]
struct Symbols {
    archive: PathBuf,
    rebuild: PathBuf,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct VerifyArgs {
    archives: PathBuf,
    expected: Expected,
    matrix: Vec<Cell>,
    records: PathBuf,
}

struct Verdicts(Vec<Check>);

impl Verdicts {
    fn note(&mut self, name: &str, outcome: Result<(), String>) {
        let (verdict, detail) = match outcome {
            Ok(()) => (Verdict::Ok, String::new()),
            Err(failure) => (Verdict::Failed, failure),
        };
        self.0.push(Check {
            detail,
            name: name.to_owned(),
            verdict,
        });
    }
}

/// Error from reading, qualifying or verifying release cells.
#[derive(Debug)]
#[non_exhaustive]
pub enum CellError {
    /// Clearing a directory failed.
    Clear {
        /// The directory.
        path: PathBuf,
        /// The IO error.
        source: io::Error,
    },
    /// A command failed.
    Command {
        /// Command line.
        command: String,
        /// Trimmed standard error.
        stderr: String,
        /// Clipped standard output.
        stdout: String,
    },
    /// Copying a file failed.
    Copy {
        /// The source file.
        from: PathBuf,
        /// The IO error.
        source: io::Error,
    },
    /// An empty id in the accepted license list.
    EmptyLicenseId {
        /// The whole list.
        list: String,
    },
    /// A flag requires another flag.
    FlagRequires {
        /// The given flag.
        flag: &'static str,
        /// The flag it needs.
        requires: &'static str,
    },
    /// A flag was given twice.
    GivenTwice {
        /// The flag.
        flag: String,
    },
    /// `dx init` wrote no `MODULE.bazel`.
    InitWroteNoModule(PathIoError),
    /// The consumer directory is inside the checkout.
    InsideCheckout {
        /// The checkout.
        checkout: PathBuf,
        /// The consumer directory.
        dir: PathBuf,
    },
    /// A filesystem operation failed.
    Io(PathIoError),
    /// A matrix cell is invalid.
    MatrixCell {
        /// The cell name.
        cell: String,
        /// Why it is invalid.
        reason: String,
    },
    /// A cell name appears twice in the matrix.
    MatrixDuplicate {
        /// The cell name.
        cell: String,
    },
    /// The matrix has no cells.
    MatrixEmpty,
    /// The matrix is not valid JSON.
    MatrixJson(serde_json::Error),
    /// The matrix schema tag is wrong.
    MatrixSchema {
        /// The schema found.
        schema: String,
    },
    /// A required flag is missing.
    MissingFlag {
        /// The flag name.
        name: String,
    },
    /// A flag needs a value.
    NeedsValue {
        /// The flag.
        flag: String,
    },
    /// No `dx <version>` line in the output.
    NoVersionLine {
        /// The output.
        stdout: String,
    },
    /// A record is not valid JSON.
    RecordJson {
        /// The record path.
        path: PathBuf,
        /// The parse error.
        source: serde_json::Error,
    },
    /// A record schema tag is wrong.
    RecordSchema {
        /// The record path.
        path: PathBuf,
        /// The schema found.
        schema: String,
    },
    /// Rendering JSON failed.
    Render(dx_fingerprint::FingerprintError),
    /// The `dx init` snippet already overrides `rules_dx`.
    SnippetOverride,
    /// The `dx init` snippet does not declare `rules_dx` once.
    SnippetRulesDx {
        /// The snippet.
        snippet: String,
    },
    /// Staging the consumer failed.
    Stage(Box<Self>),
    /// An unknown argument.
    UnknownArgument {
        /// The argument.
        flag: String,
    },
    /// An unknown cell name.
    UnknownCell {
        /// The cell name.
        name: String,
    },
}

impl fmt::Display for CellError {
    #[inline]
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::Clear {
                ref path,
                ref source,
            } => {
                write!(out, "cannot clear {}: {source}", path.display())
            }
            Self::Command {
                ref command,
                ref stderr,
                ref stdout,
            } => {
                write!(out, "{command} failed: {stderr}")?;
                if !stdout.is_empty() {
                    write!(out, "\nstdout: {stdout}")?;
                }
                Ok(())
            }
            Self::Copy {
                ref from,
                ref source,
            } => {
                write!(out, "cannot copy {}: {source}", from.display())
            }
            Self::EmptyLicenseId { ref list } => {
                write!(out, "--accept-licenses {} has an empty id", quoted(list))
            }
            Self::FlagRequires { flag, requires } => write!(out, "--{flag} needs --{requires}"),
            Self::GivenTwice { ref flag } => write!(out, "{flag} given twice"),
            Self::InitWroteNoModule(ref source) => {
                write!(out, "dx init wrote no MODULE.bazel: {source}")
            }
            Self::InsideCheckout {
                ref checkout,
                ref dir,
            } => write!(
                out,
                "{} is inside the checkout {}",
                dir.display(),
                checkout.display()
            ),
            Self::Io(ref source) => write!(out, "{source}"),
            Self::MatrixCell {
                ref cell,
                ref reason,
            } => {
                write!(out, "release matrix: cell {}: {reason}", quoted(cell))
            }
            Self::MatrixDuplicate { ref cell } => {
                write!(out, "release matrix: duplicate cell {}", quoted(cell))
            }
            Self::MatrixEmpty => out.write_str("release matrix: no cells"),
            Self::MatrixJson(ref source) => write!(out, "release matrix: {source}"),
            Self::MatrixSchema { ref schema } => write!(
                out,
                "release matrix: schema {}, want {}",
                quoted(schema),
                quoted(MATRIX_SCHEMA)
            ),
            Self::MissingFlag { ref name } => write!(out, "missing --{name}"),
            Self::NeedsValue { ref flag } => write!(out, "{flag} needs a value"),
            Self::NoVersionLine { ref stdout } => {
                write!(out, "no `dx <version>` line in {}", quoted(stdout))
            }
            Self::RecordJson {
                ref path,
                ref source,
            } => write!(out, "record {}: {source}", path.display()),
            Self::RecordSchema {
                ref path,
                ref schema,
            } => write!(
                out,
                "record {}: schema {}, want {}",
                path.display(),
                quoted(schema),
                quoted(RECORD_SCHEMA)
            ),
            Self::Render(ref source) => write!(out, "cannot render JSON: {source}"),
            Self::SnippetOverride => {
                out.write_str("dx init snippet already carries a local_path_override")
            }
            Self::SnippetRulesDx { ref snippet } => write!(
                out,
                "dx init snippet must declare rules_dx exactly once: {snippet}"
            ),
            Self::Stage(ref source) => write!(out, "stage: {source}"),
            Self::UnknownArgument { ref flag } => {
                write!(out, "unknown argument {}", quoted(flag))
            }
            Self::UnknownCell { ref name } => write!(out, "unknown cell {}", quoted(name)),
        }
    }
}

impl StdError for CellError {
    #[inline]
    fn cause(&self) -> Option<&dyn StdError> {
        self.source()
    }

    #[inline]
    fn source(&self) -> Option<&(dyn StdError + 'static)> {
        match *self {
            Self::Clear {
                ref source,
                path: _,
            }
            | Self::Copy {
                ref source,
                from: _,
            } => Some(source),
            Self::InitWroteNoModule(ref source) | Self::Io(ref source) => Some(source),
            Self::MatrixJson(ref source)
            | Self::RecordJson {
                ref source,
                path: _,
            } => Some(source),
            Self::Render(ref source) => Some(source),
            Self::Stage(ref source) => Some(source.as_ref()),
            Self::Command {
                command: _,
                stderr: _,
                stdout: _,
            }
            | Self::EmptyLicenseId { list: _ }
            | Self::FlagRequires {
                flag: _,
                requires: _,
            }
            | Self::GivenTwice { flag: _ }
            | Self::InsideCheckout {
                checkout: _,
                dir: _,
            }
            | Self::MatrixCell { cell: _, reason: _ }
            | Self::MatrixDuplicate { cell: _ }
            | Self::MatrixEmpty
            | Self::MatrixSchema { schema: _ }
            | Self::MissingFlag { name: _ }
            | Self::NeedsValue { flag: _ }
            | Self::NoVersionLine { stdout: _ }
            | Self::RecordSchema { path: _, schema: _ }
            | Self::SnippetOverride
            | Self::SnippetRulesDx { snippet: _ }
            | Self::UnknownArgument { flag: _ }
            | Self::UnknownCell { name: _ } => None,
        }
    }
}

impl From<PathIoError> for CellError {
    #[inline]
    fn from(source: PathIoError) -> Self {
        Self::Io(source)
    }
}

fn quoted(text: &str) -> String {
    format!("\"{}\"", text.escape_debug())
}

fn quoted_option(text: Option<&String>) -> String {
    text.map_or_else(
        || "None".to_owned(),
        |found| format!("Some({})", quoted(found)),
    )
}

fn quoted_list<I, S>(items: I) -> String
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let parts: Vec<String> = items
        .into_iter()
        .map(|item| quoted(item.as_ref()))
        .collect();
    format!("[{}]", parts.join(", "))
}

fn len_u64(len: usize) -> u64 {
    u64::try_from(len).unwrap_or(u64::MAX)
}

/// Parses and validates a release matrix.
///
/// # Errors
///
/// Returns an error when the JSON, schema, or any cell is invalid, or when the matrix is empty.
#[inline]
pub fn parse_matrix(text: &str) -> Result<Vec<Cell>, CellError> {
    let matrix: Matrix = serde_json::from_str(text).map_err(CellError::MatrixJson)?;
    if matrix.schema != MATRIX_SCHEMA {
        return Err(CellError::MatrixSchema {
            schema: matrix.schema,
        });
    }
    if matrix.cells.is_empty() {
        return Err(CellError::MatrixEmpty);
    }
    let mut names = BTreeSet::new();
    for cell in &matrix.cells {
        if !names.insert(cell.name.as_str()) {
            return Err(CellError::MatrixDuplicate {
                cell: cell.name.clone(),
            });
        }
        if let Some(reason) = cell_error(cell) {
            return Err(CellError::MatrixCell {
                cell: cell.name.clone(),
                reason,
            });
        }
    }
    Ok(matrix.cells)
}

fn cell_error(cell: &Cell) -> Option<String> {
    let words = [
        ("os", &cell.os, &OSES[..]),
        ("machine", &cell.machine, &MACHINES[..]),
        ("format", &cell.format, &FORMATS[..]),
    ];
    for (field, value, allowed) in words {
        if !allowed.contains(&value.as_str()) {
            return Some(format!(
                "{field} {}, want one of {}",
                quoted(value),
                quoted_list(allowed)
            ));
        }
    }
    if cell.name.is_empty() || cell.arch.is_empty() {
        return Some("name and arch must be non-empty".to_owned());
    }
    let mut members: BTreeSet<&str> = ["LICENSE", "NOTICE", "IDENTITY.txt"].into_iter().collect();
    for member in iter::once(&cell.exe).chain(&cell.runtime) {
        if member.contains('/') {
            return Some(format!(
                "member {} must be a top-level name",
                quoted(member)
            ));
        }
        if let Some(reason) = dx_deploy_tools::member_name_error(member) {
            return Some(reason);
        }
        if !members.insert(member) {
            return Some(format!("member {} is listed twice", quoted(member)));
        }
    }
    let mut notices = BTreeSet::new();
    for notice in &cell.notices {
        if notice.contains('/') {
            return Some(format!(
                "notice {} must be a top-level name",
                quoted(notice)
            ));
        }
        if let Some(reason) = dx_deploy_tools::member_name_error(notice) {
            return Some(reason);
        }
        if !notices.insert(notice) {
            return Some(format!("notice {} is listed twice", quoted(notice)));
        }
    }
    None
}

fn magic_format(bytes: &[u8]) -> &'static str {
    if bytes.starts_with(b"PK\x03\x04") {
        "zip"
    } else if bytes.starts_with(b"\x1f\x8b") {
        "tar.gz"
    } else {
        "unknown"
    }
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default()
}

fn sha256_file(path: &Path) -> Result<(String, u64), String> {
    let read_error = |error: io::Error| format!("cannot read {}: {error}", path.display());
    let digest = dx_digest::sha256_file_hex(path).map_err(read_error)?;
    let size = fs::metadata(path).map_err(read_error)?.len();
    Ok((digest, size))
}

fn container_for(os: &str) -> &'static str {
    match os {
        "linux" => "elf",
        "macos" => "macho",
        _ => "pe",
    }
}

fn clip(text: &str) -> String {
    if text.len() <= STDOUT_HEAD.saturating_add(STDOUT_TAIL) {
        return text.to_owned();
    }
    let mut head = STDOUT_HEAD;
    while !text.is_char_boundary(head) {
        head = head.saturating_sub(1);
    }
    let mut tail = text.len().saturating_sub(STDOUT_TAIL);
    while !text.is_char_boundary(tail) {
        tail = tail.saturating_add(1);
    }
    format!(
        "{}\n...\n{}",
        text.get(..head).unwrap_or(""),
        text.get(tail..).unwrap_or("")
    )
}

fn ran(
    runner: &dyn Runner,
    program: &Path,
    args: &[&str],
    cwd: &Path,
) -> Result<String, CellError> {
    let out = runner.run(program, args, cwd);
    if out.success {
        return Ok(out.stdout);
    }
    Err(CellError::Command {
        command: format!("{} {}", program.display(), args.join(" ")),
        stderr: out.stderr.trim().to_owned(),
        stdout: clip(out.stdout.trim()),
    })
}

fn starlark_string(text: &str) -> String {
    format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""))
}

fn rules_dx_override(checkout: &Path) -> String {
    format!(
        "local_path_override(\n    module_name = \"rules_dx\",\n    path = {},\n)\n{FROM_SOURCE}",
        starlark_string(&checkout.to_string_lossy()),
    )
}

fn consumer_module(init_module: &str, checkout: &Path) -> Result<String, CellError> {
    let mut kept = Vec::new();
    let mut in_module = false;
    for line in init_module.lines() {
        if line.starts_with("module(") {
            in_module = !line.trim_end().ends_with(')');
        } else if in_module {
            in_module = line.trim_end() != ")";
        } else {
            kept.push(line);
        }
    }
    let joined = kept.join("\n");
    let snippet = joined.trim();
    if snippet.matches("bazel_dep(name = \"rules_dx\", ").count() != 1 {
        return Err(CellError::SnippetRulesDx {
            snippet: snippet.to_owned(),
        });
    }
    if snippet.contains("local_path_override(") {
        return Err(CellError::SnippetOverride);
    }
    Ok(format!(
        "module(name = {})\n\n{}\n{}",
        starlark_string(CONSUMER_MODULE),
        snippet.trim_end(),
        rules_dx_override(checkout),
    ))
}

fn stage_consumer(
    consumer: &Consumer,
    exe: &Path,
    work: &Path,
    windows: bool,
    runner: &dyn Runner,
) -> Result<PathBuf, CellError> {
    stage_consumer_in(consumer, exe, work, windows, runner)
        .map_err(|error| CellError::Stage(Box::new(error)))
}

fn stage_consumer_in(
    consumer: &Consumer,
    exe: &Path,
    work: &Path,
    windows: bool,
    runner: &dyn Runner,
) -> Result<PathBuf, CellError> {
    let dir = work.join(CONSUMER_DIR);
    if dir.starts_with(&consumer.checkout) {
        return Err(CellError::InsideCheckout {
            checkout: consumer.checkout.clone(),
            dir,
        });
    }
    if dir.exists() {
        fs::remove_dir_all(&dir).map_err(|source| CellError::Clear {
            path: dir.clone(),
            source,
        })?;
    }
    path_io::create_dir_all(&dir)?;
    let copy = |from: PathBuf, relative: &str| {
        let target = dir.join(relative);
        if let Some(parent) = target.parent() {
            path_io::create_dir_all(parent)?;
        }
        fs::copy(&from, target)
            .map(drop)
            .map_err(|source| CellError::Copy { from, source })
    };
    let workspace = dir.to_string_lossy().into_owned();
    let mut init = vec![
        "init",
        "--apply",
        "--no-generate",
        "--workspace",
        &workspace,
    ];
    for id in &consumer.accept_licenses {
        init.extend(["--accept-license", id.as_str()]);
    }
    drop(ran(runner, exe, &init, &dir)?);
    let module_path = dir.join("MODULE.bazel");
    let written = path_io::read_to_string(&module_path).map_err(CellError::InitWroteNoModule)?;
    let module = consumer_module(&written, &consumer.checkout)?;
    path_io::write_scratch(&module_path, module.as_bytes())?;
    path_io::create_dir_all(&dir.join("config"))?;
    path_io::write_scratch(
        &dir.join("config/BUILD.bazel"),
        CONSUMER_CONFIG_BUILD.as_bytes(),
    )?;
    for (source, dest) in CONSUMER_FILES {
        copy(consumer.template.join(source), dest)?;
    }
    copy(consumer.checkout.join(".bazelversion"), ".bazelversion")?;
    if windows {
        let rc_path = dir.join(".bazelrc");
        let mut text = fs::read_to_string(&rc_path).unwrap_or_default();
        if !text.is_empty() && !text.ends_with('\n') {
            text.push('\n');
        }
        text.push_str(WINDOWS_BAZELRC);
        path_io::write_scratch(&rc_path, text.as_bytes())?;
    }
    drop(ran(runner, exe, &["generate", "--apply"], &dir)?);
    Ok(dir)
}

fn version_check(runner: &dyn Runner, exe: &Path, cwd: &Path, version: &str) -> Result<(), String> {
    let stdout = ran(runner, exe, &["--version"], cwd).map_err(|error| error.to_string())?;
    if stdout.contains(version) {
        return Ok(());
    }
    Err(format!(
        "version printed {}, want it to contain {}",
        quoted(stdout.trim()),
        quoted(version)
    ))
}

fn parse_identity(text: &str) -> BTreeMap<String, String> {
    text.lines()
        .filter_map(|line| line.split_once(": "))
        .map(|(key, value)| (key.to_owned(), value.to_owned()))
        .collect()
}

#[cfg(unix)]
fn installed_mode(path: &Path) -> Option<u32> {
    use std::os::unix::fs::PermissionsExt as _;
    fs::metadata(path)
        .ok()
        .map(|meta| meta.permissions().mode() & 0o7777)
}

#[cfg(not(unix))]
fn installed_mode(_path: &Path) -> Option<u32> {
    Some(0o755)
}

fn note_layout(
    cell: &Cell,
    listing: &[(String, u32, String)],
    exe: &Path,
    verdicts: &mut Verdicts,
) {
    let have: BTreeSet<String> = listing
        .iter()
        .map(|&(ref entry, _, _)| entry.clone())
        .collect();
    let want: BTreeSet<String> = ["LICENSE", "NOTICE", "IDENTITY.txt", cell.exe.as_str()]
        .into_iter()
        .chain(cell.runtime.iter().map(String::as_str))
        .map(str::to_owned)
        .chain(
            cell.notices
                .iter()
                .map(|notice| format!("notices/{notice}")),
        )
        .collect();
    verdicts.note(
        "members",
        if have == want {
            Ok(())
        } else {
            Err(format!(
                "missing {}, unexpected {}",
                quoted_list(want.difference(&have)),
                quoted_list(have.difference(&want))
            ))
        },
    );
    let mut wrong: Vec<String> = listing
        .iter()
        .filter(|&&(ref name, mode, _)| mode != if *name == cell.exe { 0o755 } else { 0o644 })
        .map(|&(ref name, mode, _)| format!("{name} has mode {mode:o}"))
        .collect();
    if have.contains(cell.exe.as_str()) && installed_mode(exe) != Some(0o755) {
        wrong.push(format!("extracted {} is not mode 755", cell.exe));
    }
    verdicts.note(
        "mode",
        if wrong.is_empty() {
            Ok(())
        } else {
            Err(wrong.join("; "))
        },
    );
}

fn note_binary(
    inputs: &QualifyInputs,
    install: &Path,
    exe: &Path,
    verdicts: &mut Verdicts,
    binary: &mut BinaryFacts,
) {
    let cell = &inputs.cell;
    let identity =
        parse_identity(&fs::read_to_string(install.join("IDENTITY.txt")).unwrap_or_default());
    let mismatched: Vec<String> = [
        ("name", &cell.name),
        ("arch", &cell.machine),
        ("os", &cell.os),
    ]
    .into_iter()
    .filter(|&(key, want)| identity.get(key) != Some(want))
    .map(|(key, want)| {
        format!(
            "IDENTITY {key} is {}, want {}",
            quoted_option(identity.get(key)),
            quoted(want)
        )
    })
    .collect();
    verdicts.note(
        "identity",
        if mismatched.is_empty() {
            Ok(())
        } else {
            Err(mismatched.join("; "))
        },
    );
    let inspected = fs::read(exe)
        .map_err(|error| format!("cannot read {}: {error}", cell.exe))
        .and_then(|bytes| {
            binary.sha256 = dx_digest::sha256_hex(&bytes);
            binary.bytes = len_u64(bytes.len());
            dx_binfmt::inspect(&bytes).map_err(|error| error.to_string())
        })
        .and_then(|found| match <[dx_binfmt::Image; 1]>::try_from(found) {
            Ok([only]) => Ok(only),
            Err(rest) => Err(format!("want one image, found {}", rest.len())),
        });
    if let Ok(ref parsed) = inspected {
        parsed.format.name().clone_into(&mut binary.format);
        binary.machine.clone_from(&parsed.machine);
        binary.abi = parsed.abi.name();
        binary.needed.clone_from(&parsed.needed);
    }
    verdicts.note(
        "binary",
        inspected
            .as_ref()
            .map_err(String::clone)
            .and_then(|parsed| {
                let want = container_for(&cell.os);
                if parsed.format.name() != want {
                    return Err(format!("container {}, want {want}", parsed.format.name()));
                }
                if parsed.machine != cell.machine {
                    return Err(format!("machine {}, want {}", parsed.machine, cell.machine));
                }
                Ok(())
            }),
    );
    verdicts.note(
        "imports",
        inspected
            .map_err(|error| format!("no image: {error}"))
            .and_then(|parsed| {
                let missing: Vec<&String> = parsed
                    .needed
                    .iter()
                    .filter(|needed| !import_allowed(&cell.os, needed, &cell.runtime))
                    .collect();
                if missing.is_empty() {
                    Ok(())
                } else {
                    Err(format!(
                        "not shipped and not a system import: {}",
                        quoted_list(missing)
                    ))
                }
            }),
    );
}

fn note_digests(
    inputs: &QualifyInputs,
    archive: &ArchiveFacts,
    readable: Result<(), String>,
    verdicts: &mut Verdicts,
) {
    let mut sidecar = inputs.archive.clone().into_os_string();
    sidecar.push(".sha256");
    verdicts.note(
        "digest",
        readable.and_then(|()| {
            let text = fs::read_to_string(&sidecar)
                .map_err(|error| format!("cannot read the .sha256 sidecar: {error}"))?;
            let first_word = text.split_whitespace().next().unwrap_or_default();
            let listed = first_word.strip_prefix('\\').unwrap_or(first_word);
            if listed == archive.sha256 {
                Ok(())
            } else {
                Err(format!(
                    "sidecar lists {}, archive is {}",
                    quoted(listed),
                    archive.sha256
                ))
            }
        }),
    );
    verdicts.note(
        "determinism",
        sha256_file(&inputs.rebuild)
            .and_then(|(rebuilt, _)| {
                if rebuilt == archive.sha256 {
                    Ok(())
                } else {
                    Err(format!(
                        "rebuild is {rebuilt}, archive is {}; {}",
                        archive.sha256,
                        differing_members(inputs)
                    ))
                }
            })
            .and_then(|()| inputs.symbols.as_ref().map_or(Ok(()), symbols_match)),
    );
}

fn installed_checks(
    inputs: &QualifyInputs,
    listing: &[(String, u32, String)],
    runner: &dyn Runner,
    verdicts: &mut Verdicts,
    binary: &mut BinaryFacts,
) {
    let cell = &inputs.cell;
    let install = inputs.work.join(INSTALL_DIR);
    let exe = install.join(&cell.exe);
    note_layout(cell, listing, &exe, verdicts);
    note_binary(inputs, &install, &exe, verdicts, binary);
    verdicts.note(
        "run",
        ran(runner, &exe, &["help"], &install)
            .map_err(|error| error.to_string())
            .and_then(|_| version_check(runner, &exe, &install, &inputs.version)),
    );
    let moved = inputs.work.join(MOVED_DIR);
    let renamed = rename_with_retry(&install, &moved, RENAME_ATTEMPTS, RENAME_BACKOFF)
        .map_err(|error| format!("cannot move the install: {error}"));
    let home = if renamed.is_ok() { moved } else { install };
    let moved_exe = home.join(&cell.exe);
    verdicts.note(
        "relocate",
        renamed.and_then(|()| version_check(runner, &moved_exe, &home, &inputs.version)),
    );
    let Some(ref consumer) = inputs.consumer else {
        verdicts.0.push(Check {
            detail: "no --consumer".to_owned(),
            name: "consumer".to_owned(),
            verdict: Verdict::Skipped,
        });
        return;
    };
    verdicts.note(
        "consumer",
        stage_consumer(
            consumer,
            &moved_exe,
            &inputs.work,
            cell.os == "windows",
            runner,
        )
        .map_err(|error| error.to_string())
        .and_then(|dir| {
            [
                vec!["build", "//..."],
                vec!["test", "//..."],
                vec!["check", "//..."],
            ]
            .into_iter()
            .try_for_each(|args| {
                ran(runner, &moved_exe, &args, &dir)
                    .map(drop)
                    .map_err(|error| error.to_string())
            })
        }),
    );
}

fn rename_with_retry(
    from: &Path,
    to: &Path,
    attempts: u32,
    first_backoff: Duration,
) -> io::Result<()> {
    let mut backoff = first_backoff;
    let mut attempt = 1_u32;
    loop {
        match fs::rename(from, to) {
            Err(_) if attempt < attempts && !to.exists() => {
                thread::sleep(backoff);
                backoff = backoff.saturating_mul(2);
                attempt = attempt.saturating_add(1);
            }
            result => return result,
        }
    }
}

fn differing_members(inputs: &QualifyInputs) -> String {
    let list = |archive: &Path, dir: &str| {
        dx_deploy_tools::archive_extract(archive, &inputs.work.join(dir))
            .map_err(|error| format!("cannot extract {}: {error}", archive.display()))
    };
    let (first, second) = match (
        list(&inputs.archive, "determinism-archive"),
        list(&inputs.rebuild, "determinism-rebuild"),
    ) {
        (Ok(first_list), Ok(second_list)) => (first_list, second_list),
        (Err(error), _) | (_, Err(error)) => return error,
    };
    let mut names = Vec::new();
    for &(ref member, mode, ref digest) in &first {
        match second.iter().find(|&&(ref other, _, _)| other == member) {
            None => names.push(format!("{member} (missing from rebuild)")),
            Some(&(_, other_mode, ref other)) if other != digest || other_mode != mode => {
                names.push(member.clone());
            }
            Some(_) => {}
        }
    }
    for &(ref member, _, _) in &second {
        if !first.iter().any(|&(ref other, _, _)| other == member) {
            names.push(format!("{member} (only in rebuild)"));
        }
    }
    if names.is_empty() {
        "all members match, so the archive framing differs".to_owned()
    } else {
        format!("differing members: {}", names.join(", "))
    }
}

fn symbols_match(symbols: &Symbols) -> Result<(), String> {
    let (first, _) = sha256_file(&symbols.archive)?;
    let (second, _) = sha256_file(&symbols.rebuild)?;
    if first == second {
        Ok(())
    } else {
        Err(format!(
            "symbols rebuild is {second}, symbols archive is {first}"
        ))
    }
}

fn qualify(inputs: &QualifyInputs, runner: &dyn Runner) -> CellRecord {
    let cell = &inputs.cell;
    let mut verdicts = Verdicts(Vec::new());
    let archive_bytes = fs::read(&inputs.archive)
        .map_err(|error| format!("cannot read {}: {error}", inputs.archive.display()));
    let archive_name = file_name(&inputs.archive);
    let archive = ArchiveFacts {
        bytes: archive_bytes.as_ref().map_or(0, |raw| len_u64(raw.len())),
        name: archive_name.clone(),
        sha256: archive_bytes
            .as_ref()
            .map(|raw| dx_digest::sha256_hex(raw))
            .unwrap_or_default(),
    };
    verdicts.note(
        "format",
        archive_bytes
            .as_ref()
            .map_err(String::clone)
            .and_then(|raw| {
                let found = magic_format(raw);
                if found != cell.format {
                    return Err(format!("archive is {found}, want {}", cell.format));
                }
                if archive_name != cell.archive_name() {
                    return Err(format!(
                        "archive is named {archive_name}, want {}",
                        cell.archive_name()
                    ));
                }
                Ok(())
            }),
    );
    note_digests(
        inputs,
        &archive,
        archive_bytes.as_ref().map(drop).map_err(String::clone),
        &mut verdicts,
    );
    let extracted =
        dx_deploy_tools::archive_extract(&inputs.archive, &inputs.work.join(INSTALL_DIR))
            .map_err(|error| format!("cannot extract: {error}"));
    verdicts.note(
        "extract",
        extracted.as_ref().map(drop).map_err(String::clone),
    );
    let mut binary = BinaryFacts::default();
    let members = if let Ok(ref listing) = extracted {
        installed_checks(inputs, listing, runner, &mut verdicts, &mut binary);
        listing
            .iter()
            .map(|&(ref member, mode, ref digest)| Member {
                mode,
                name: member.clone(),
                sha256: digest.clone(),
            })
            .collect()
    } else {
        for blocked in &CHECKS[4..] {
            verdicts.note(blocked, Err("blocked: extract failed".to_owned()));
        }
        Vec::new()
    };
    let result = if verdicts.0.iter().all(|check| check.verdict == Verdict::Ok) {
        Verdict::Ok
    } else {
        Verdict::Failed
    };
    CellRecord {
        archive,
        binary,
        cell: cell.name.clone(),
        checks: verdicts.0,
        job: inputs.job.clone(),
        members,
        result,
        run_id: inputs.run_id.clone(),
        runner: RunnerFacts {
            arch: inputs.runner_arch.clone(),
            os: inputs.runner_os.clone(),
        },
        schema: RECORD_SCHEMA.to_owned(),
        sha: inputs.sha.clone(),
        version: inputs.version.clone(),
        workflow_ref: inputs.workflow_ref.clone(),
        workflow_sha: inputs.workflow_sha.clone(),
    }
}

fn record_errors(
    cell: &Cell,
    record: &CellRecord,
    archives: &Path,
    expected: &Expected,
) -> Vec<String> {
    let mut errors = Vec::new();
    let pairs = [
        ("sha", &record.sha, &expected.sha),
        ("version", &record.version, &expected.version),
        ("workflow_ref", &record.workflow_ref, &expected.workflow_ref),
        ("runner os", &record.runner.os, &cell.os),
        ("runner arch", &record.runner.arch, &cell.machine),
        ("binary machine", &record.binary.machine, &cell.machine),
        ("archive name", &record.archive.name, &cell.archive_name()),
    ];
    for (field, have, want) in pairs {
        if have != want {
            errors.push(format!(
                "{field} is {}, want {}",
                quoted(have),
                quoted(want)
            ));
        }
    }
    match sha256_file(&archives.join(&record.archive.name)) {
        Ok((sha256, bytes)) if sha256 == record.archive.sha256 && bytes == record.archive.bytes => {
        }
        Ok((sha256, _)) => errors.push(format!(
            "archive {} hashes to {sha256}, record says {}",
            record.archive.name, record.archive.sha256
        )),
        Err(error) => errors.push(error),
    }
    let names: Vec<&str> = record
        .checks
        .iter()
        .map(|check| check.name.as_str())
        .collect();
    if names != CHECKS {
        errors.push(format!(
            "checks are {}, want {}",
            quoted_list(&names),
            quoted_list(CHECKS)
        ));
    }
    for check in record
        .checks
        .iter()
        .filter(|check| check.verdict != Verdict::Ok)
    {
        errors.push(format!(
            "check {} is {}: {}",
            check.name,
            check.verdict.as_str(),
            check.detail
        ));
    }
    if record.result != Verdict::Ok {
        errors.push(format!("result is {}", record.result.as_str()));
    }
    errors
}

fn read_record(path: &Path) -> Result<CellRecord, CellError> {
    let text = path_io::read_to_string(path)?;
    let record: CellRecord =
        serde_json::from_str(&text).map_err(|source| CellError::RecordJson {
            path: path.to_path_buf(),
            source,
        })?;
    if record.schema != RECORD_SCHEMA {
        return Err(CellError::RecordSchema {
            path: path.to_path_buf(),
            schema: record.schema,
        });
    }
    Ok(record)
}

/// Verifies every matrix cell against its record and archive.
#[inline]
#[must_use]
pub fn verify_each(
    matrix: &[Cell],
    records: &Path,
    archives: &Path,
    expected: &Expected,
) -> Verification {
    let mut cells: Vec<CellOutcome> = matrix
        .iter()
        .map(|cell| CellOutcome {
            cell: cell.name.clone(),
            reasons: Vec::new(),
            record: None,
        })
        .collect();
    let mut stray = Vec::new();
    let mut paths: Vec<PathBuf> = match fs::read_dir(records) {
        Ok(entries) => entries
            .filter_map(|entry| entry.ok().map(|found| found.path()))
            .filter(|path| path.extension().is_some_and(|ext| ext == "json"))
            .filter(|path| !path.to_string_lossy().ends_with(".spdx.json"))
            .collect(),
        Err(error) => {
            stray.push(format!(
                "cannot read records {}: {error}",
                records.display()
            ));
            Vec::new()
        }
    };
    paths.sort();
    for path in paths {
        let record = match read_record(&path) {
            Ok(parsed) => parsed,
            Err(error) => {
                stray.push(error.to_string());
                continue;
            }
        };
        let Some((outcome, matching)) = cells
            .iter_mut()
            .zip(matrix)
            .find(|&(_, candidate)| candidate.name == record.cell)
        else {
            stray.push(format!(
                "record {}: unknown cell {}",
                path.display(),
                quoted(&record.cell)
            ));
            continue;
        };
        if outcome.record.is_some() {
            outcome
                .reasons
                .push(format!("duplicate record {}", path.display()));
            continue;
        }
        outcome
            .reasons
            .extend(record_errors(matching, &record, archives, expected));
        outcome.record = Some(record);
    }
    for outcome in cells.iter_mut().filter(|outcome| outcome.record.is_none()) {
        outcome.reasons.push("no record".to_owned());
    }
    Verification { cells, stray }
}

/// Verifies the matrix and returns every record, or all rejection messages.
///
/// # Errors
///
/// Returns the rejection messages when any cell fails verification.
#[inline]
pub fn verify(
    matrix: &[Cell],
    records: &Path,
    archives: &Path,
    expected: &Expected,
) -> Result<Vec<CellRecord>, Vec<String>> {
    let verification = verify_each(matrix, records, archives, expected);
    if verification.ok() {
        return Ok(verification
            .cells
            .into_iter()
            .filter_map(|outcome| outcome.record)
            .collect());
    }
    let mut errors = verification.stray;
    for outcome in &verification.cells {
        errors.extend(
            outcome
                .reasons
                .iter()
                .map(|reason| format!("cell {}: {reason}", outcome.cell)),
        );
    }
    Err(errors)
}

fn parse_flags<'args>(
    args: &'args [String],
    required: &[&str],
    optional: &[&str],
) -> Result<BTreeMap<&'args str, &'args str>, CellError> {
    let mut flags = BTreeMap::new();
    let mut rest = args;
    while let &[ref head, ref tail @ ..] = rest {
        let Some(name) = head
            .strip_prefix("--")
            .filter(|name| required.contains(name) || optional.contains(name))
        else {
            return Err(CellError::UnknownArgument { flag: head.clone() });
        };
        let &[ref value, ref after @ ..] = tail else {
            return Err(CellError::NeedsValue { flag: head.clone() });
        };
        if flags.insert(name, value.as_str()).is_some() {
            return Err(CellError::GivenTwice { flag: head.clone() });
        }
        rest = after;
    }
    if let Some(missing) = required.iter().find(|name| !flags.contains_key(*name)) {
        return Err(CellError::MissingFlag {
            name: (*missing).to_owned(),
        });
    }
    Ok(flags)
}

fn flag(flags: &BTreeMap<&str, &str>, name: &str) -> String {
    flags.get(name).copied().unwrap_or_default().to_owned()
}

fn read_matrix(path: &str) -> Result<Vec<Cell>, CellError> {
    parse_matrix(&path_io::read_to_string(Path::new(path))?)
}

fn parse_qualify_args(
    args: &[String],
    runner_os: &str,
    runner_arch: &str,
) -> Result<(QualifyInputs, PathBuf), CellError> {
    let flags = parse_flags(
        args,
        &[
            "matrix",
            "cell",
            "archive",
            "rebuild",
            "work",
            "sha",
            "version",
            "workflow-ref",
            "workflow-sha",
            "run-id",
            "job",
            "out",
        ],
        &[
            "consumer",
            "checkout",
            "accept-licenses",
            "symbols",
            "symbols-rebuild",
        ],
    )?;
    let symbols = match (flags.get("symbols"), flags.get("symbols-rebuild")) {
        (Some(archive), Some(rebuild)) => Some(Symbols {
            archive: PathBuf::from(*archive),
            rebuild: PathBuf::from(*rebuild),
        }),
        (Some(_), None) => {
            return Err(CellError::FlagRequires {
                flag: "symbols",
                requires: "symbols-rebuild",
            });
        }
        (None, Some(_)) => {
            return Err(CellError::FlagRequires {
                flag: "symbols-rebuild",
                requires: "symbols",
            });
        }
        (None, None) => None,
    };
    let accept_licenses = match flags.get("accept-licenses") {
        Some(list) => parse_license_ids(list)?,
        None => Vec::new(),
    };
    let consumer = match (flags.get("consumer"), flags.get("checkout")) {
        (Some(template), Some(checkout)) => Some(Consumer {
            accept_licenses,
            checkout: PathBuf::from(*checkout),
            template: PathBuf::from(*template),
        }),
        (Some(_), None) => {
            return Err(CellError::FlagRequires {
                flag: "consumer",
                requires: "checkout",
            });
        }
        (None, Some(_)) => {
            return Err(CellError::FlagRequires {
                flag: "checkout",
                requires: "consumer",
            });
        }
        (None, None) if flags.contains_key("accept-licenses") => {
            return Err(CellError::FlagRequires {
                flag: "accept-licenses",
                requires: "consumer",
            });
        }
        (None, None) => None,
    };
    let name = flag(&flags, "cell");
    let cell = read_matrix(&flag(&flags, "matrix"))?
        .into_iter()
        .find(|candidate| candidate.name == name)
        .ok_or(CellError::UnknownCell { name })?;
    let inputs = QualifyInputs {
        archive: PathBuf::from(flag(&flags, "archive")),
        cell,
        consumer,
        job: flag(&flags, "job"),
        rebuild: PathBuf::from(flag(&flags, "rebuild")),
        run_id: flag(&flags, "run-id"),
        runner_arch: runner_arch.to_owned(),
        runner_os: runner_os.to_owned(),
        sha: flag(&flags, "sha"),
        symbols,
        version: flag(&flags, "version"),
        work: PathBuf::from(flag(&flags, "work")),
        workflow_ref: flag(&flags, "workflow-ref"),
        workflow_sha: flag(&flags, "workflow-sha"),
    };
    Ok((inputs, PathBuf::from(flag(&flags, "out"))))
}

fn parse_license_ids(list: &str) -> Result<Vec<String>, CellError> {
    list.split(',')
        .map(|raw| {
            let id = raw.trim();
            if id.is_empty() {
                Err(CellError::EmptyLicenseId {
                    list: list.to_owned(),
                })
            } else {
                Ok(id.to_owned())
            }
        })
        .collect()
}

fn parse_verify_args(args: &[String]) -> Result<VerifyArgs, CellError> {
    let flags = parse_flags(
        args,
        &[
            "matrix",
            "records",
            "archives",
            "sha",
            "version",
            "workflow-ref",
        ],
        &[],
    )?;
    Ok(VerifyArgs {
        archives: PathBuf::from(flag(&flags, "archives")),
        expected: Expected {
            sha: flag(&flags, "sha"),
            version: flag(&flags, "version"),
            workflow_ref: flag(&flags, "workflow-ref"),
        },
        matrix: read_matrix(&flag(&flags, "matrix"))?,
        records: PathBuf::from(flag(&flags, "records")),
    })
}

/// Parses `qualify` arguments, qualifies the cell, and writes the record.
///
/// # Errors
///
/// Returns an error when the arguments are invalid or the record cannot be written.
#[inline]
pub fn qualify_main(args: &[String], runner: &dyn Runner) -> Result<CellRecord, CellError> {
    let (inputs, out) = parse_qualify_args(args, OS, ARCH)?;
    let record = qualify(&inputs, runner);
    path_io::write_scratch(&out, record.render()?.as_bytes())?;
    Ok(record)
}

/// Renders a verification as text, one line per outcome.
#[inline]
#[must_use]
pub fn render_verification(verification: &Verification) -> String {
    let mut lines: Vec<String> = Vec::new();
    for outcome in &verification.cells {
        match outcome.record.as_ref().filter(|_| outcome.qualified()) {
            Some(record) => lines.push(format!(
                "{} qualified {} sha256 {} sha {} version {} job {} run {}\n",
                record.cell,
                record.archive.name,
                record.archive.sha256,
                record.sha,
                record.version,
                record.job,
                record.run_id
            )),
            None => {
                lines.push(format!("{} rejected\n", outcome.cell));
                for reason in &outcome.reasons {
                    lines.push(format!("  {reason}\n"));
                }
            }
        }
    }
    for problem in &verification.stray {
        lines.push(format!("stray: {problem}\n"));
    }
    lines.concat()
}

/// Parses `verify` arguments and verifies the matrix, returning success and the report.
///
/// # Errors
///
/// Returns an error when the arguments or the matrix are invalid.
#[inline]
pub fn verify_main(args: &[String]) -> Result<(bool, String), CellError> {
    let parsed = parse_verify_args(args)?;
    let verification = verify_each(
        &parsed.matrix,
        &parsed.records,
        &parsed.archives,
        &parsed.expected,
    );
    Ok((verification.ok(), render_verification(&verification)))
}

fn printed_version(stdout: &str) -> Result<String, CellError> {
    stdout
        .lines()
        .find_map(|line| line.strip_prefix("dx "))
        .map(|rest| rest.trim().to_owned())
        .filter(|version| !version.is_empty())
        .ok_or_else(|| CellError::NoVersionLine {
            stdout: stdout.trim().to_owned(),
        })
}

/// Runs `--version` on the executable and returns the printed version.
///
/// # Errors
///
/// Returns an error when the arguments are invalid, the run fails, or no version line is printed.
#[inline]
pub fn version_main(args: &[String], runner: &dyn Runner) -> Result<String, CellError> {
    let flags = parse_flags(args, &["exe"], &[])?;
    let stdout = ran(
        runner,
        Path::new(&flag(&flags, "exe")),
        &["--version"],
        Path::new("."),
    )?;
    printed_version(&stdout)
}

#[cfg(test)]
#[path = "cell_tests.rs"]
pub(in crate) mod tests;
