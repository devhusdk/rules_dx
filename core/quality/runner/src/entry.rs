use crate::real;
use crate::real::PathTool;
use crate::request;
use crate::request::RealRequest;
use crate::{
    FileInput, QualityResult,
    real::{RealBackend, RealTool},
    request::RequestTool,
};
use alloc::collections::{BTreeMap, BTreeSet};
use clap::Parser;
use core::cmp::Reverse;
use core::iter;
use quality_result::encode_validated;
use std::env;
use std::fs;
use std::fs::DirEntry;
use std::io;
use std::path::{Path, PathBuf};

/// Runner error.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum RunnerError {
    /// Args.
    #[error("{message}")]
    Args {
        /// Message to show the user.
        message: String,
    },
    /// Bad request.
    #[error("invalid request: {detail}")]
    BadRequest {
        /// What went wrong.
        detail: String,
    },
    /// Invalid result.
    #[error("invalid result: {detail}")]
    InvalidResult {
        /// What went wrong.
        detail: String,
    },
    /// The exec step of an in-process split run failed.
    #[error("exec failed: {detail}")]
    ExecFailed {
        /// Exec's own message, such as `tool timed out after 120s`.
        detail: String,
    },
    /// Pipeline failed.
    #[error("pipeline failed: {detail}")]
    PipelineFailed {
        /// What went wrong.
        detail: String,
    },
    /// Unreadable request.
    #[error("cannot read request {path:?}: {detail}")]
    UnreadableRequest {
        /// What went wrong.
        detail: String,
        /// Path of the request file.
        path: String,
    },
    /// Unreadable resolve.
    #[error("cannot read resolve {workspace:?}: {detail}")]
    UnreadableResolve {
        /// What went wrong.
        detail: String,
        /// Workspace path concerned.
        workspace: String,
    },
    /// Unreadable sibling.
    #[error("cannot read sibling {workspace:?}: {detail}")]
    UnreadableSibling {
        /// What went wrong.
        detail: String,
        /// Workspace path concerned.
        workspace: String,
    },
    /// Unreadable source.
    #[error("cannot read {workspace:?}: {detail}")]
    UnreadableSource {
        /// What went wrong.
        detail: String,
        /// Workspace path concerned.
        workspace: String,
    },
    /// Unreadable tool file.
    #[error("cannot read tool file {rel:?} for {tool:?}: {detail}")]
    UnreadableToolFile {
        /// Detail.
        detail: String,
        /// Rel.
        rel: String,
        /// Tool.
        tool: String,
    },
    /// Unwritable output.
    #[error("cannot write {output:?}: {detail}")]
    UnwritableOutput {
        /// What went wrong.
        detail: String,
        /// Output path that could not be written.
        output: String,
    },
}

// LCOV_EXCL_START - reason: thin shim, issue: 1055
#[derive(Parser)]
#[command(disable_help_flag = true)]
struct Cli {
    #[arg(long, allow_hyphen_values = true, overrides_with = "output")]
    output: String,
    #[arg(long, allow_hyphen_values = true, overrides_with = "request")]
    request: String,
    #[arg(long, allow_hyphen_values = true, overrides_with = "shard")]
    shard: Option<String>,
}

#[derive(Debug, Default)]
pub(crate) struct SourcePaths<'src> {
    execs: BTreeSet<&'src str>,
    rels: BTreeSet<&'src str>,
}

impl<'src> SourcePaths<'src> {
    pub(crate) fn has_rel(&self, rel: &str) -> bool {
        self.rels.contains(rel)
    }

    pub(crate) fn of(sources: &'src [(String, String)]) -> Self {
        Self {
            execs: sources.iter().map(|pair| pair.1.as_str()).collect(),
            rels: sources.iter().map(|pair| pair.0.as_str()).collect(),
        }
    }
}

fn absolute(cwd: Option<&Path>, path: PathBuf) -> PathBuf {
    if path.is_absolute() {
        path
    } else {
        match cwd {
            Some(base) => base.join(path),
            None => path,
        }
    }
}

