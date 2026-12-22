use super::AUTO_MERGE_HINT;
use super::Tools;
use crate::github::Forge;
use dx_error::DxError;
use std::fs::OpenOptions;
use std::io::Write as _;
use std::path::Path;

pub(super) enum AutoMerge {
    On,
    Refused(DxError),
    Unknown(DxError),
    Untested,
}

impl AutoMerge {
    pub(super) fn decide(forge: &dyn Forge, number: u64, base: &str, opened: bool) -> Self {
        let off = match forge.requires_check(base) {
            Ok(true) => {
                return match forge.set_auto_merge(number, true) {
                    Ok(()) => Self::On,
                    Err(error) => Self::Refused(error),
                };
            }
            Ok(false) => Self::Untested,
            Err(error) => Self::Unknown(error),
        };
        if !opened {
            disable(forge, number);
        }
        off
    }

    pub(super) fn reason(&self, base: &str) -> Option<String> {
        Some(match self {
            Self::On => return None,
            Self::Refused(error) => format!("auto-merge not enabled: {error} ({AUTO_MERGE_HINT})"),
            Self::Unknown(error) => {
                format!("auto-merge left off: cannot tell whether {base} requires a check: {error}")
            }
            Self::Untested => format!(
                "auto-merge left off: {base} requires no check, so the update could merge untested"
            ),
        })
    }
}

pub(super) fn disable(forge: &dyn Forge, number: u64) {
    if let Err(error) = forge.set_auto_merge(number, false) {
        tracing::info!(%error, %number, "cannot disable auto-merge");
    }
}

#[inline]
pub fn plan_merges(base: &str, branches: &[String], output: &Path) -> Result<(), DxError> {
    write_plan(&Tools::system(Path::new(".")), base, branches, output)
}

pub(super) fn write_plan(
    tools: &Tools,
    base: &str,
    branches: &[String],
    output: &Path,
) -> Result<(), DxError> {
    let forge = tools.forge.as_ref();
    let mut open = forge.list_open(base)?;
    open.retain(|pr| !pr.cross_repository);
    let mut untested = Vec::new();
    let mut problems = Vec::new();
    for branch in branches {
        let Some(pr) = open.iter().find(|pr| pr.head == *branch) else {
            problems.push(format!("{branch} has no open pull request into {base}"));
            continue;
        };
        let decision = AutoMerge::decide(forge, pr.number, base, false);
        if matches!(decision, AutoMerge::Untested) {
            untested.push(serde_json::json!({ "number": pr.number, "sha": pr.sha }));
        } else if let Some(reason) = decision.reason(base) {
            problems.push(format!("{branch}: {reason}"));
        }
    }
    if !untested.is_empty() {
        let line = format!("prs={}\n", serde_json::Value::from(untested));
        OpenOptions::new()
            .create(true)
            .append(true)
            .open(output)
            .and_then(|mut file| file.write_all(line.as_bytes()))
            .map_err(|error| {
                DxError::from_io(format!("cannot write {}", output.display()), &error)
            })?;
    }
    if problems.is_empty() {
        return Ok(());
    }
    Err(DxError::failure(problems.join("\n")))
}
