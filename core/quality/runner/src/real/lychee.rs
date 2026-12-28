use std::path::{Path, PathBuf};

use quality_commands::commands;
use quality_exec_schema::schema::{SCRATCH, literal_glob};
use quality_preflight::page_links;

use super::split::{CheckInput, SplitCheck};
use super::{RealTool, RunnerError, execution};

const FALLBACK: &str = "fallback_extensions";
const LIST: &str = "dx-lychee-files.txt";

pub(super) fn made_files(
    tool_id: &str,
    input: &CheckInput<'_>,
) -> Result<Vec<(PathBuf, String)>, RunnerError> {
    if input.documents.is_empty() {
        return Ok(Vec::new());
    }
    let mut pages = input.documents.iter();
    let mut made = Vec::with_capacity(input.documents.len() + 1);
    let mut listed = Vec::with_capacity(input.files.len());
    for file in input.files {
        let mut read = file.clone();
        if page_links::lists_links(file) {
            let page = pages
                .next()
                .ok_or_else(|| execution(tool_id, format!("plan made no page for {file}")))?;
            read = page_links::page_path(file);
            made.push((input.scratch_root.join(&read), page.clone()));
        }
        listed.push(format!("{SCRATCH}/{}\n", literal_glob(&read)));
    }
    made.push((input.scratch_root.join(LIST), listed.concat()));
    Ok(made)
}

fn sets_fallback(tool: &RealTool) -> bool {
    tool.bound_config().is_some_and(|config| {
        String::from_utf8_lossy(config)
            .lines()
            .any(|line| line.trim_start().starts_with(FALLBACK))
    })
}

fn is_online(tool: &RealTool) -> bool {
    tool.extra_env
        .iter()
        .any(|entry| entry.0 == "DX_LINT_ONLINE" && entry.1 == "1")
}

fn builder(tool: &RealTool) -> Option<commands::SiteBuilder> {
    tool.extra_env
        .iter()
        .find(|entry| entry.0 == "DX_SITE_BUILDER")
        .and_then(|entry| commands::SiteBuilder::named(&entry.1))
}

fn root(tool: &RealTool, workspace: &Path) -> Option<PathBuf> {
    match tool
        .extra_env
        .iter()
        .find(|entry| entry.0 == "DX_SITE_ROOT")
    {
        None => Some(workspace.to_owned()),
        Some((_, root)) if root.is_empty() => None,
        Some((_, root)) if root == "." => Some(workspace.to_owned()),
        Some((_, root)) => Some(workspace.join(root)),
    }
}

pub(super) const SPLIT: SplitCheck = SplitCheck {
    each_file: false,
    id: "lychee",
    invocation: Some(|input| {
        let list = (!input.documents.is_empty()).then(|| input.scratch_root.join(LIST));
        let files = list
            .as_deref()
            .map_or(commands::LycheeFiles::Named(input.refs), |list| {
                commands::LycheeFiles::Listed {
                    fallback: !sets_fallback(input.tool),
                    list,
                }
            });
        Ok(commands::lychee_check(
            &input.tool.binary,
            &files,
            root(input.tool, input.scratch_root).as_deref(),
            is_online(input.tool),
            input.config,
            builder(input.tool),
        ))
    }),
    per_file_on_failure: |_| false,
};
