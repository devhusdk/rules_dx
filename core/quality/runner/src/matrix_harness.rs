//! Matrix harness.
#![deny(clippy::indexing_slicing, clippy::string_slice)]

extern crate alloc;

use alloc::collections::BTreeMap;
use core::fmt::Write as _;
use core::time::Duration;
use dx_path::Resolver;
use dx_process_core::capture;
use quality_result::{decode_validated, proto};
use std::env;
use std::fs;
use std::path::Component;
use std::path::{Path, PathBuf};
use std::process;
use std::process::Command;

const CHILD_TIMEOUT: Duration = Duration::from_secs(3600);

/// Manifest env.
pub const MANIFEST_ENV: &str = "MATRIX_HARNESS_MANIFEST";

const MAX_DIFF_LINES: usize = 60;

const REQUEST_SCHEMA_VERSION: u32 = 1;

const SCRATCH_TOKEN: &str = "$SCRATCH";

const TEST_SRCDIR_ENV: &str = "TEST_SRCDIR";

const TEST_SRCDIR_TOKEN: &str = "$TEST_SRCDIR";

const TEST_TMPDIR_ENV: &str = "TEST_TMPDIR";

const TMPDIR_ENV: &str = "TMPDIR";

const UNDECLARED_ENV: &str = "TEST_UNDECLARED_OUTPUTS_DIR";

const UPDATE_ENV: &str = "UPDATE_EXPECT";

/// Harness error.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum HarnessError {
    /// Bad manifest.
    #[error("invalid manifest {path}: {detail}")]
    BadManifest {
        /// Path of the manifest.
        path: String,
        /// What went wrong.
        detail: String,
    },
    /// Bad print.
    #[error("printed result rejected: {detail}")]
    BadPrint {
        /// What went wrong.
        detail: String,
    },
    /// Bad result.
    #[error("result rejected: {detail}")]
    BadResult {
        /// What went wrong.
        detail: String,
    },
    /// Golden mismatch.
    #[error("golden snapshot mismatch for {name}")]
    GoldenMismatch {
        /// Name of the golden snapshot.
        name: String,
    },
    /// Invalid result.
    #[error("invalid result protobuf: {detail}")]
    InvalidResult {
        /// What went wrong.
        detail: String,
    },
    /// Missing env.
    #[error("missing environment {name}: {detail}")]
    MissingEnv {
        /// Name of the environment variable.
        name: String,
        /// What went wrong.
        detail: String,
    },
    /// Missing runfile.
    #[error("missing runfile {key}: {detail}")]
    MissingRunfile {
        /// Key of the runfile.
        key: String,
        /// What went wrong.
        detail: String,
    },
    /// No runfiles.
    #[error("no runfiles beside {binary}: {detail}")]
    NoRunfiles {
        /// Binary the runfiles were looked up beside.
        binary: String,
        /// What went wrong.
        detail: String,
    },
    /// Printer failed.
    #[error("printer failed: {detail}")]
    PrinterFailed {
        /// What went wrong.
        detail: String,
    },
    /// Runner failed.
    #[error("runner failed: {detail}")]
    RunnerFailed {
        /// What went wrong.
        detail: String,
    },
    /// Unreadable expected.
    #[error("cannot read expected file {path}: {detail}")]
    UnreadableExpected {
        /// Path of the expected file.
        path: String,
        /// What went wrong.
        detail: String,
    },
    /// Unwritable update.
    #[error("cannot stage snapshot update at {path}: {detail}")]
    UnwritableUpdate {
        /// Path of the snapshot update.
        path: String,
        /// What went wrong.
        detail: String,
    },
    /// Unwritable workdir.
    #[error("cannot create {path}: {detail}")]
    UnwritableWorkdir {
        /// Directory that could not be created.
        path: String,
        /// What went wrong.
        detail: String,
    },
}

/// Child output.
#[derive(Debug)]
pub struct ChildOutput {
    /// Status.
    pub status: String,
    /// Stderr.
    pub stderr: String,
    /// Stdout.
    pub stdout: Vec<u8>,
}

/// Env entry.
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EnvEntry {
    /// Key.
    pub key: String,
    /// Value.
    pub value: String,
}

/// Manifest.
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    /// Ambient files.
    #[serde(default)]
    pub ambient_files: BTreeMap<String, String>,
    /// Capability.
    pub capability: String,
    /// Drop messages.
    #[serde(default)]
    pub drop_messages: bool,
    /// Expected key.
    pub expected_key: String,
    /// Name.
    pub name: String,
    /// Printer key.
    pub printer_key: String,
    /// Producer.
    pub producer: String,
    /// Runner failure.
    #[serde(default)]
    pub runner_failure: bool,
    /// Runner key.
    pub runner_key: String,
    /// Siblings.
    pub siblings: Vec<Mapping>,
    /// Sources.
    pub sources: Vec<Mapping>,
    /// Stages.
    pub stages: Vec<ManifestStage>,
    /// Tools.
    #[serde(default)]
    pub tools: BTreeMap<String, ManifestTool>,
    /// Update file.
    pub update_file: String,
    /// Update hint.
    pub update_hint: String,
}

/// Manifest path tool.
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ManifestPathTool {
    /// Args.
    #[serde(default)]
    pub args: Vec<String>,
    /// Binary key.
    pub binary_key: String,
    /// Name.
    pub name: String,
}

/// Manifest stage.
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ManifestStage {
    /// Classes.
    pub classes: Vec<String>,
    /// Sources.
    pub sources: Vec<String>,
    /// Tool.
    pub tool: String,
}

/// Manifest tool.
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ManifestTool {
    /// Args.
    #[serde(default)]
    pub args: Vec<String>,
    /// Binary key.
    #[serde(default)]
    pub binary_key: Option<String>,
    /// Config.
    #[serde(default)]
    pub config: Option<String>,
    /// Dialect.
    #[serde(default)]
    pub dialect: Option<String>,
    /// Edition.
    #[serde(default)]
    pub edition: Option<String>,
    /// Env.
    #[serde(default)]
    pub env: Vec<EnvEntry>,
    /// Files.
    #[serde(default)]
    pub files: Vec<ToolFile>,
    /// Path tools.
    #[serde(default)]
    pub path_tools: Vec<ManifestPathTool>,
    /// Upstream keys.
    #[serde(default)]
    pub upstream_keys: Vec<String>,
}

/// Mapping.
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Mapping {
    /// Key.
    pub key: String,
    /// Workspace.
    pub workspace: String,
}