pub(crate) fn listed_resolves(request: &RealRequest) -> Result<Vec<(String, String)>, RunnerError> {
    let mut taken: BTreeSet<String> = request
        .sources
        .iter()
        .chain(&request.siblings)
        .chain(&request.resolves)
        .map(|pair| pair.0.clone())
        .collect();
    let mut out = request.resolves.clone();
    for resolve_list in &request.resolve_lists {
        let unreadable = |detail: String| RunnerError::UnreadableResolve {
            detail,
            workspace: resolve_list.list.display().to_string(),
        };
        let roots = match resolve_list.strip_roots.as_ref() {
            Some(path) => read_strip_roots(path)?,
            None => Vec::new(),
        };
        let text = fs::read_to_string(&resolve_list.list)
            .map_err(|error| unreadable(error.to_string()))?;
        for line in text.lines().filter(|line| !line.is_empty()) {
            let (listed, exec) = line
                .split_once('\t')
                .ok_or_else(|| unreadable(format!("line {line:?} is not workspace<TAB>exec")))?;
            let workspace = roots
                .iter()
                .find_map(|root| listed.strip_prefix(root.as_str()))
                .unwrap_or(listed);
            if let Some(reason) = dx_path::reject_reason(workspace) {
                return Err(unreadable(format!("path {workspace:?}: {reason}")));
            }
            let kept = resolve_list.extensions.is_empty()
                || Path::new(workspace).extension().is_some_and(|ext| {
                    resolve_list
                        .extensions
                        .iter()
                        .any(|want| ext == want.as_str())
                });
            if kept && taken.insert(workspace.to_owned()) {
                out.push((workspace.to_owned(), exec.to_owned()));
            }
        }
    }
    Ok(out)
}

fn parse_args(args: &[String]) -> Result<Cli, RunnerError> {
    Cli::try_parse_from(iter::once("quality_runner").chain(args.iter().map(String::as_str)))
        .map_err(|error| RunnerError::Args {
            message: dx_output::parse_error(&error, args),
        })
}

fn read_inputs(
    mappings: &[(String, String)],
    unreadable: fn(String, String) -> RunnerError,
) -> Result<Vec<FileInput>, RunnerError> {
    let mut inputs = Vec::with_capacity(mappings.len());
    for (workspace, exec) in mappings {
        let bytes =
            fs::read(exec).map_err(|error| unreadable(workspace.clone(), error.to_string()))?;
        inputs.push(FileInput {
            bytes,
            path: workspace.clone(),
        });
    }
    Ok(inputs)
}

fn read_strip_roots(path: &Path) -> Result<Vec<String>, RunnerError> {
    let text = fs::read_to_string(path).map_err(|error| RunnerError::UnreadableResolve {
        detail: error.to_string(),
        workspace: path.display().to_string(),
    })?;
    let mut roots: Vec<String> = text
        .lines()
        .filter(|line| !line.is_empty())
        .map(|root| format!("{root}/"))
        .collect();
    roots.sort_by_key(|root| Reverse(root.len()));
    Ok(roots)
}

fn read_tool_directory(rel: &str, dir: &Path, out: &mut Vec<(String, Vec<u8>)>) -> io::Result<()> {
    let mut children: Vec<DirEntry> = fs::read_dir(dir)?.collect::<io::Result<_>>()?;
    children.sort_by_key(DirEntry::file_name);
    for child in children {
        let child_rel = format!("{rel}/{}", child.file_name().to_string_lossy());
        if child.path().is_dir() {
            read_tool_directory(&child_rel, &child.path(), out)?;
        } else {
            out.push((child_rel, fs::read(child.path())?));
        }
    }
    Ok(())
}

pub(crate) fn read_tool_list(
    tool_id: &str,
    list: &Path,
) -> Result<Vec<(String, String)>, RunnerError> {
    let unreadable = |detail: String| RunnerError::UnreadableToolFile {
        detail,
        rel: list.display().to_string(),
        tool: tool_id.to_owned(),
    };
    let text = fs::read_to_string(list).map_err(|error| unreadable(error.to_string()))?;
    text.lines()
        .filter(|line| !line.is_empty())
        .map(|line| {
            line.split_once('\t')
                .map(|(rel, exec)| (rel.to_owned(), exec.to_owned()))
                .ok_or_else(|| unreadable(format!("line {line:?} is not rel<TAB>exec")))
        })
        .collect()
}

/// The dependency files a tool stages from its dep lists, as `rel`, `exec` pairs.
///
/// A dependency that is a source, was staged already (`staged` holds those rels) or shares an exec path with an earlier one is left out.
pub(crate) fn dep_entries(
    tool_id: &str,
    entry: &RequestTool,
    sources: &SourcePaths<'_>,
    staged: &mut BTreeSet<String>,
) -> Result<Vec<(String, String)>, RunnerError> {
    let mut dep_execs: BTreeSet<String> = BTreeSet::new();
    let mut out = Vec::new();
    for list in &entry.dep_lists {
        for (rel, exec) in read_tool_list(tool_id, list)? {
            if sources.rels.contains(rel.as_str())
                || sources.execs.contains(exec.as_str())
                || dep_execs.contains(&exec)
                || !staged.insert(rel.clone())
            {
                continue;
            }
            let _unused = dep_execs.insert(exec.clone());
            out.push((rel, exec));
        }
    }
    Ok(out)
}

