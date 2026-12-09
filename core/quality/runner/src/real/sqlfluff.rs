use alloc::collections::BTreeMap;
use core::fmt::Display;
use quality_adapter::parsers::sqlfluff::parse_sqlfluff;
use quality_finding::common::FileFinding;
use std::path::{Path, PathBuf};

use quality_commands::commands;
use quality_preflight::{sqlfluff_config, sqlfluff_preflight};

use super::check::ToolDef;
use super::{
    RealBackend, RealTool, RunnerError, Scratch, StagedScratch, execution, missing_base, parsed,
};

pub(super) const TOOL: ToolDef = ToolDef {
    id: "sqlfluff",
    run: |backend, call| match call.config {
        Some(bound) => backend.check_sqlfluff(
            call.tool_id,
            call.tool,
            call.staged,
            bound,
            call.capability == "format",
        ),
        None => Err(missing_base(call.tool_id)),
    },
};

struct ConfigRun {
    config: PathBuf,
    files: Vec<PathBuf>,
    merged: Option<String>,
}

/// One sqlfluff spawn: the files that share a config and a dialect.
pub(super) struct SqlfluffRun {
    pub config: PathBuf,
    pub dialect: &'static str,
    pub files: Vec<PathBuf>,
    /// The text of `config` when it is a merge of nested configs written under the scratch, which a split plan has exec write.
    pub merged: Option<String>,
}

impl RealBackend {
    pub(super) fn check_sqlfluff(
        &self,
        tool_id: &str,
        tool: &RealTool,
        staged: &StagedScratch,
        config: &Path,
        format: bool,
    ) -> Result<Vec<FileFinding>, RunnerError> {
        use std::fs;
        if !tool.upstream_diagnostics.is_empty() {
            return Err(execution(
                tool_id,
                "sqlfluff has no delegated mode".to_owned(),
            ));
        }
        let files: Vec<&Path> = staged.pairs.iter().map(|pair| pair.1.as_path()).collect();
        let runs = plan_sqlfluff(tool_id, tool, &staged.scratch, config, &files)?;
        for file in &files {
            if let Ok(text) = fs::read_to_string(file) {
                sqlfluff_preflight::check_inline_config(&text)
                    .map_err(|err| execution(tool_id, format!("{err} (in {})", file.display())))?;
            }
        }
        let mut findings = Vec::new();
        for run in &runs {
            let run_files: Vec<&Path> = run.files.iter().map(PathBuf::as_path).collect();
            let invocation = if format {
                commands::sqlfluff_format_check(&tool.binary, &run_files, &run.config, run.dialect)
            } else {
                commands::sqlfluff_check(&tool.binary, &run_files, &run.config, run.dialect)
            };
            let out = self.run(tool_id, tool, &invocation, &staged.scratch)?;
            let names: Vec<String> = run_files
                .iter()
                .map(|path| path.to_string_lossy().into_owned())
                .collect();
            let strs: Vec<&str> = names.iter().map(String::as_str).collect();
            findings.extend(parsed(
                tool_id,
                parse_sqlfluff(&out.stdout, &out.stderr, out.code, &strs),
            )?);
        }
        Ok(findings)
    }
}

fn file_dialect(tool_id: &str, tool: &RealTool, file: &Path) -> Result<&'static str, RunnerError> {
    if let Some(name) = tool.dialect.as_deref() {
        return sqlfluff_preflight::DIALECTS
            .iter()
            .find(|known| **known == name)
            .copied()
            .ok_or_else(|| execution(tool_id, format!("sqlfluff has no `{name}` dialect")));
    }
    let basename = file
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("");
    match sqlfluff_preflight::suffix_dialect(basename) {
        Some(suffix) => sqlfluff_preflight::dialect_from_sql_library(suffix)
            .map_err(|err| execution(tool_id, err)),
        None => Ok("ansi"),
    }
}

