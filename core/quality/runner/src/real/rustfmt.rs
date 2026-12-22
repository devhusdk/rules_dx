use quality_commands::commands;
use quality_commands::exec::ChildOutput;
use quality_finding::ToolSeverity;
use quality_finding::common::FileFinding;

use super::check::ToolDef;
use super::real_fix::Outcome;
use super::split::SplitCheck;
use super::{
    Invocation, Path, RealBackend, RealTool, RunnerError, Scratch, StagedPair, StagedScratch,
    failed, missing_base, parse_child_in,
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
        let config = Self::config_abs(TOOL_ID, tool, &staged.scratch)?;
        let refs: Vec<&Path> = staged.pairs.iter().map(|pair| pair.1.as_path()).collect();
        let invocation = Self::rustfmt_invocation(tool, &refs, config.as_deref(), true)?;
        let out = self.run(TOOL_ID, tool, &invocation, &staged.scratch)?;
        let owned = absolute_names(&staged.pairs);
        let names: Vec<&str> = owned.iter().map(String::as_str).collect();
        let around_pairs: Vec<&StagedPair> = staged
            .sibling_pairs
            .iter()
            .chain(&staged.resolve_pairs)
            .collect();
        let around_names: Vec<String> = around_pairs
            .iter()
            .map(|pair| pair.1.to_string_lossy().into_owned())
            .collect();
        let around: Vec<(&str, &str)> = around_names
            .iter()
            .zip(&around_pairs)
            .map(|(name, pair)| (name.as_str(), pair.0.as_str()))
            .collect();
        parse(staged.scratch.root(), &names, &around, out)
    }

    pub(super) fn rustfmt_fix_invocation(
        tool: &RealTool,
        refs: &[&Path],
        scratch: &Scratch,
    ) -> Result<Invocation, RunnerError> {
        let config = Self::config_abs(TOOL_ID, tool, scratch)?;
        Self::rustfmt_invocation(tool, refs, config.as_deref(), false)
    }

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

fn parse(
    root: &Path,
    names: &[&str],
    around: &[(&str, &str)],
    out: ChildOutput,
) -> Result<Vec<FileFinding>, RunnerError> {
    parse_child_in(
        TOOL_ID,
        TOOL_ID,
        out,
        &quality_parse::Batch {
            around,
            config: None,
            cwd: root,
            docs: &[],
            names,
            rels: &[],
            staged: names,
            subject: None,
            texts: &[],
        },
    )
}

pub(super) fn fix_outcome(root: &Path, names: &[String], out: &ChildOutput) -> Outcome {
    if out.code == Some(0i32) {
        return Outcome::Fixed;
    }
    let known: Vec<&str> = names.iter().map(String::as_str).collect();
    match parse(root, &known, &[], out.clone()) {
        Ok(found)
            if !found.is_empty()
                && found
                    .iter()
                    .all(|entry| entry.finding.severity == ToolSeverity::Error) =>
        {
            Outcome::Kept
        }
        Ok(_) => Outcome::Failed(failed(quality_parse::rustfmt_failure(
            TOOL_ID,
            root,
            &quality_parse::Output {
                code: out.code,
                stderr: out.stderr.clone(),
                stdout: out.stdout.clone(),
            },
            None,
        ))),
        Err(err) => Outcome::Failed(err),
    }
}