fn real_tool(
    tool_id: &str,
    entry: &RequestTool,
    cwd: Option<&Path>,
    sources: &SourcePaths<'_>,
) -> Result<RealTool, RunnerError> {
    let binary = entry
        .binary
        .clone()
        .map(|binary| absolute(cwd, binary))
        .unwrap_or_default();
    let mut tool_files = Vec::with_capacity(entry.files.len());
    let mut staged: BTreeSet<String> = BTreeSet::new();
    for (rel, exec) in &entry.files {
        stage_tool_file(tool_id, rel, exec, &mut tool_files)?;
        let _unused = staged.insert(rel.clone());
    }
    for list in &entry.file_lists {
        for (rel, exec) in read_tool_list(tool_id, list)? {
            if sources.rels.contains(rel.as_str()) || !staged.insert(rel.clone()) {
                continue;
            }
            stage_tool_file(tool_id, &rel, &exec, &mut tool_files)?;
        }
    }
    for (rel, exec) in dep_entries(tool_id, entry, sources, &mut staged)? {
        stage_tool_file(tool_id, &rel, &exec, &mut tool_files)?;
    }
    Ok(RealTool {
        binary,
        extra_env: entry.env.clone(),
        config_rel: entry.config_rel.clone(),
        edition: entry.edition.clone(),
        dialect: entry.dialect.clone(),
        args: entry.args.clone(),
        tool_files,
        upstream_diagnostics: entry
            .upstream
            .iter()
            .map(|exec| absolute(cwd, exec.clone()))
            .collect(),
        search_paths: entry
            .search_paths
            .iter()
            .map(|dir| site_packages(absolute(cwd, dir.clone())))
            .collect(),
        path_tools: entry
            .path_tools
            .iter()
            .map(|helper| PathTool {
                binary: absolute(cwd, helper.binary.clone()),
                ..helper.clone()
            })
            .collect(),
    })
}

/// Run cli.
#[inline]
#[must_use]
pub fn run_cli(args: &[String]) -> i32 {
    dx_output::init_diagnostics(false);
    match parse_args(args)
        .and_then(|cli| run_request(&cli.request, &cli.output, cli.shard.as_deref()))
    {
        Ok(()) => 0,
        Err(error) => {
            tracing::error!("quality_runner: {error}");
            1
        }
    }
}

/// Run request.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn run_request(
    request_path: &str,
    output: &str,
    shard: Option<&str>,
) -> Result<(), RunnerError> {
    let request = read_request(request_path)?;
    let cwd = env::current_dir().ok();
    let files = read_sources(&request.sources)?;
    let sibling_files = read_inputs(&request.siblings, unreadable_sibling)?;
    let resolves = listed_resolves(&request)?;
    let resolve_files = read_inputs(&resolves, unreadable_resolve)?;
    let mut tools: BTreeMap<String, RealTool> = BTreeMap::new();
    let source_paths = SourcePaths::of(&request.sources);
    for (tool_id, entry) in &request.tools {
        let _unused = tools.insert(
            tool_id.clone(),
            real_tool(tool_id, entry, cwd.as_deref(), &source_paths)?,
        );
    }
    let scratch_parent = request
        .scratch_parent
        .map_or_else(env::temp_dir, PathBuf::from);
    let backend = RealBackend::new(tools, scratch_parent)
        .with_shard(shard.unwrap_or_default())
        .with_unsafe_fixes(request.unsafe_fixes);
    let result = real::run_real_pipeline_with_resolve(
        &request.producer,
        &request.capability,
        &request.stages,
        &files,
        &sibling_files,
        &resolve_files,
        &backend,
    )
    .map_err(|error| RunnerError::PipelineFailed {
        detail: error.to_string(),
    })?;
    write_result(&result, output)
}

pub(crate) fn read_request(request_path: &str) -> Result<RealRequest, RunnerError> {
    let bytes = fs::read(request_path).map_err(|error| RunnerError::UnreadableRequest {
        detail: error.to_string(),
        path: request_path.to_owned(),
    })?;
    request::parse_real_request(&bytes).map_err(|error| RunnerError::BadRequest {
        detail: error.to_string(),
    })
}

pub(crate) fn read_siblings(siblings: &[(String, String)]) -> Result<Vec<FileInput>, RunnerError> {
    read_inputs(siblings, unreadable_sibling)
}

pub(crate) fn read_resolves(resolves: &[(String, String)]) -> Result<Vec<FileInput>, RunnerError> {
    read_inputs(resolves, unreadable_resolve)
}

