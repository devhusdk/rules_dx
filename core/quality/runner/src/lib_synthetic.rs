use alloc::collections::BTreeMap;

use quality_parse::outcome::{assemble, validate_request};
use quality_result::proto::{Diagnostic, QualityResult, Severity};

use super::{
    FileInput, RunnerError, StageSpec, Texts, full_selection, max_rounds_for_capability,
    run_convergence,
};

pub(crate) const SYNTHETIC_TOOLS: &[&str] = &["fmt-a", "lint-a", "lint-b"];

pub(crate) fn trim_trailing_whitespace(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for line in text.split_inclusive('\n') {
        match line.strip_suffix('\n') {
            Some(body) => {
                out.push_str(body.trim_end_matches([' ', '\t']));
                out.push('\n');
            }
            None => out.push_str(line.trim_end_matches([' ', '\t'])),
        }
    }
    out
}

pub(crate) fn apply_synthetic(tool_id: &str, text: &str) -> String {
    match tool_id {
        "lint-a" => text.replace("BAD", "GOOD"),
        "fmt-a" => trim_trailing_whitespace(text),
        _ => text.to_owned(),
    }
}

pub(crate) fn collect_diagnostics(tool_id: &str, path: &str, text: &str) -> Vec<Diagnostic> {
    let mut out = Vec::new();
    let (needle, severity, message) = match tool_id {
        "lint-a" => (
            "BAD",
            i32::from(Severity::Warning),
            "synthetic lint-a finding",
        ),
        "lint-b" => (
            "FAIL",
            i32::from(Severity::Error),
            "synthetic lint-b finding",
        ),
        _ => return out,
    };
    for (offset, _) in text.match_indices(needle) {
        out.push(Diagnostic {
            severity,
            message: message.to_owned(),
            tool_id: tool_id.to_owned(),
            path: path.to_owned(),
            start_byte: u64::try_from(offset).ok(),
            end_byte: u64::try_from(offset + needle.len()).ok(),
            fixable: false,
            related: Vec::new(),
            unfixable_reason: String::new(),
            build_dep: None,
            ..Diagnostic::default()
        });
    }
    out
}

pub(crate) fn stage(tool: &str, classes: &[&str], sources: &[&str]) -> StageSpec {
    StageSpec {
        tool_id: tool.to_owned(),
        class_ids: classes.iter().map(ToString::to_string).collect(),
        source_paths: sources.iter().map(ToString::to_string).collect(),
    }
}

pub(crate) fn per_path<F: FnMut(&str, &str, &str) -> Result<String, RunnerError>>(
    mut apply: F,
) -> impl FnMut(usize, &StageSpec, &Texts, &[String]) -> Result<Texts, RunnerError> {
    move |_, stage, current, targets| {
        let mut out = BTreeMap::new();
        for path in targets {
            let body = current
                .get(path)
                .ok_or_else(|| RunnerError::MissingFile { path: path.clone() })?;
            let _unused = out.insert(path.clone(), apply(&stage.tool_id, path, body)?);
        }
        Ok(out)
    }
}

pub(crate) fn run_pipeline(
    producer: &str,
    capability: &str,
    stages: &[StageSpec],
    files: &[FileInput],
) -> Result<QualityResult, RunnerError> {
    let (capability_value, initial) =
        validate_request(producer, capability, stages, files, |tool| {
            SYNTHETIC_TOOLS.contains(&tool)
        })?;
    let mut initial_diagnostics = Vec::new();
    for stage in stages {
        for path in &stage.source_paths {
            let body = initial
                .get(path)
                .ok_or_else(|| RunnerError::MissingFile { path: path.clone() })?;
            initial_diagnostics.extend(collect_diagnostics(&stage.tool_id, path, body));
        }
    }
    let (terminal, completed_rounds, convergence) = run_convergence(
        &initial,
        stages,
        max_rounds_for_capability(capability),
        &full_selection(stages),
        per_path(|tool, _path, text| Ok(apply_synthetic(tool, text))),
    )?;
    let terminal_diagnostics = if terminal == initial {
        initial_diagnostics.clone()
    } else {
        let mut diagnostics = Vec::new();
        for stage in stages {
            for path in &stage.source_paths {
                let body = terminal
                    .get(path)
                    .ok_or_else(|| RunnerError::MissingFile { path: path.clone() })?;
                diagnostics.extend(collect_diagnostics(&stage.tool_id, path, body));
            }
        }
        diagnostics
    };
    assemble(
        producer,
        capability_value,
        stages,
        &initial,
        &terminal,
        (initial_diagnostics, terminal_diagnostics),
        (completed_rounds, convergence),
    )
}
