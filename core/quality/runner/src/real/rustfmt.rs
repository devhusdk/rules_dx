use quality_adapter::ToolSeverity;
use quality_adapter::parsers::common::FileFinding;
use quality_adapter::parsers::rustfmt::parse_rustfmt;
use quality_commands::commands;
use quality_commands::exec::ChildOutput;

use super::check::ToolDef;
use super::real_fix::Outcome;
use super::split::SplitCheck;
use super::{
    Invocation, ParseError, Path, RealBackend, RealTool, RunnerError, Scratch, StagedPair,
    StagedScratch, execution, missing_base, parsed,
};

const TOOL_ID: &str = "rustfmt";

pub(super) const TOOL: ToolDef = ToolDef {
    id: "rustfmt",
    run: |backend, call| backend.check_rustfmt(call.tool, call.staged),
};

pub(super) const SPLIT: SplitCheck = SplitCheck {
    each_file: false,
    id: "rustfmt",
    invocation: Some(|input| {
        RealBackend::rustfmt_invocation(input.tool, input.refs, input.config, true)
    }),
    per_file_on_failure: |_| false,
};

impl RealBackend {
    pub(super) fn check_rustfmt(
        &self,
        tool: &RealTool,
        staged: &StagedScratch,
    ) -> Result<Vec<FileFinding>, RunnerError> {
        let config = self.config_abs(TOOL_ID, tool, &staged.scratch)?;
        let refs: Vec<&Path> = staged.pairs.iter().map(|pair| pair.1.as_path()).collect();
        let invocation = Self::rustfmt_invocation(tool, &refs, config.as_deref(), true)?;
        let out = self.run(TOOL_ID, tool, &invocation, &staged.scratch)?;
        let owned = absolute_names(&staged.pairs);
        let mut kept = Vec::new();
        for found in parse_staged(staged.scratch.root(), &staged_names(staged), &out)? {
            if owned.contains(&found.file) {
                if !kept.contains(&found) {
                    kept.push(found);
                }
            } else if found.finding.severity == ToolSeverity::Error {
                let workspace = staged
                    .sibling_pairs
                    .iter()
                    .chain(&staged.resolve_pairs)
                    .find(|pair| pair.1.as_os_str() == found.file.as_str())
                    .map_or(found.file.as_str(), |pair| pair.0.as_str());
                return Err(execution(
                    TOOL_ID,
                    format!(
                        "rustfmt cannot parse supporting file {workspace}: {}",
                        found.finding.message
                    ),
                ));
            }
        }
        Ok(kept)
    }

    pub(super) fn rustfmt_fix_invocation(
        &self,
        tool: &RealTool,
        refs: &[&Path],
        scratch: &Scratch,
    ) -> Result<Invocation, RunnerError> {
        let config = self.config_abs(TOOL_ID, tool, scratch)?;
        Self::rustfmt_invocation(tool, refs, config.as_deref(), false)
    }

    /// The rustfmt spawn for `refs`: `check` reports instead of rewriting; the config and edition are required.
    pub(super) fn rustfmt_invocation(
        tool: &RealTool,
        refs: &[&Path],
        config: Option<&Path>,
        check: bool,
    ) -> Result<Invocation, RunnerError> {
        let Some(cfg) = config else {
            return Err(missing_base(TOOL_ID));
        };
        Ok(commands::rustfmt(
            &tool.binary,
            refs,
            cfg,
            Self::rustfmt_edition(tool)?,
            check,
        ))
    }
}

fn absolute_names(pairs: &[StagedPair]) -> Vec<String> {
    pairs
        .iter()
        .map(|pair| pair.1.to_string_lossy().into_owned())
        .collect()
}

fn resolved_name(name: &str) -> Option<String> {
    use std::fs;
    let canonical = fs::canonicalize(name).ok()?;
    let plain = dx_path::without_verbatim(&canonical)
        .to_string_lossy()
        .into_owned();
    (plain != name).then_some(plain)
}

fn failure(root: &Path, out: &ChildOutput, detail: Option<String>) -> RunnerError {
    let root_text = root.to_string_lossy().into_owned();
    let stderr = String::from_utf8_lossy(&out.stderr).trim().to_owned();
    let message = detail
        .into_iter()
        .chain(Some(stderr).filter(|text| !text.is_empty()))
        .collect::<Vec<_>>()
        .join("; ")
        .replace(&format!("{root_text}/"), "")
        .replace(&format!("{root_text}\\"), "");
    let status = out
        .code
        .map_or_else(|| "a signal".to_owned(), |code| format!("exit {code}"));
    execution(TOOL_ID, format!("rustfmt failed with {status}: {message}"))
}

fn staged_names(staged: &StagedScratch) -> Vec<String> {
    absolute_names(&staged.pairs)
        .into_iter()
        .chain(absolute_names(&staged.sibling_pairs))
        .chain(absolute_names(&staged.resolve_pairs))
        .collect()
}

fn parse_staged(
    root: &Path,
    names: &[String],
    out: &ChildOutput,
) -> Result<Vec<FileFinding>, RunnerError> {
    let resolved: Vec<(String, &String)> = names
        .iter()
        .filter_map(|name| Some((resolved_name(name)?, name)))
        .collect();
    let known: Vec<&str> = names
        .iter()
        .map(String::as_str)
        .chain(resolved.iter().map(|pair| pair.0.as_str()))
        .collect();
    match parse_rustfmt(&out.stdout, &out.stderr, out.code, &known).map(|found| {
        found
            .into_iter()
            .map(|mut finding| {
                if let Some(&(_, original)) = resolved.iter().find(|pair| pair.0 == finding.file) {
                    finding.file.clone_from(original);
                }
                finding
            })
            .collect::<Vec<_>>()
    }) {
        Ok(found) => Ok(found),
        Err(err) if out.code != Some(0) => {
            let detail = (matches!(err, ParseError::UnknownFile { .. })
                || !out.stdout.trim_ascii().is_empty())
            .then(|| err.to_string());
            Err(failure(root, out, detail))
        }
        Err(err) => parsed(TOOL_ID, Err(err)),
    }
}

pub(super) fn fix_outcome(root: &Path, names: &[String], out: &ChildOutput) -> Outcome {
    if out.code == Some(0i32) {
        return Outcome::Fixed;
    }
    match parse_staged(root, names, out) {
        Ok(found)
            if !found.is_empty()
                && found
                    .iter()
                    .all(|entry| entry.finding.severity == ToolSeverity::Error) =>
        {
            Outcome::Kept
        }
        Ok(_) => Outcome::Failed(failure(root, out, None)),
        Err(err) => Outcome::Failed(err),
    }
}