pub(crate) fn read_sources(sources: &[(String, String)]) -> Result<Vec<FileInput>, RunnerError> {
    read_inputs(sources, unreadable_source)
}

pub(crate) fn write_result(result: &QualityResult, output: &str) -> Result<(), RunnerError> {
    let encoded = encode_validated(result).map_err(|error| RunnerError::InvalidResult {
        detail: error.to_string(),
    })?;
    dx_atomic_fs::write_scratch(Path::new(output), &encoded).map_err(|error| {
        RunnerError::UnwritableOutput {
            detail: error.to_string(),
            output: output.to_owned(),
        }
    })
}

fn site_packages(dir: PathBuf) -> PathBuf {
    let lib = dir.join("lib");
    if let Ok(entries) = fs::read_dir(&lib) {
        let mut found: Vec<PathBuf> = entries
            .filter_map(Result::ok)
            .map(|entry| entry.path().join("site-packages"))
            .filter(|path| path.is_dir())
            .collect();
        found.sort();
        if let Some(first) = found.into_iter().next() {
            return first;
        }
    }
    dir
}

pub(crate) fn stage_tool_file(
    tool_id: &str,
    rel: &str,
    exec: &str,
    out: &mut Vec<(String, Vec<u8>)>,
) -> Result<(), RunnerError> {
    let unreadable = |error: io::Error| RunnerError::UnreadableToolFile {
        detail: error.to_string(),
        rel: rel.to_owned(),
        tool: tool_id.to_owned(),
    };
    if Path::new(exec).is_dir() {
        read_tool_directory(rel, Path::new(exec), out).map_err(unreadable)
    } else {
        out.push((rel.to_owned(), fs::read(exec).map_err(unreadable)?));
        Ok(())
    }
}

const fn unreadable_resolve(workspace: String, detail: String) -> RunnerError {
    RunnerError::UnreadableResolve { detail, workspace }
}

const fn unreadable_sibling(workspace: String, detail: String) -> RunnerError {
    RunnerError::UnreadableSibling { detail, workspace }
}

const fn unreadable_source(workspace: String, detail: String) -> RunnerError {
    RunnerError::UnreadableSource { detail, workspace }
}

// LCOV_EXCL_STOP - reason: end thin shim, issue: 1055

#[cfg(test)]
mod tests {
    use super::*;
    use crate::request::RealRequest;
    use crate::request::ResolveList;
    use std::env;
    use std::fs;

    #[test]
    fn a_missing_input_names_the_role_that_could_not_read_it() {
        type Unreadable = fn(String, String) -> RunnerError;
        let missing = env::temp_dir().join("quality_runner_absent_input.py");
        let mappings = [("a.py".to_owned(), missing.display().to_string())];
        let cases: [(Unreadable, &str); 3] = [
            (unreadable_source, "cannot read \"a.py\""),
            (unreadable_sibling, "cannot read sibling \"a.py\""),
            (unreadable_resolve, "cannot read resolve \"a.py\""),
        ];
        for (unreadable, expected) in cases {
            let error = read_inputs(&mappings, unreadable).expect_err("missing input");
            match error.clone() {
                RunnerError::UnreadableSource { workspace, detail }
                | RunnerError::UnreadableSibling { workspace, detail }
                | RunnerError::UnreadableResolve { workspace, detail } => {
                    assert_eq!(workspace, "a.py");
                    assert!(!detail.is_empty(), "{error:?}");
                }
                other @ (RunnerError::Args { .. }
                | RunnerError::ExecFailed { .. }
                | RunnerError::PipelineFailed { .. }
                | RunnerError::InvalidResult { .. }
                | RunnerError::UnwritableOutput { .. }
                | RunnerError::UnreadableToolFile { .. }
                | RunnerError::UnreadableRequest { .. }
                | RunnerError::BadRequest { .. }) => panic!("unexpected error: {other:?}"),
            }
            assert!(error.to_string().starts_with(expected), "{error}");
        }
    }

