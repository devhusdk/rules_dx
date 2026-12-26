#[cfg(test)]
#[path = "unrecognized_tests.rs"]
mod tests;
use crate::group_lines;
use alloc::collections::{BTreeMap, BTreeSet};
use dx_error::DxError;
use dx_error::notice::NoticeCode;
use dx_exec_core::common::{Env, emit_built};
use dx_output::{NoticeEvent, OutputMode, notice_event};
use dx_plan::args::QualityRequest;
use dx_plan::plan::UNRECOGNIZED_OUTPUT_GROUP;
use std::path::Path;

const NEXT: &str =
    "declare these files with a rule from `@rules_dx//<language>:defs.bzl` so that dx checks them";

pub(crate) type Unrecognized = BTreeMap<String, BTreeSet<String>>;

pub(crate) fn read(
    events: &dx_bep::OutputEvents,
    foreign: &dx_bep::Foreign,
    workspace: &Path,
) -> Result<Unrecognized, DxError> {
    let mut found = Unrecognized::new();
    let lines = group_lines(events, UNRECOGNIZED_OUTPUT_GROUP, foreign, workspace)?;
    for (kind, path) in lines
        .values()
        .flatten()
        .filter_map(|line| line.split_once('\t'))
    {
        let _added = found
            .entry(kind.to_owned())
            .or_default()
            .insert(path.to_owned());
    }
    Ok(found)
}

pub(crate) fn unnamed(
    found: &Unrecognized,
    checked: &BTreeMap<String, [u8; 32]>,
    named: &mut BTreeSet<String>,
) -> Vec<(String, Vec<String>)> {
    let fresh: Vec<(String, Vec<String>)> = found
        .iter()
        .map(|(kind, paths)| {
            let left = paths
                .iter()
                .filter(|path| !checked.contains_key(*path) && !named.contains(*path))
                .cloned()
                .collect::<Vec<_>>();
            (kind.clone(), left)
        })
        .filter(|(_, paths)| !paths.is_empty())
        .collect();
    named.extend(fresh.iter().flat_map(|(_, paths)| paths.iter().cloned()));
    fresh
}

pub(crate) fn notify(
    request: &QualityRequest,
    env: &mut Env<'_>,
    unnamed: &[(String, Vec<String>)],
) -> Result<(), i32> {
    for (kind, paths) in unnamed {
        let message = format!(
            "dx did not check these files, because it does not know how the rule {kind} uses them: {}",
            paths.join(" ")
        );
        if request.common.output == OutputMode::Json {
            let notice = NoticeEvent {
                related_command: Some(request.command.name().to_owned()),
                scope: Some(paths.clone()),
                ..NoticeEvent::warning(NoticeCode::FilesUnchecked, format!("{message}; {NEXT}"))
            };
            emit_built(env.out, notice_event(&notice))?;
        } else {
            dx_output::write_stderr(
                env.err,
                format_args!("dx: {}: {message}\n", NoticeCode::FilesUnchecked.name()),
            );
        }
    }
    if !unnamed.is_empty() && request.common.output != OutputMode::Json {
        dx_output::write_next_step(env.err, NEXT);
    }
    Ok(())
}