pub(super) fn plan_sqlfluff(
    tool_id: &str,
    tool: &RealTool,
    scratch: &Scratch,
    bound: &Path,
    files: &[&Path],
) -> Result<Vec<SqlfluffRun>, RunnerError> {
    let runs = plan_configs(tool_id, tool, scratch, bound, files)?;
    let mut split = Vec::new();
    for run in runs {
        let mut by_dialect: BTreeMap<&'static str, Vec<PathBuf>> = BTreeMap::new();
        for file in run.files {
            by_dialect
                .entry(file_dialect(tool_id, tool, &file)?)
                .or_default()
                .push(file);
        }
        for (dialect, dialect_files) in by_dialect {
            split.push(SqlfluffRun {
                config: run.config.clone(),
                dialect,
                files: dialect_files,
                merged: run.merged.clone(),
            });
        }
    }
    Ok(split)
}

fn plan_configs(
    tool_id: &str,
    tool: &RealTool,
    scratch: &Scratch,
    bound: &Path,
    files: &[&Path],
) -> Result<Vec<ConfigRun>, RunnerError> {
    use std::fs;
    // A split plan runs before the config is staged, so the bound bytes stand in for the file.
    let read_error = |err: &dyn Display| execution(tool_id, format!("read config: {err}"));
    let text = tool.bound_config().map_or_else(
        || fs::read_to_string(bound).map_err(|err| read_error(&err)),
        |bytes| String::from_utf8(bytes.to_vec()).map_err(|err| read_error(&err)),
    )?;
    sqlfluff_preflight::check_config(&text).map_err(|err| execution(tool_id, err))?;
    let mut nested = Vec::new();
    for entry in &tool.tool_files {
        let rel = &entry.0;
        let bytes = &entry.1;
        let basename = rel.rsplit(['/', '\\']).next().unwrap_or(rel);
        if basename != ".sqlfluff" || tool.config_rel.as_deref() == Some(rel.as_str()) {
            continue;
        }
        let nested_text = String::from_utf8(bytes.clone())
            .map_err(|err| execution(tool_id, format!("{rel}: not UTF-8: {err}")))?;
        sqlfluff_preflight::check_config(&nested_text)
            .map_err(|err| execution(tool_id, format!("{rel}: {err}")))?;
        nested.push((rel.replace('\\', "/"), nested_text));
    }
    if nested.is_empty() || files.is_empty() {
        if files.is_empty() {
            return Ok(Vec::new());
        }
        return Ok(vec![ConfigRun {
            config: bound.to_path_buf(),
            files: files.iter().map(|file| file.to_path_buf()).collect(),
            merged: None,
        }]);
    }
    let mut by_rel: BTreeMap<String, &Path> = BTreeMap::new();
    for file in files {
        let rel = file.strip_prefix(scratch.root()).map_err(|error| {
            execution(
                tool_id,
                format!("{} is outside the scratch: {error}", file.display()),
            )
        })?;
        let _unused = by_rel.insert(rel.to_string_lossy().replace('\\', "/"), file);
    }
    let rels: Vec<String> = by_rel.keys().cloned().collect();
    let groups = sqlfluff_config::group(&text, &nested, &rels)
        .map_err(|err| execution(tool_id, format!("merge nested sqlfluff configs: {err}")))?;
    let dir = scratch.root().join(".dx-sqlfluff");
    fs::create_dir_all(&dir)
        .map_err(|err| execution(tool_id, format!("create {}: {err}", dir.display())))?;
    let mut runs = Vec::with_capacity(groups.len());
    for (index, group) in groups.iter().enumerate() {
        let (config, merged) = match group.merged.as_ref() {
            None => (bound.to_path_buf(), None),
            Some(merged) => {
                sqlfluff_preflight::check_config(merged).map_err(|err| {
                    execution(
                        tool_id,
                        format!(
                            "{} merged with {}: {err}",
                            bound.display(),
                            group.layers.join(", ")
                        ),
                    )
                })?;
                let path = dir.join(format!("{index}.sqlfluff"));
                fs::write(&path, merged).map_err(|err| {
                    execution(tool_id, format!("write {}: {err}", path.display()))
                })?;
                (path, Some(merged.clone()))
            }
        };
        runs.push(ConfigRun {
            config,
            merged,
            files: group
                .files
                .iter()
                .filter_map(|rel| by_rel.get(rel).map(|path| path.to_path_buf()))
                .collect(),
        });
    }
    Ok(runs)
}