    #[test]
    fn cli_takes_request_output_and_shard() {
        let cli =
            parse_args(&owned(&["--request", "r.json", "--output", "o.pb"])).expect("valid flags");
        assert_eq!(cli.request, "r.json");
        assert_eq!(cli.output, "o.pb");
        assert_eq!(cli.shard, None);
        let sharded = parse_args(&owned(&[
            "--request",
            "r.json",
            "--output",
            "o.pb",
            "--shard",
            "py",
        ]))
        .expect("valid flags");
        assert_eq!(sharded.shard.as_deref(), Some("py"));
        for argv in [
            vec!["--producer", "x"],
            vec!["--capability", "lint"],
            vec!["--stage", "a;b;c"],
            vec!["--source", "a=b"],
            vec!["--real"],
            vec!["--nope"],
            vec!["--request", "r.json"],
            vec!["--output", "o.pb"],
        ] {
            let Err(error) = parse_args(&owned(&argv)) else {
                panic!("{argv:?} must fail")
            };
            match error {
                RunnerError::Args { message } => assert!(!message.is_empty(), "{message}"),
                other @ (RunnerError::UnreadableSource { .. }
                | RunnerError::UnreadableSibling { .. }
                | RunnerError::UnreadableResolve { .. }
                | RunnerError::ExecFailed { .. }
                | RunnerError::PipelineFailed { .. }
                | RunnerError::InvalidResult { .. }
                | RunnerError::UnwritableOutput { .. }
                | RunnerError::UnreadableToolFile { .. }
                | RunnerError::UnreadableRequest { .. }
                | RunnerError::BadRequest { .. }) => panic!("unexpected error: {other:?}"),
            }
        }
    }

    #[test]
    fn dep_lists_stage_each_exec_once_and_skip_source_execs() {
        let dir = tempfile::tempdir().expect("scratch");
        let owned = dir.path().join("owned.php");
        fs::write(&owned, b"owned").expect("file");
        let dep = dir.path().join("dep.php");
        fs::write(&dep, b"dep").expect("file");
        let other = dir.path().join("other.php");
        fs::write(&other, b"other").expect("file");
        let scan = dir.path().join("scan.txt");
        fs::write(
            &scan,
            format!(
                "dx-phpstan/scan/pkg/owned.php\t{owned}\ndx-phpstan/scan/pkg/dep.php\t{dep}\n",
                owned = owned.display(),
                dep = dep.display(),
            ),
        )
        .expect("list");
        let pkg = dir.path().join("pkg.txt");
        fs::write(
            &pkg,
            format!(
                "dx-phpstan/pkg/pkg/dep.php\t{dep}\ndx-phpstan/pkg/pkg/other.php\t{other}\n",
                dep = dep.display(),
                other = other.display(),
            ),
        )
        .expect("list");
        let entry = RequestTool {
            args: Vec::new(),
            binary: None,
            config_rel: None,
            dep_lists: vec![scan, pkg],
            dialect: None,
            edition: None,
            env: Vec::new(),
            file_lists: Vec::new(),
            files: Vec::new(),
            path_tools: Vec::new(),
            search_paths: Vec::new(),
            upstream: vec![PathBuf::from("out/phpstan.diag")],
        };
        let owned_exec = owned.display().to_string();
        let sources = [("pkg/owned.php".to_owned(), owned_exec)];
        let tool = real_tool("phpstan", &entry, None, &SourcePaths::of(&sources)).expect("tool");
        assert_eq!(
            tool.tool_files,
            [
                ("dx-phpstan/scan/pkg/dep.php".to_owned(), b"dep".to_vec()),
                ("dx-phpstan/pkg/pkg/other.php".to_owned(), b"other".to_vec()),
            ]
        );
    }

    #[test]
    fn directory_tool_files_are_staged_file_by_file_in_sorted_order() {
        let dir = tempfile::tempdir().expect("scratch");
        let tree = dir.path().join("ebin");
        fs::create_dir_all(tree.join("sub")).expect("layout");
        fs::write(tree.join("b.beam"), b"b").expect("file");
        fs::write(tree.join("a.app"), b"a").expect("file");
        fs::write(tree.join("sub/c.beam"), b"c").expect("file");
        let empty = dir.path().join("empty");
        fs::create_dir_all(&empty).expect("empty");
        let entry = RequestTool {
            args: Vec::new(),
            binary: None,
            config_rel: None,
            dep_lists: Vec::new(),
            dialect: None,
            edition: None,
            env: Vec::new(),
            file_lists: Vec::new(),
            files: vec![
                ("owned/0/ebin".to_owned(), tree.display().to_string()),
                ("owned/1/empty".to_owned(), empty.display().to_string()),
            ],
            path_tools: Vec::new(),
            search_paths: Vec::new(),
            upstream: Vec::new(),
        };
        let tool = real_tool("dialyzer", &entry, None, &SourcePaths::default()).expect("tool");
        assert_eq!(
            tool.tool_files,
            [
                ("owned/0/ebin/a.app".to_owned(), b"a".to_vec()),
                ("owned/0/ebin/b.beam".to_owned(), b"b".to_vec()),
                ("owned/0/ebin/sub/c.beam".to_owned(), b"c".to_vec()),
            ]
        );
    }