struct Paths {
    out_pb: PathBuf,
    request: PathBuf,
    scratch_parent: PathBuf,
}

#[derive(serde::Serialize)]
struct Request<'a> {
    capability: &'a str,
    producer: &'a str,
    resolves: Vec<RequestMapping>,
    schema_version: u32,
    scratch_parent: String,
    siblings: Vec<RequestMapping>,
    sources: Vec<RequestMapping>,
    stages: Vec<RequestStage<'a>>,
    tools: BTreeMap<&'a str, RequestTool>,
}

#[derive(serde::Serialize)]
struct RequestEnv {
    key: String,
    value: String,
}

#[derive(serde::Serialize)]
struct RequestMapping {
    exec: String,
    workspace: String,
}

#[derive(serde::Serialize)]
struct RequestPathTool {
    #[serde(skip_serializing_if = "Vec::is_empty")]
    args: Vec<String>,
    binary: String,
    name: String,
}

#[derive(serde::Serialize)]
struct RequestStage<'a> {
    classes: &'a [String],
    sources: &'a [String],
    tool: &'a str,
}

#[derive(serde::Serialize)]
struct RequestTool {
    #[serde(skip_serializing_if = "Vec::is_empty")]
    args: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    binary: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    config: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    dialect: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    edition: Option<String>,
    env: Vec<RequestEnv>,
    files: Vec<RequestToolFile>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    path_tools: Vec<RequestPathTool>,
    search_paths: Vec<String>,
    upstream: Vec<String>,
}

#[derive(serde::Serialize)]
struct RequestToolFile {
    exec: String,
    mirror_rel: String,
}

/// Resolved.
#[derive(Debug)]
pub struct Resolved {
    /// Expected.
    pub expected: PathBuf,
    /// Manifest.
    pub manifest: Manifest,
    /// Printer.
    pub printer: PathBuf,
    /// Runner.
    pub runner: PathBuf,
    /// Siblings.
    pub siblings: Vec<(String, PathBuf)>,
    /// Sources.
    pub sources: Vec<(String, PathBuf)>,
    /// Tools.
    pub tools: BTreeMap<String, ResolvedTool>,
}

/// Resolved tool.
#[derive(Debug)]
pub struct ResolvedTool {
    /// Binary.
    pub binary: Option<PathBuf>,
    /// Files.
    pub files: Vec<(String, PathBuf)>,
    /// Path tools.
    pub path_tools: Vec<(String, PathBuf, Vec<String>)>,
    /// Upstream.
    pub upstream: Vec<PathBuf>,
}

/// Tool file.
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ToolFile {
    /// Key.
    pub key: String,
    /// Mirror rel.
    pub mirror_rel: String,
}

fn body_rows(lines: &[&str], prefix: &str) -> usize {
    lines
        .iter()
        .filter(|line| line.starts_with(prefix) && line.split_whitespace().count() > 2)
        .count()
}

/// Build request.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn build_request(
    resolved: &Resolved,
    scratch_parent: &Path,
    test_srcdir: &str,
) -> Result<Vec<u8>, HarnessError> {
    let manifest = &resolved.manifest;
    let mut tools = BTreeMap::new();
    for (tool, entry) in &manifest.tools {
        let paths = resolved.tools.get(tool);
        let _unused = tools.insert(
            tool.as_str(),
            RequestTool {
                args: entry.args.clone(),
                binary: paths.and_then(|paths| paths.binary.as_deref()).map(display),
                config: entry.config.clone(),
                dialect: entry.dialect.clone(),
                edition: entry.edition.clone(),
                env: entry
                    .env
                    .iter()
                    .map(|env| RequestEnv {
                        key: env.key.clone(),
                        value: substitute_test_srcdir(&env.value, test_srcdir),
                    })
                    .collect(),
                files: paths
                    .map(|paths| paths.files.as_slice())
                    .unwrap_or_default()
                    .iter()
                    .map(|file| RequestToolFile {
                        exec: display(&file.1),
                        mirror_rel: file.0.clone(),
                    })
                    .collect(),
                path_tools: paths
                    .map(|paths| paths.path_tools.as_slice())
                    .unwrap_or_default()
                    .iter()
                    .map(|helper| RequestPathTool {
                        args: helper.2.clone(),
                        binary: display(&helper.1),
                        name: helper.0.clone(),
                    })
                    .collect(),
                search_paths: Vec::new(),
                upstream: paths
                    .map(|paths| paths.upstream.as_slice())
                    .unwrap_or_default()
                    .iter()
                    .map(|path| display(path))
                    .collect(),
            },
        );
    }
    let request = Request {
        capability: &manifest.capability,
        producer: &manifest.producer,
        resolves: Vec::new(),
        schema_version: REQUEST_SCHEMA_VERSION,
        scratch_parent: display(scratch_parent),
        siblings: request_mappings(&resolved.siblings),
        sources: request_mappings(&resolved.sources),
        stages: manifest
            .stages
            .iter()
            .map(|stage| RequestStage {
                classes: &stage.classes,
                sources: &stage.sources,
                tool: &stage.tool,
            })
            .collect(),
        tools,
    };
    serde_json::to_vec(&request).map_err(|error| HarnessError::UnwritableWorkdir {
        path: "request.json".to_owned(),
        detail: error.to_string(),
    })
}

fn capability_value(capability: &str) -> Option<i32> {
    match capability {
        "lint" => Some(proto::Capability::Lint as i32),
        "format" => Some(proto::Capability::Format as i32),
        "typecheck" => Some(proto::Capability::Typecheck as i32),
        _ => None,
    }
}

