use alloc::collections::BTreeMap;
use core::fmt::Display;
use std::path::{Path, PathBuf};

use quality_preflight::{sqlfluff_config, sqlfluff_preflight};

use super::{RealTool, RunnerError, Scratch, execution};

struct ConfigRun {
    config: PathBuf,
    dialect: Option<&'static str>,
    files: Vec<PathBuf>,
    merged: Option<String>,
}

pub(super) struct SqlfluffRun {
    pub config: PathBuf,
    pub dialect: &'static str,
    pub files: Vec<PathBuf>,
    pub merged: Option<String>,
}

fn file_dialect(
    tool_id: &str,
    tool: &RealTool,
    configured: Option<&'static str>,
    file: &Path,
) -> Result<&'static str, RunnerError> {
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
        None => Ok(configured.unwrap_or("ansi")),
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
                .entry(file_dialect(tool_id, tool, run.dialect, &file)?)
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
    let read_error = |err: &dyn Display| execution(tool_id, format!("read config: {err}"));
    let text = tool.bound_config().map_or_else(
        || fs::read_to_string(bound).map_err(|err| read_error(&err)),
        |bytes| String::from_utf8(bytes.to_vec()).map_err(|err| read_error(&err)),
    )?;
    let dialect = sqlfluff_preflight::check_config(&text).map_err(|err| execution(tool_id, err))?;
    let (base, base_rel) = if tool.nested {
        ("", None)
    } else {
        (text.as_str(), tool.config_rel.as_deref())
    };
    let mut nested = Vec::new();
    for entry in &tool.tool_files {
        let rel = &entry.0;
        let bytes = &entry.1;
        let basename = rel.rsplit(['/', '\\']).next().unwrap_or(rel);
        if basename != ".sqlfluff" || base_rel == Some(rel.as_str()) {
            continue;
        }
        let nested_text = String::from_utf8(bytes.clone())
            .map_err(|err| execution(tool_id, format!("{rel}: not UTF-8: {err}")))?;
        let _dialect = sqlfluff_preflight::check_config(&nested_text)
            .map_err(|err| execution(tool_id, format!("{rel}: {err}")))?;
        nested.push((rel.replace('\\', "/"), nested_text));
    }
    if nested.is_empty() || files.is_empty() {
        if files.is_empty() {
            return Ok(Vec::new());
        }
        return Ok(vec![ConfigRun {
            config: bound.to_path_buf(),
            dialect,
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
    let groups = sqlfluff_config::group(base, &nested, &rels)
        .map_err(|err| execution(tool_id, format!("merge nested sqlfluff configs: {err}")))?;
    let dir = scratch.root().join(".dx-sqlfluff");
    fs::create_dir_all(&dir)
        .map_err(|err| execution(tool_id, format!("create {}: {err}", dir.display())))?;
    let mut runs = Vec::with_capacity(groups.len());
    for (index, group) in groups.iter().enumerate() {
        let (config, dialect, merged) = match group.merged.as_ref() {
            None => (bound.to_path_buf(), dialect, None),
            Some(merged) => {
                let merged_dialect = sqlfluff_preflight::check_config(merged).map_err(|err| {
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
                (path, merged_dialect, Some(merged.clone()))
            }
        };
        runs.push(ConfigRun {
            config,
            dialect,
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