    #[test]
    fn file_lists_stage_each_rel_once_and_skip_sources() {
        let dir = tempfile::tempdir().expect("scratch");
        let types = dir.path().join("dep.d.ts");
        fs::write(&types, b"export {};").expect("file");
        let config = dir.path().join("tsconfig.json");
        fs::write(&config, b"{}").expect("file");
        let list = dir.path().join("eslint-staged.txt");
        fs::write(
            &list,
            format!(
                "pkg/a.ts\t{config}\npkg/dep.d.ts\t{types}\npkg/tsconfig.json\t{config}\npkg/dep.d.ts\t{config}\n",
                config = config.display(),
                types = types.display(),
            ),
        )
        .expect("list");
        let entry = RequestTool {
            args: Vec::new(),
            binary: None,
            config_rel: None,
            dep_lists: Vec::new(),
            dialect: None,
            edition: None,
            env: Vec::new(),
            file_lists: vec![list],
            files: vec![("pkg/tsconfig.json".to_owned(), types.display().to_string())],
            path_tools: Vec::new(),
            search_paths: Vec::new(),
            upstream: vec![PathBuf::from("out/eslint.diag")],
        };
        let tool = real_tool(
            "eslint",
            &entry,
            None,
            &SourcePaths::of(&[("pkg/a.ts".to_owned(), "out/a.ts".to_owned())]),
        )
        .expect("tool");
        assert_eq!(
            tool.tool_files,
            [
                ("pkg/tsconfig.json".to_owned(), b"export {};".to_vec()),
                ("pkg/dep.d.ts".to_owned(), b"export {};".to_vec()),
            ]
        );
        let bad = dir.path().join("bad.txt");
        fs::write(&bad, b"no-tab\n").expect("list");
        let bad_entry = RequestTool {
            file_lists: vec![bad],
            files: Vec::new(),
            ..entry
        };
        match real_tool("eslint", &bad_entry, None, &SourcePaths::default()) {
            Err(RunnerError::UnreadableToolFile { detail, .. }) => {
                assert!(detail.contains("no-tab"), "{detail}");
            }
            Err(other) => panic!("unexpected error: {other:?}"),
            Ok(_) => panic!("a malformed file list must fail"),
        }
    }

    #[test]
    fn inputs_are_read_from_the_exec_path_under_the_workspace_name() {
        let dir = tempfile::tempdir().expect("scratch");
        let exec = dir.path().join("a.py");
        fs::write(&exec, b"x = 1\n").expect("source file");
        let mappings = [("a.py".to_owned(), exec.display().to_string())];
        let inputs = read_inputs(&mappings, unreadable_source).expect("inputs");
        assert_eq!(inputs.len(), 1);
        assert_eq!(inputs[0].path, "a.py");
        assert_eq!(inputs[0].bytes, b"x = 1\n");
        assert_eq!(
            read_inputs(&mappings, unreadable_sibling).expect("siblings")[0].path,
            "a.py"
        );
        assert_eq!(
            read_inputs(&mappings, unreadable_resolve).expect("resolves")[0].path,
            "a.py"
        );
        assert_eq!(read_inputs(&[], unreadable_source).expect("none"), []);
    }

    fn owned(items: &[&str]) -> Vec<String> {
        items.iter().map(|item| (*item).to_owned()).collect()
    }

    #[test]
    fn relative_paths_resolve_against_the_workspace_only_when_known() {
        assert_eq!(
            absolute(Some(Path::new("/work")), PathBuf::from("bin/ruff")),
            PathBuf::from("/work/bin/ruff")
        );
        assert_eq!(
            absolute(None, PathBuf::from("bin/ruff")),
            PathBuf::from("bin/ruff")
        );
        assert_eq!(
            absolute(Some(Path::new("/work")), PathBuf::from("/usr/bin/ruff")),
            PathBuf::from("/usr/bin/ruff")
        );
    }