/// Check printed.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn check_printed(text: &str, stages: usize) -> Result<(), HarnessError> {
    let lines: Vec<&str> = text.split('\n').collect();
    let body: Vec<&str> = if text.ends_with('\n') {
        lines
            .get(..lines.len().saturating_sub(1))
            .unwrap_or_default()
            .to_vec()
    } else {
        return Err(HarnessError::BadPrint {
            detail: "print_result must end with newline".to_owned(),
        });
    };
    if body.is_empty() {
        return Err(HarnessError::BadPrint {
            detail: "empty print_result".to_owned(),
        });
    }
    let first = body.first().copied().unwrap_or_default();
    if !first.starts_with("producer //") {
        return Err(HarnessError::BadPrint {
            detail: format!(
                "first line must be producer: {}",
                first.chars().take(80).collect::<String>()
            ),
        });
    }
    if !matches!(
        body.get(1).copied(),
        Some("capability LINT" | "capability FORMAT" | "capability TYPECHECK")
    ) {
        return Err(HarnessError::BadPrint {
            detail: format!(
                "bad capability: {}",
                body.get(1)
                    .unwrap_or(&"")
                    .chars()
                    .take(80)
                    .collect::<String>()
            ),
        });
    }
    if header_count(&body, "stages")? != stages {
        return Err(HarnessError::BadPrint {
            detail: "stage count mismatch".to_owned(),
        });
    }
    if body_rows(&body, "stage ") != stages {
        return Err(HarnessError::BadPrint {
            detail: "stage rows mismatch".to_owned(),
        });
    }
    if !body
        .iter()
        .any(|line| line.starts_with("completed_rounds "))
    {
        return Err(HarnessError::BadPrint {
            detail: "missing completed_rounds".to_owned(),
        });
    }
    if !body.contains(&"convergence STABLE") {
        return Err(HarnessError::BadPrint {
            detail: "convergence must stay STABLE".to_owned(),
        });
    }
    if body_rows(&body, "initial ") != header_count(&body, "initial")? {
        return Err(HarnessError::BadPrint {
            detail: "initial rows vs header".to_owned(),
        });
    }
    if body_rows(&body, "terminal ") != header_count(&body, "terminal")? {
        return Err(HarnessError::BadPrint {
            detail: "terminal rows vs header".to_owned(),
        });
    }
    if body_rows(&body, "replacement ") != header_count(&body, "replacements")? {
        return Err(HarnessError::BadPrint {
            detail: "replacement rows vs header".to_owned(),
        });
    }
    Ok(())
}

fn compare_golden(resolved: &Resolved, name: &str, actual: &[u8]) -> Result<(), HarnessError> {
    let manifest_ref = &resolved.manifest;
    if env::var(UPDATE_ENV).as_deref() == Ok("1") {
        let staged = stage_update(actual, &manifest_ref.update_file)?;
        println!(
            "snapshot UPDATE_EXPECT: staged fresh actual at {}",
            display(&staged)
        );
        println!(
            "copy it to {}, then review before pinning.",
            manifest_ref.update_hint
        );
        println!("matrix PASS (updated): {name}");
        return Ok(());
    }
    let expected =
        fs::read(&resolved.expected).map_err(|error| HarnessError::UnreadableExpected {
            path: display(&resolved.expected),
            detail: error.to_string(),
        })?;
    if expected.as_slice() != actual {
        println!("{}", render_diff(&expected, actual));
        println!("--- actual:");
        println!("{}", String::from_utf8_lossy(actual));
        println!(
            "re-run with UPDATE_EXPECT=1 to stage the fresh golden (bazel test --test_env=UPDATE_EXPECT), then review before pinning."
        );
        return Err(HarnessError::GoldenMismatch {
            name: name.to_owned(),
        });
    }
    println!("matrix PASS: {name}");
    Ok(())
}

fn display(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

/// Drop messages.
#[must_use]
#[inline]
pub fn drop_messages(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for line in text.split_inclusive('\n') {
        let body = line.strip_suffix('\n').unwrap_or(line);
        let row = body.starts_with("initial ") || body.starts_with("terminal ");
        let kept = body.find(" fixable=").filter(|_| row).and_then(|at| {
            let flag = at + 1;
            let end = body.get(flag..)?.find(' ')?;
            body.get(..flag + end)
        });
        out.push_str(kept.unwrap_or(body));
        out.push_str(line.get(body.len()..).unwrap_or_default());
    }
    out
}

fn env_value(name: &str) -> Result<String, HarnessError> {
    env::var(name).map_err(|error| HarnessError::MissingEnv {
        name: name.to_owned(),
        detail: format!("the test environment must set it: {error}"),
    })
}

fn header_count(lines: &[&str], prefix: &str) -> Result<usize, HarnessError> {
    for line in lines {
        let parts: Vec<&str> = line.split_whitespace().collect();
        if let [name, value] = *parts.as_slice()
            && name == prefix
            && let Ok(count) = value.parse::<usize>()
        {
            return Ok(count);
        }
    }
    Err(HarnessError::BadPrint {
        detail: format!("missing header {prefix}"),
    })
}

fn invoked_exe() -> Result<PathBuf, HarnessError> {
    let argv0 = env::args().next().ok_or_else(|| HarnessError::NoRunfiles {
        binary: "the test executable".to_owned(),
        detail: "no argv[0]".to_owned(),
    })?;
    let path = PathBuf::from(argv0);
    if path.is_absolute() {
        return Ok(path);
    }
    env::current_dir()
        .map(|cwd| cwd.join(path))
        .map_err(|error| HarnessError::NoRunfiles {
            binary: "the test executable".to_owned(),
            detail: error.to_string(),
        })
}

fn lookup(resolver: &Resolver, key: &str) -> Result<PathBuf, HarnessError> {
    resolver
        .lookup_from(key, "")
        .map_err(|error| HarnessError::MissingRunfile {
            key: key.to_owned(),
            detail: error.to_string(),
        })
}

fn main() {
    if let Err(error) = run() {
        let text = error.to_string();
        if let Ok(dir) = env::var(UNDECLARED_ENV)
            && !dir.is_empty()
        {
            let path = PathBuf::from(dir).join("matrix_failure.txt");
            if let Err(write_error) = fs::write(&path, &text) {
                println!("cannot write {}: {write_error}", display(&path));
            }
        }
        println!("matrix FAIL: {}", printable_failure(&text));
        eprintln!("matrix FAIL: {}", printable_failure(&text));
        process::exit(1);
    }
}

/// Normalize scratch.
#[must_use]
#[inline]
pub fn normalize_scratch(text: &str, scratch_parent: &str) -> String {
    let flat = text.replace('\\', "/");
    let prefix = format!(
        "{}/",
        scratch_parent.replace('\\', "/").trim_end_matches('/')
    );
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    while let Some(found) = flat.get(at..).unwrap_or_default().find(&prefix) {
        let start = at + found;
        out.push_str(text.get(at..start).unwrap_or_default());
        out.push_str(SCRATCH_TOKEN);
        let after = start + prefix.len();
        let dir_end = flat
            .get(after..)
            .unwrap_or_default()
            .find('/')
            .map_or(flat.len(), |i| after + i);
        let path_end = flat
            .get(dir_end..)
            .unwrap_or_default()
            .find([' ', ':', '\n'])
            .map_or(flat.len(), |i| dir_end + i);
        out.push_str(flat.get(dir_end..path_end).unwrap_or_default());
        at = path_end;
    }
    out.push_str(text.get(at..).unwrap_or_default());
    out
}

/// Parse manifest.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn parse_manifest(bytes: &[u8], path: &str) -> Result<Manifest, HarnessError> {
    let manifest: Manifest =
        serde_json::from_slice(bytes).map_err(|error| HarnessError::BadManifest {
            path: path.to_owned(),
            detail: error.to_string(),
        })?;
    for field in [
        ("name", &manifest.name),
        ("producer", &manifest.producer),
        ("capability", &manifest.capability),
        ("update_file", &manifest.update_file),
        ("update_hint", &manifest.update_hint),
    ] {
        if field.1.is_empty() {
            return Err(HarnessError::BadManifest {
                path: path.to_owned(),
                detail: format!("empty manifest field {}", field.0),
            });
        }
    }
    Ok(manifest)
}

