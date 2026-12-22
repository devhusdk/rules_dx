use alloc::collections::BTreeMap;

use quality_parse::session::{StageCall, run_stages_with};
use quality_result::proto::{Diagnostic, QualityResult, Severity};

use super::{
    FileInput, RunnerError, StageSpec, Texts, full_selection, max_rounds_for_capability,
    run_convergence,
};

pub(crate) const PRODUCER: &str = "//core/quality:test";

pub(crate) fn apply_synthetic(tool_id: &str, _path: &str, text: &str) -> String {
    match tool_id {
        "lint-a" => text.replace("BAD", "GOOD"),
        "fmt-a" => text.replace(" \n", "\n"),
        _ => text.to_owned(),
    }
}

fn collect_diagnostics(tool_id: &str, files: &Texts) -> Vec<Diagnostic> {
    let (needle, severity) = match tool_id {
        "lint-a" => ("BAD", Severity::Warning),
        "lint-b" => ("FAIL", Severity::Error),
        _ => return Vec::new(),
    };
    files
        .iter()
        .flat_map(|(path, text)| {
            text.match_indices(needle)
                .map(move |(offset, _)| Diagnostic {
                    end_byte: u64::try_from(offset + needle.len()).ok(),
                    message: format!("found {needle}"),
                    path: path.clone(),
                    severity: i32::from(severity),
                    start_byte: u64::try_from(offset).ok(),
                    tool_id: tool_id.to_owned(),
                    ..Diagnostic::default()
                })
        })
        .collect()
}

pub(crate) fn stage(tool: &str, sources: &[&str]) -> StageSpec {
    StageSpec {
        class_ids: vec!["rust".to_owned()],
        source_paths: sources.iter().map(ToString::to_string).collect(),
        tool_id: tool.to_owned(),
    }
}

pub(crate) fn texts(files: &[(&str, &str)]) -> Texts {
    files
        .iter()
        .map(|&(path, body)| (path.to_owned(), body.to_owned()))
        .collect()
}

pub(crate) fn file(path: &str, body: &str) -> FileInput {
    FileInput {
        bytes: body.as_bytes().to_vec(),
        path: path.to_owned(),
    }
}

pub(crate) fn per_path<F: FnMut(&str, &str, &str) -> String>(
    mut apply: F,
) -> impl FnMut(usize, &StageSpec, &Texts, &[String]) -> Result<Texts, RunnerError> {
    move |_, stage, current, targets| {
        targets
            .iter()
            .map(|path| {
                let body = current
                    .get(path)
                    .ok_or_else(|| RunnerError::MissingFile { path: path.clone() })?;
                Ok((path.clone(), apply(&stage.tool_id, path, body)))
            })
            .collect::<Result<BTreeMap<_, _>, _>>()
    }
}

pub(crate) fn run_pipeline_with(
    (producer, capability): (&str, &str),
    stages: &[StageSpec],
    files: &[FileInput],
    fixer: impl FnMut(&str, &str, &str) -> String,
    mut seen: impl FnMut(&StageCall<'_>),
) -> Result<QualityResult, RunnerError> {
    let seen = core::cell::RefCell::new(&mut seen);
    run_stages_with(
        producer,
        capability,
        stages,
        (files, &[], &[]),
        |tool| ["fmt-a", "lint-a", "lint-b"].contains(&tool),
        |initial, _known| {
            run_convergence(
                initial,
                stages,
                max_rounds_for_capability(capability),
                &full_selection(stages),
                per_path(fixer),
            )
        },
        |call| {
            (seen.borrow_mut())(call);
            Ok(collect_diagnostics(&call.stage.tool_id, call.files))
        },
    )
}

pub(crate) fn run_pipeline(
    capability: &str,
    stages: &[StageSpec],
    files: &[FileInput],
) -> Result<QualityResult, RunnerError> {
    run_pipeline_with(
        (PRODUCER, capability),
        stages,
        files,
        apply_synthetic,
        |_| {},
    )
}