    #[test]
    fn request_failures_name_the_request() {
        let missing = env::temp_dir().join("quality_runner_absent_request.json");
        match run_request(
            &missing.display().to_string(),
            &missing.display().to_string(),
            None,
        )
        .expect_err("missing request")
        {
            RunnerError::UnreadableRequest { path, detail } => {
                assert!(
                    path.ends_with("quality_runner_absent_request.json"),
                    "{path}"
                );
                assert!(!detail.is_empty(), "{path}");
            }
            other @ (RunnerError::Args { .. }
            | RunnerError::UnreadableSource { .. }
            | RunnerError::UnreadableSibling { .. }
            | RunnerError::UnreadableResolve { .. }
            | RunnerError::ExecFailed { .. }
                | RunnerError::PipelineFailed { .. }
            | RunnerError::InvalidResult { .. }
            | RunnerError::UnwritableOutput { .. }
            | RunnerError::UnreadableToolFile { .. }
            | RunnerError::BadRequest { .. }) => panic!("unexpected error: {other:?}"),
        }
        let dir = tempfile::tempdir().expect("scratch");
        let malformed = dir.path().join("malformed.json");
        fs::write(&malformed, b"{not json").expect("request file");
        match run_request(
            &malformed.display().to_string(),
            &dir.path().join("out.pb").display().to_string(),
            None,
        )
        .expect_err("malformed request")
        {
            RunnerError::BadRequest { detail } => assert!(!detail.is_empty(), "{detail}"),
            other @ (RunnerError::Args { .. }
            | RunnerError::UnreadableSource { .. }
            | RunnerError::UnreadableSibling { .. }
            | RunnerError::UnreadableResolve { .. }
            | RunnerError::ExecFailed { .. }
                | RunnerError::PipelineFailed { .. }
            | RunnerError::InvalidResult { .. }
            | RunnerError::UnwritableOutput { .. }
            | RunnerError::UnreadableToolFile { .. }
            | RunnerError::UnreadableRequest { .. }) => {
                panic!("unexpected error: {other:?}")
            }
        }
    }

    #[test]
    fn request_tools_become_real_tools() {
        let dir = tempfile::tempdir().expect("scratch");
        let file = dir.path().join("ruff.toml");
        fs::write(&file, b"line-length = 1\n").expect("tool file");
        let venv = dir.path().join("venv");
        let site = venv.join("lib/python3.12/site-packages");
        fs::create_dir_all(&site).expect("layout");
        let cwd = Some(PathBuf::from("/work"));
        let entry = RequestTool {
            args: Vec::new(),
            binary: Some(PathBuf::from("bin/ruff")),
            config_rel: Some("ruff.toml".to_owned()),
            dep_lists: Vec::new(),
            dialect: None,
            edition: Some("3.9".to_owned()),
            env: vec![
                ("B".to_owned(), "2".to_owned()),
                ("A".to_owned(), "1".to_owned()),
            ],
            file_lists: Vec::new(),
            files: vec![("ruff.toml".to_owned(), file.display().to_string())],
            path_tools: Vec::new(),
            search_paths: vec![venv],
            upstream: vec![PathBuf::from("out/ruff.diag")],
        };
        let tool =
            real_tool("ruff", &entry, cwd.as_deref(), &SourcePaths::default()).expect("tool");
        assert_eq!(tool.binary, PathBuf::from("/work/bin/ruff"));
        assert_eq!(tool.config_rel.as_deref(), Some("ruff.toml"));
        assert_eq!(tool.edition.as_deref(), Some("3.9"));
        assert_eq!(
            tool.tool_files,
            [("ruff.toml".to_owned(), b"line-length = 1\n".to_vec())]
        );
        assert_eq!(
            tool.extra_env,
            [
                ("B".to_owned(), "2".to_owned()),
                ("A".to_owned(), "1".to_owned())
            ]
        );
        assert_eq!(
            tool.upstream_diagnostics,
            [PathBuf::from("/work/out/ruff.diag")]
        );
        assert_eq!(tool.search_paths, [site]);
        let upstream_only = RequestTool {
            args: Vec::new(),
            binary: None,
            config_rel: None,
            dep_lists: Vec::new(),
            dialect: None,
            edition: None,
            env: Vec::new(),
            file_lists: Vec::new(),
            files: Vec::new(),
            path_tools: Vec::new(),
            search_paths: Vec::new(),
            upstream: vec![PathBuf::from("/abs/ty.diag")],
        };
        let ty_tool = real_tool(
            "ty",
            &upstream_only,
            cwd.as_deref(),
            &SourcePaths::default(),
        )
        .expect("upstream only");
        assert_eq!(ty_tool.binary, PathBuf::new());
        assert_eq!(
            ty_tool.upstream_diagnostics,
            [PathBuf::from("/abs/ty.diag")]
        );
        let missing = RequestTool {
            files: vec![(
                "ty.toml".to_owned(),
                dir.path().join("absent.toml").display().to_string(),
            )],
            ..upstream_only
        };
        match real_tool("ty", &missing, cwd.as_deref(), &SourcePaths::default()) {
            Err(RunnerError::UnreadableToolFile { detail, rel, tool }) => {
                assert_eq!(rel, "ty.toml");
                assert_eq!(tool, "ty");
                assert!(!detail.is_empty(), "{detail}");
            }
            Err(other) => panic!("unexpected error: {other:?}"),
            Ok(_) => panic!("an unreadable tool file must fail"),
        }
    }