fn plant_ambient_files(
    parent: &Path,
    files: &BTreeMap<String, String>,
) -> Result<(), HarnessError> {
    for (rel, text) in files {
        let rel_path = Path::new(rel);
        let escapes = rel.is_empty()
            || rel.starts_with(['/', '\\'])
            || rel.as_bytes().get(1) == Some(&b':')
            || rel_path
                .components()
                .any(|part| !matches!(part, Component::Normal(_)));
        if escapes {
            return Err(HarnessError::BadManifest {
                path: "ambient_files".to_owned(),
                detail: format!("key {rel:?} must be a relative path without '..'"),
            });
        }
        let target = parent.join(rel_path);
        let written = target
            .parent()
            .map_or(Ok(()), fs::create_dir_all)
            .and_then(|()| fs::write(&target, text));
        written.map_err(|error| HarnessError::UnwritableWorkdir {
            path: display(&target),
            detail: error.to_string(),
        })?;
    }
    Ok(())
}

/// Printable failure.
#[inline]
#[must_use]
pub fn printable_failure(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        if ch == '\n' || ch == '\t' || !ch.is_control() {
            out.push(ch);
        } else {
            out.extend(ch.escape_default());
        }
    }
    out
}

/// Render diff.
#[must_use]
#[inline]
pub fn render_diff(expected: &[u8], actual: &[u8]) -> String {
    let expected_text = String::from_utf8_lossy(expected);
    let actual_text = String::from_utf8_lossy(actual);
    let mut expected_lines: Vec<&str> = expected_text.split('\n').collect();
    let mut actual_lines: Vec<&str> = actual_text.split('\n').collect();
    if expected_lines.last() == Some(&"") {
        let _unused = expected_lines.pop();
    }
    if actual_lines.last() == Some(&"") {
        let _unused = actual_lines.pop();
    }
    let mut prefix = 0;
    while prefix < expected_lines.len()
        && prefix < actual_lines.len()
        && expected_lines.get(prefix) == actual_lines.get(prefix)
    {
        prefix += 1;
    }
    let mut suffix = 0;
    while suffix < expected_lines.len() - prefix
        && suffix < actual_lines.len() - prefix
        && expected_lines.get(expected_lines.len() - 1 - suffix)
            == actual_lines.get(actual_lines.len() - 1 - suffix)
    {
        suffix += 1;
    }
    let expected_mid = expected_lines
        .get(prefix..expected_lines.len() - suffix)
        .unwrap_or_default();
    let actual_mid = actual_lines
        .get(prefix..actual_lines.len() - suffix)
        .unwrap_or_default();
    let mut out = String::from("--- expected\n+++ actual\n");
    let mut shown = 0;
    for (index, line) in expected_mid.iter().enumerate() {
        if shown >= MAX_DIFF_LINES {
            break;
        }
        let _unused = writeln!(out, "-{}: {line}", prefix + index + 1);
        shown += 1;
    }
    for (index, line) in actual_mid.iter().enumerate() {
        if shown >= MAX_DIFF_LINES {
            break;
        }
        let _unused = writeln!(out, "+{}: {line}", prefix + index + 1);
        shown += 1;
    }
    let hidden = (expected_mid.len() + actual_mid.len()).saturating_sub(shown);
    if hidden > 0 {
        let _unused = writeln!(out, "... {hidden} more differing lines");
    }
    out
}

fn request_mappings(mappings: &[(String, PathBuf)]) -> Vec<RequestMapping> {
    mappings
        .iter()
        .map(|mapping| RequestMapping {
            exec: display(&mapping.1),
            workspace: mapping.0.clone(),
        })
        .collect()
}

/// Resolve manifest.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn resolve_manifest(resolver: &Resolver, manifest: Manifest) -> Result<Resolved, HarnessError> {
    let runner = lookup(resolver, &manifest.runner_key)?;
    let printer = lookup(resolver, &manifest.printer_key)?;
    let expected = lookup(resolver, &manifest.expected_key)?;
    let mut sources = Vec::with_capacity(manifest.sources.len());
    for mapping in &manifest.sources {
        sources.push((mapping.workspace.clone(), lookup(resolver, &mapping.key)?));
    }
    let mut siblings = Vec::with_capacity(manifest.siblings.len());
    for mapping in &manifest.siblings {
        siblings.push((mapping.workspace.clone(), lookup(resolver, &mapping.key)?));
    }
    let mut tools = BTreeMap::new();
    for (tool, entry) in &manifest.tools {
        let binary = entry
            .binary_key
            .as_deref()
            .map(|key| lookup(resolver, key))
            .transpose()?;
        let mut files = Vec::with_capacity(entry.files.len());
        for file in &entry.files {
            files.push((file.mirror_rel.clone(), lookup(resolver, &file.key)?));
        }
        let mut upstream = Vec::with_capacity(entry.upstream_keys.len());
        for key in &entry.upstream_keys {
            upstream.push(lookup(resolver, key)?);
        }
        let mut path_tools = Vec::with_capacity(entry.path_tools.len());
        for helper in &entry.path_tools {
            path_tools.push((
                helper.name.clone(),
                lookup(resolver, &helper.binary_key)?,
                helper.args.clone(),
            ));
        }
        let _unused = tools.insert(
            tool.clone(),
            ResolvedTool {
                binary,
                files,
                path_tools,
                upstream,
            },
        );
    }
    Ok(Resolved {
        expected,
        manifest,
        printer,
        runner,
        siblings,
        sources,
        tools,
    })
}

fn run() -> Result<(), HarnessError> {
    let exe = match invoked_exe() {
        Ok(exe) => exe,
        Err(_) => env::current_exe().map_err(|error| HarnessError::NoRunfiles {
            binary: "the test executable".to_owned(),
            detail: error.to_string(),
        })?,
    };
    let resolver = Resolver::for_executable(&exe).map_err(|error| HarnessError::NoRunfiles {
        binary: display(&exe),
        detail: error.to_string(),
    })?;
    let key = env_value(MANIFEST_ENV)?;
    let manifest_path = lookup(&resolver, &key)?;
    let bytes = fs::read(&manifest_path).map_err(|error| HarnessError::BadManifest {
        path: display(&manifest_path),
        detail: error.to_string(),
    })?;
    let manifest = parse_manifest(&bytes, &display(&manifest_path))?;
    let name = manifest.name.clone();
    let plan = resolve_manifest(&resolver, manifest)?;
    let manifest_ref = &plan.manifest;
    let paths = work_paths()?;
    plant_ambient_files(&paths.scratch_parent, &manifest_ref.ambient_files)?;
    let request = build_request(&plan, &paths.scratch_parent, &test_srcdir(&resolver))?;
    fs::write(&paths.request, request).map_err(|error| HarnessError::UnwritableWorkdir {
        path: display(&paths.request),
        detail: error.to_string(),
    })?;
    let argv = [
        "--request".to_owned(),
        display(&paths.request),
        "--output".to_owned(),
        display(&paths.out_pb),
    ];
    let runner_out = run_child(&plan.runner, &argv, "runner")?;
    if manifest_ref.runner_failure {
        if runner_out.status.starts_with("exit 0") {
            return Err(HarnessError::RunnerFailed {
                detail: "runner exited 0 but the case expects a failure".to_owned(),
            });
        }
        let raw =
            runner_error_text(&runner_out.stderr).ok_or_else(|| HarnessError::RunnerFailed {
                detail: format!(
                    "runner {} without a quality_runner error: {}",
                    runner_out.status, runner_out.stderr
                ),
            })?;
        let normalized = normalize_scratch(&raw, &display(&paths.scratch_parent));
        return compare_golden(&plan, &name, normalized.as_bytes());
    }
    if !runner_out.status.starts_with("exit 0") {
        return Err(HarnessError::RunnerFailed {
            detail: format!("runner {}: {}", runner_out.status, runner_out.stderr),
        });
    }
    let printer_out = run_child(&plan.printer, &[display(&paths.out_pb)], "printer")?;
    if !printer_out.status.starts_with("exit 0") {
        return Err(HarnessError::PrinterFailed {
            detail: format!("printer {}: {}", printer_out.status, printer_out.stderr),
        });
    }
    let out_bytes = fs::read(&paths.out_pb).map_err(|error| HarnessError::InvalidResult {
        detail: format!("cannot read {}: {error}", display(&paths.out_pb)),
    })?;
    validate_result(&out_bytes, manifest_ref)?;
    let actual = String::from_utf8_lossy(&printer_out.stdout).into_owned();
    check_printed(&actual, manifest_ref.stages.len())?;
    if manifest_ref.drop_messages {
        return compare_golden(&plan, &name, drop_messages(&actual).as_bytes());
    }
    compare_golden(&plan, &name, &printer_out.stdout)
}

/// Run child.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn run_child(program: &Path, argv: &[String], role: &str) -> Result<ChildOutput, HarnessError> {
    let mut command = Command::new(program);
    let _unused = command.args(argv);
    let output = capture::run_captured(&mut command, CHILD_TIMEOUT).map_err(|error| {
        HarnessError::RunnerFailed {
            detail: format!("cannot launch {role} {}: {error}", program.display()),
        }
    })?;
    Ok(ChildOutput {
        status: status_text(output.code),
        stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
        stdout: output.stdout,
    })
}

fn runfiles_root(resolver: &Resolver) -> PathBuf {
    let source = resolver.source();
    if source.is_dir() {
        return source.to_path_buf();
    }
    source.parent().map(Path::to_path_buf).unwrap_or_default()
}

/// Runner error text.
#[must_use]
#[inline]
pub fn runner_error_text(stderr: &str) -> Option<String> {
    const MARKER: &str = "quality_runner: ";
    let line = stderr.lines().rev().find(|line| line.contains(MARKER))?;
    let (_, message) = line.rsplit_once(MARKER)?;
    Some(format!("{}\n", message.trim_end()))
}

/// Stage update.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn stage_update(actual: &[u8], update_file: &str) -> Result<PathBuf, HarnessError> {
    let dir = update_dir();
    fs::create_dir_all(&dir).map_err(|error| HarnessError::UnwritableUpdate {
        path: display(&dir),
        detail: error.to_string(),
    })?;
    let path = dir.join(update_file);
    fs::write(&path, actual).map_err(|error| HarnessError::UnwritableUpdate {
        path: display(&path),
        detail: error.to_string(),
    })?;
    Ok(path)
}

fn status_text(code: Option<i32>) -> String {
    match code {
        Some(code) => format!("exit {code}"),
        None => "terminated by signal".to_owned(),
    }
}

/// Substitute test srcdir.
#[must_use]
#[inline]
pub fn substitute_test_srcdir(value: &str, test_srcdir: &str) -> String {
    value.replace(TEST_SRCDIR_TOKEN, test_srcdir)
}

fn test_srcdir(resolver: &Resolver) -> String {
    match env::var(TEST_SRCDIR_ENV) {
        Ok(dir) if !dir.is_empty() => dir,
        Ok(_) | Err(_) => display(&runfiles_root(resolver)),
    }
}

fn update_dir() -> PathBuf {
    for name in [UNDECLARED_ENV, TMPDIR_ENV] {
        if let Ok(dir) = env::var(name)
            && !dir.is_empty()
        {
            return PathBuf::from(dir);
        }
    }
    PathBuf::from("/tmp")
}

/// Validate result.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn validate_result(bytes: &[u8], manifest: &Manifest) -> Result<(), HarnessError> {
    let result = decode_validated(bytes).map_err(|error| HarnessError::InvalidResult {
        detail: error.to_string(),
    })?;
    if !manifest.producer.is_empty() && result.producer != manifest.producer {
        return Err(HarnessError::BadResult {
            detail: format!(
                "producer {:?} does not match manifest {:?}",
                result.producer, manifest.producer
            ),
        });
    }
    match capability_value(&manifest.capability) {
        Some(want) if result.capability == want => {}
        Some(_) | None => {
            return Err(HarnessError::BadResult {
                detail: format!(
                    "capability {} does not match manifest {:?}",
                    result.capability, manifest.capability
                ),
            });
        }
    }
    if result.stages.len() != manifest.stages.len() {
        return Err(HarnessError::BadResult {
            detail: format!(
                "stages {} does not match manifest stages {}",
                result.stages.len(),
                manifest.stages.len()
            ),
        });
    }
    if result.convergence != proto::Convergence::Stable as i32 {
        return Err(HarnessError::BadResult {
            detail: format!("convergence {} is not STABLE", result.convergence),
        });
    }
    Ok(())
}