    #[test]
    fn resolve_lists_keep_extensions_and_skip_taken_paths() {
        let dir = tempfile::tempdir().expect("scratch");
        let list = dir.path().join("opa-resolves.txt");
        fs::write(
            &list,
            "pkg/a.rego\tx/a.rego\npkg/b.rego\tx/b.rego\npkg/data.json\tx/data.json\npkg/c.rego\tx/c.rego\npkg/b.rego\ty/b.rego\n",
        )
        .expect("list");
        let request = RealRequest {
            capability: "typecheck".to_owned(),
            producer: "//pkg:policy".to_owned(),
            resolve_lists: vec![ResolveList {
                extensions: vec!["rego".to_owned()],
                list: list.clone(),
                strip_roots: None,
            }],
            resolves: vec![("pkg/c.rego".to_owned(), "z/c.rego".to_owned())],
            scratch_parent: None,
            siblings: Vec::new(),
            sources: vec![("pkg/a.rego".to_owned(), "x/a.rego".to_owned())],
            stages: Vec::new(),
            tools: BTreeMap::new(),
            unsafe_fixes: false,
        };
        assert_eq!(
            listed_resolves(&request).expect("resolves"),
            [
                ("pkg/c.rego".to_owned(), "z/c.rego".to_owned()),
                ("pkg/b.rego".to_owned(), "x/b.rego".to_owned()),
            ]
        );
        let every = RealRequest {
            resolve_lists: vec![ResolveList {
                extensions: Vec::new(),
                list,
                strip_roots: None,
            }],
            ..request.clone()
        };
        assert_eq!(listed_resolves(&every).expect("resolves").len(), 3);
        let bad = dir.path().join("bad.txt");
        fs::write(&bad, b"../escape.rego\tx/escape.rego\n").expect("list");
        let escaping = RealRequest {
            resolve_lists: vec![ResolveList {
                extensions: Vec::new(),
                list: bad,
                strip_roots: None,
            }],
            ..request
        };
        assert!(matches!(
            listed_resolves(&escaping),
            Err(RunnerError::UnreadableResolve { .. })
        ));
    }

    #[test]
    fn resolve_lists_strip_the_longest_root() {
        let dir = tempfile::tempdir().expect("scratch");
        let list = dir.path().join("buf-resolves.txt");
        fs::write(
            &list,
            "bin/api/_virtual_imports/api/v1/a.proto\tbin/api/_virtual_imports/api/v1/a.proto\n\
             external/wkt/src/google/any.proto\texternal/wkt/src/google/any.proto\n\
             pkg/b.proto\tpkg/b.proto\n\
             bin/c.proto\tbin/c.proto\n",
        )
        .expect("list");
        let roots = dir.path().join("buf-roots.txt");
        fs::write(
            &roots,
            "bin\nexternal/wkt/src\nbin/api/_virtual_imports/api\n",
        )
        .expect("roots");
        let request = RealRequest {
            capability: "lint".to_owned(),
            producer: "//api:api".to_owned(),
            resolve_lists: vec![ResolveList {
                extensions: Vec::new(),
                list,
                strip_roots: Some(roots),
            }],
            resolves: Vec::new(),
            scratch_parent: None,
            siblings: Vec::new(),
            sources: vec![("c.proto".to_owned(), "c.proto".to_owned())],
            stages: Vec::new(),
            tools: BTreeMap::new(),
            unsafe_fixes: false,
        };
        assert_eq!(
            listed_resolves(&request).expect("resolves"),
            [
                (
                    "v1/a.proto".to_owned(),
                    "bin/api/_virtual_imports/api/v1/a.proto".to_owned()
                ),
                (
                    "google/any.proto".to_owned(),
                    "external/wkt/src/google/any.proto".to_owned()
                ),
                ("pkg/b.proto".to_owned(), "pkg/b.proto".to_owned()),
            ]
        );
        let missing = RealRequest {
            resolve_lists: vec![ResolveList {
                strip_roots: Some(dir.path().join("absent.txt")),
                ..request.resolve_lists[0].clone()
            }],
            ..request
        };
        assert!(matches!(
            listed_resolves(&missing),
            Err(RunnerError::UnreadableResolve { .. })
        ));
    }

    #[test]
    fn site_packages_prefers_the_wheel_install_layout() {
        let root = tempfile::tempdir().expect("tempdir");
        let site = root.path().join("lib/python3.12/site-packages");
        fs::create_dir_all(&site).expect("layout");
        assert_eq!(site_packages(root.path().to_path_buf()), site);
        let bare = tempfile::tempdir().expect("tempdir");
        assert_eq!(
            site_packages(bare.path().to_path_buf()),
            bare.path().to_path_buf()
        );
    }
}