fn work_paths() -> Result<Paths, HarnessError> {
    let tmpdir = env_value(TEST_TMPDIR_ENV)?;
    let work = PathBuf::from(tmpdir).join("matrix_work");
    let scratch_parent = work.join("scratch");
    fs::create_dir_all(&scratch_parent).map_err(|error| HarnessError::UnwritableWorkdir {
        path: display(&scratch_parent),
        detail: error.to_string(),
    })?;
    Ok(Paths {
        out_pb: work.join("out.pb"),
        request: work.join("request.json"),
        scratch_parent,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use prost::Message as _;
    use quality_runner::request;
    use std::fs;

    #[test]
    fn ambient_files_parse_and_land_under_the_scratch_parent() {
        assert!(valid().ambient_files.is_empty());
        let manifest = parse_manifest(
            &skeleton(serde_json::json!({"ambient_files": {".shellcheckrc": "disable=all\n"}})),
            "skeleton",
        )
        .expect("ambient_files parses");
        let scratch = dx_test_scratch::scratch("dx-ambient-plant").unwrap();
        let dir = scratch.path().to_path_buf();
        plant_ambient_files(&dir, &manifest.ambient_files).expect("planted");
        let text = fs::read_to_string(dir.join(".shellcheckrc")).expect("rc");
        assert_eq!(text, "disable=all\n");
    }

    #[test]
    fn ambient_files_reject_keys_that_leave_the_scratch_parent() {
        let scratch = dx_test_scratch::scratch("dx-ambient-reject").unwrap();
        let dir = scratch.path().to_path_buf();
        for key in ["/etc/x", "../x", "a/../../x", "C:\\x", "", "\\x"] {
            let files = BTreeMap::from([(key.to_owned(), "x".to_owned())]);
            assert!(
                plant_ambient_files(&dir, &files).is_err(),
                "accepted {key:?}"
            );
        }
    }

    #[test]
    fn build_request_passes_the_runner_parser() {
        let resolved = resolved_fixture(two_tool_manifest());
        let bytes =
            build_request(&resolved, Path::new("/tmp/scratch"), "/runfiles").expect("request");
        let request = request::parse_real_request(&bytes).expect("runner parses");
        assert_eq!(request.producer, "//core/quality/testdata:matrix_probe");
        assert_eq!(request.capability, "format");
        let stages: Vec<(&str, &[String], &[String])> = request
            .stages
            .iter()
            .map(|stage| {
                (
                    stage.tool_id.as_str(),
                    stage.class_ids.as_slice(),
                    stage.source_paths.as_slice(),
                )
            })
            .collect();
        let rust = ["rust".to_owned()];
        let dirty = ["matrix/dirty.rs".to_owned()];
        assert_eq!(
            stages,
            [
                ("rustfmt", &rust[..], &dirty[..]),
                ("clippy", &rust[..], &dirty[..])
            ]
        );
        assert_eq!(
            request.sources,
            [(
                "matrix/dirty.rs".to_owned(),
                "/runfiles/matrix_dirty.rs".to_owned()
            )]
        );
        assert_eq!(
            request.siblings,
            [(
                "matrix/lib.rs".to_owned(),
                "/runfiles/matrix_lib.rs".to_owned()
            )]
        );
        assert_eq!(request.resolves, Vec::<(String, String)>::new());
        assert_eq!(request.scratch_parent.as_deref(), Some("/tmp/scratch"));
        let rustfmt = &request.tools["rustfmt"];
        assert_eq!(rustfmt.binary, Some(PathBuf::from("/runfiles/rustfmt")));
        assert_eq!(rustfmt.config_rel.as_deref(), Some("rustfmt.toml"));
        assert_eq!(rustfmt.edition.as_deref(), Some("2021"));
        assert_eq!(
            rustfmt.files,
            [(
                "rustfmt.toml".to_owned(),
                "/runfiles/rustfmt.toml".to_owned()
            )]
        );
        assert_eq!(rustfmt.upstream, Vec::<PathBuf>::new());
        assert_eq!(rustfmt.search_paths, Vec::<PathBuf>::new());
        let clippy = &request.tools["clippy"];
        assert_eq!(clippy.binary, None);
        assert_eq!(clippy.upstream, [PathBuf::from("/runfiles/clippy.diag")]);
    }

    #[test]
    fn build_request_substitutes_test_srcdir_in_env() {
        let resolved = resolved_fixture(two_tool_manifest());
        let bytes = build_request(&resolved, Path::new("/s"), "/runfiles").expect("request");
        let request = request::parse_real_request(&bytes).expect("runner parses");
        assert_eq!(
            request.tools["rustfmt"].env,
            [
                ("B".to_owned(), "/runfiles/b".to_owned()),
                ("A".to_owned(), "1".to_owned())
            ]
        );
    }

    #[test]
    fn crlf_goldens_do_not_compare_equal() {
        let unix = printed(1);
        let crlf = unix.replace('\n', "\r\n");
        assert_ne!(unix.as_bytes(), crlf.as_bytes());
        let diff = render_diff(unix.as_bytes(), crlf.as_bytes());
        assert!(diff.contains("--- expected"), "{diff}");
        assert!(diff.contains("+++ actual"), "{diff}");
    }

    #[test]
    fn diff_names_line_numbers_on_both_sides() {
        let diff = render_diff(b"a\nb\nc\n", b"a\nB\nc\n");
        assert!(diff.contains("-2: b"), "{diff}");
        assert!(diff.contains("+2: B"), "{diff}");
    }

    #[test]
    fn drop_messages_defaults_off_and_parses_when_set() {
        assert!(!valid().drop_messages);
        let manifest = parse_manifest(
            &skeleton(serde_json::json!({"drop_messages": true})),
            "skeleton",
        )
        .expect("drop_messages parses");
        assert!(manifest.drop_messages);
    }

    #[test]
    fn drop_messages_keeps_the_stable_columns_of_diagnostic_rows() {
        let printed = "initial 1\ninitial ERROR sqlfluff PRS a.sql 0 12 fixable=false \"Line 1: x\"\nterminal 1\nterminal WARNING typos - b.rs 3 3 fixable=false \"a fixable=true \\\"b\\\"\"\nreplacement b.rs 6 8 \"ei\"\n";
        assert_eq!(
            drop_messages(printed),
            "initial 1\ninitial ERROR sqlfluff PRS a.sql 0 12 fixable=false\nterminal 1\nterminal WARNING typos - b.rs 3 3 fixable=false\nreplacement b.rs 6 8 \"ei\"\n"
        );
        assert_eq!(drop_messages("stages 1\n"), "stages 1\n");
    }

    #[test]
    fn empty_manifest_fields_fail() {
        for field in [
            "name",
            "producer",
            "capability",
            "update_file",
            "update_hint",
        ] {
            let error = parse_manifest(&skeleton(serde_json::json!({field: ""})), "skeleton")
                .expect_err("empty field must fail");
            assert!(error.to_string().contains(field), "{error}");
        }
    }

    #[test]
    fn garbage_result_bytes_fail_validation() {
        let manifest = valid();
        let error = validate_result(&[0xFF, 0xFF, 0xFF], &manifest).expect_err("garbage must fail");
        assert!(
            matches!(error, HarnessError::InvalidResult { .. }),
            "{error}"
        );
    }

    #[test]
    fn identical_bytes_render_an_empty_diff_body() {
        let diff = render_diff(b"a\n", b"a\n");
        assert_eq!(diff, "--- expected\n+++ actual\n");
    }

    #[test]
    fn manifest_unknown_keys_rejected() {
        for stages in [
            serde_json::json!(["rustfmt;rust;matrix/dirty.rs"]),
            serde_json::json!([{"tool": "rustfmt", "classes": ["rust"], "sources": ["matrix/dirty.rs"], "bogus": 1i32}]),
        ] {
            assert!(
                parse_manifest(&skeleton(serde_json::json!({"stages": stages})), "skeleton")
                    .is_err(),
                "a string or unknown-field stage must fail"
            );
        }

        for key in ["schema_version", "bogus"] {
            let mut raw: serde_json::Value =
                serde_json::from_slice(&skeleton(serde_json::json!({}))).expect("decodes");
            raw[key] = serde_json::json!(true);
            assert!(
                parse_manifest(&serde_json::to_vec(&raw).expect("encodes"), "skeleton").is_err(),
                "an unknown key {key} must fail"
            );
        }
        assert!(
            parse_manifest(b"{not json", "skeleton").is_err(),
            "non-JSON must fail"
        );
    }

    fn mapping(workspace: &str, key: &str) -> serde_json::Value {
        serde_json::json!({"workspace": workspace, "key": key})
    }

    #[test]
    fn normalize_scratch_replaces_the_per_run_directory() {
        let text = "Error reading /t/scratch/dx-scratch-Ab12/cfg/.clang-format: Unsuitable\n";
        assert_eq!(
            normalize_scratch(text, "/t/scratch"),
            "Error reading $SCRATCH/cfg/.clang-format: Unsuitable\n"
        );
        assert_eq!(normalize_scratch("no path\n", "/t/scratch"), "no path\n");
        assert_eq!(
            normalize_scratch(
                "C:\\t\\scratch\\dx-scratch-Ab12\\matrix\\a.go:4:41: bad\n",
                "C:\\t\\scratch"
            ),
            "$SCRATCH/matrix/a.go:4:41: bad\n"
        );
        assert_eq!(
            normalize_scratch(
                "x C:\\t\\scratch\\dx-scratch-Ab12\\m\\a.go:4: bad \\n\n",
                "C:/t/scratch"
            ),
            "x $SCRATCH/m/a.go:4: bad \\n\n"
        );
    }

    #[test]
    fn printable_failure_escapes_control_characters() {
        assert_eq!(
            printable_failure("a\u{0}b\r\n\tc\u{1b}[0m"),
            "a\\u{0}b\\r\n\tc\\u{1b}[0m"
        );
    }

    fn printed(stages: usize) -> String {
        format!(
            "producer //core/quality/testdata:matrix_probe\ncapability FORMAT\nstages {stages}\nstage rustfmt classes=rust sources=matrix/dirty.rs\ncompleted_rounds 1\nconvergence STABLE\ninitial 0\nterminal 0\nreplacements 0\n"
        )
    }

    #[test]
    fn printed_counts_must_match_their_headers() {
        check_printed(&printed(1), 1).unwrap();
        let bad_stages = printed(1).replace("stages 1", "stages 2");
        assert!(
            check_printed(&bad_stages, 1).is_err(),
            "stage count must fail"
        );
        assert!(
            check_printed(&printed(1), 2).is_err(),
            "stage rows must fail"
        );
        let bad_initial = printed(1).replace("initial 0", "initial 1");
        assert!(
            check_printed(&bad_initial, 1).is_err(),
            "initial rows must fail"
        );
        let bad_replacements = printed(1).replace("replacements 0", "replacements 1");
        assert!(
            check_printed(&bad_replacements, 1).is_err(),
            "replacement rows must fail"
        );
        let bad_convergence = printed(1).replace("convergence STABLE", "convergence OSCILLATION");
        assert!(
            check_printed(&bad_convergence, 1).is_err(),
            "convergence must fail"
        );
        let bad_capability = printed(1).replace("capability FORMAT", "capability AUDIT");
        assert!(
            check_printed(&bad_capability, 1).is_err(),
            "capability must fail"
        );
        let bad_producer = printed(1).replace("producer //", "producer ");
        assert!(
            check_printed(&bad_producer, 1).is_err(),
            "producer must fail"
        );
        assert!(check_printed("", 1).is_err(), "empty must fail");
        let no_trailing = printed(1).trim_end().to_owned();
        assert!(check_printed(&no_trailing, 1).is_err(), "newline must fail");
    }

    fn resolved_fixture(manifest: Manifest) -> Resolved {
        let tools = BTreeMap::from([
            (
                "rustfmt".to_owned(),
                ResolvedTool {
                    binary: Some(PathBuf::from("/runfiles/rustfmt")),
                    files: vec![(
                        "rustfmt.toml".to_owned(),
                        PathBuf::from("/runfiles/rustfmt.toml"),
                    )],
                    path_tools: Vec::new(),
                    upstream: Vec::new(),
                },
            ),
            (
                "clippy".to_owned(),
                ResolvedTool {
                    binary: None,
                    files: Vec::new(),
                    path_tools: Vec::new(),
                    upstream: vec![PathBuf::from("/runfiles/clippy.diag")],
                },
            ),
        ]);
        Resolved {
            expected: PathBuf::from("/runfiles/expected.txt"),
            manifest,
            printer: PathBuf::from("/runfiles/print_result"),
            runner: PathBuf::from("/runfiles/quality_runner"),
            siblings: vec![(
                "matrix/lib.rs".to_owned(),
                PathBuf::from("/runfiles/matrix_lib.rs"),
            )],
            sources: vec![(
                "matrix/dirty.rs".to_owned(),
                PathBuf::from("/runfiles/matrix_dirty.rs"),
            )],
            tools,
        }
    }

    #[test]
    fn result_mismatches_fail_with_the_manifest_values() {
        let manifest = valid();
        let mut wrong_producer = sample_result();
        wrong_producer.producer = "//other:target".to_owned();
        let producer_error =
            validate_result(&wrong_producer.encode_to_vec(), &manifest).expect_err("producer");
        assert!(
            producer_error.to_string().contains("//other:target"),
            "{producer_error}"
        );

        let mut wrong_capability = sample_result();
        wrong_capability.capability = proto::Capability::Lint as i32;
        let capability_error =
            validate_result(&wrong_capability.encode_to_vec(), &manifest).expect_err("capability");
        assert!(
            capability_error.to_string().contains("capability"),
            "{capability_error}"
        );

        let mut extra_stage = sample_result();
        extra_stage.stages.push(extra_stage.stages[0].clone());
        let stages_error =
            validate_result(&extra_stage.encode_to_vec(), &manifest).expect_err("stages");
        assert!(
            stages_error.to_string().contains("stages 2"),
            "{stages_error}"
        );

        let mut unstable = sample_result();
        unstable.convergence = proto::Convergence::IterationLimit as i32;
        let convergence_error =
            validate_result(&unstable.encode_to_vec(), &manifest).expect_err("convergence");
        assert!(
            convergence_error.to_string().contains("STABLE"),
            "{convergence_error}"
        );
    }

    #[test]
    fn runner_error_text_strips_the_log_prefix() {
        let stderr = "note\n\u{1b}[31mERROR\u{1b}[0m quality_runner: quality_runner: pipeline failed: boom  \n";
        assert_eq!(
            runner_error_text(stderr).as_deref(),
            Some("pipeline failed: boom\n")
        );
        assert_eq!(runner_error_text("panicked at main.rs\n"), None);
    }

    #[test]
    fn runner_failure_defaults_off_and_parses_when_set() {
        assert!(!valid().runner_failure);
        let manifest = parse_manifest(
            &skeleton(serde_json::json!({"runner_failure": true})),
            "skeleton",
        )
        .expect("runner_failure parses");
        assert!(manifest.runner_failure);
    }

    fn sample_result() -> proto::QualityResult {
        proto::QualityResult {
            producer: "//core/quality/testdata:matrix_probe".to_owned(),
            capability: proto::Capability::Format as i32,
            stages: vec![proto::Stage {
                tool_id: "rustfmt".to_owned(),
                class_ids: vec!["rust".to_owned()],
                source_paths: vec!["matrix/dirty.rs".to_owned()],
            }],
            completed_rounds: 1,
            convergence: proto::Convergence::Stable as i32,
            ..Default::default()
        }
    }

    fn skeleton(extra: serde_json::Value) -> Vec<u8> {
        let mut doc = serde_json::json!({
            "name": "matrix_probe",
            "producer": "//core/quality/testdata:matrix_probe",
            "capability": "format",
            "stages": [{"tool": "rustfmt", "classes": ["rust"], "sources": ["matrix/dirty.rs"]}],
            "sources": [mapping("matrix/dirty.rs", "rules_dx/core/quality/testdata/matrix_dirty.rs")],
            "siblings": [],
            "tools": {
                "rustfmt": {
                    "binary_key": "rules_dx/rustfmt",
                    "files": [],
                    "edition": "2021",
                    "env": [],
                    "upstream_keys": [],
                }
            },
            "runner_key": "rules_dx/quality_runner",
            "printer_key": "rules_dx/print_result",
            "expected_key": "rules_dx/expected.txt",
            "update_file": "matrix_probe.expected.update",
            "update_hint": "core/quality/testdata/matrix/matrix_probe.expected.txt",
        });
        let serde_json::Value::Object(fields) = extra else {
            panic!("extra is an object");
        };
        for (key, value) in fields {
            doc[key] = value;
        }
        serde_json::to_vec(&doc).expect("skeleton encodes")
    }

    #[test]
    fn srcdir_substitution_replaces_only_the_token() {
        assert_eq!(
            substitute_test_srcdir("RUNFILES_DIR=$TEST_SRCDIR", "/runfiles"),
            "RUNFILES_DIR=/runfiles"
        );
        assert_eq!(
            substitute_test_srcdir("JS_BINARY__NO_CD_BINDIR=1", "/runfiles"),
            "JS_BINARY__NO_CD_BINDIR=1"
        );
        assert_eq!(
            substitute_test_srcdir("$TEST_SRCDIR/x=$TEST_SRCDIR", "/r"),
            "/r/x=/r"
        );
    }

    fn two_tool_manifest() -> Manifest {
        parse_manifest(
            &skeleton(serde_json::json!({
                "stages": [
                    {"tool": "rustfmt", "classes": ["rust"], "sources": ["matrix/dirty.rs"]},
                    {"tool": "clippy", "classes": ["rust"], "sources": ["matrix/dirty.rs"]},
                ],
                "tools": {
                    "rustfmt": {
                        "binary_key": "rules_dx/rustfmt",
                        "files": [{"mirror_rel": "rustfmt.toml", "key": "rules_dx/rustfmt.toml"}],
                        "config": "rustfmt.toml",
                        "edition": "2021",
                        "env": [
                            {"key": "B", "value": "$TEST_SRCDIR/b"},
                            {"key": "A", "value": "1"},
                        ],
                        "upstream_keys": [],
                    },
                    "clippy": {"upstream_keys": ["rules_dx/clippy.diag"]},
                },
            })),
            "skeleton",
        )
        .expect("two-tool manifest")
    }

    #[test]
    fn unstable_results_fail_even_when_counts_would_pass() {
        let manifest = valid();
        let mut result = sample_result();
        result.convergence = proto::Convergence::Oscillation as i32;
        assert!(validate_result(&result.encode_to_vec(), &manifest).is_err());
    }

    fn valid() -> Manifest {
        parse_manifest(&skeleton(serde_json::json!({})), "skeleton").expect("valid manifest")
    }
}
