#[cfg(test)]
#[path = "clean_stamp_tests.rs"]
mod tests;

use crate::results::Collected;
use alloc::collections::{BTreeMap, BTreeSet};
use dx_path::state::QUALITY_CLEAN;
use dx_plan::args::{BREAKING_AGAINST_OPTION, QualityRequest};
use dx_plan::resolve::module_scan::ModuleScan;
use dx_plan::resolve::source_stamp::SourceStamp;
use serde_json::{Value, json};
use std::path::Path;

/// What a clean quality run reported besides its findings, replayed when nothing it reads changed.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Recorded {
    pub notes: Vec<String>,
    pub targets: BTreeSet<String>,
    pub tools: Vec<String>,
}

impl Recorded {
    pub(crate) fn collected(self) -> Collected {
        Collected {
            changes: Vec::new(),
            complete: true,
            conflicts: Vec::new(),
            initial: Vec::new(),
            original_digests: BTreeMap::new(),
            problems: Vec::new(),
            skip_notes: self.notes,
            targets: self.targets,
            terminal: Vec::new(),
            terminal_digests: BTreeMap::new(),
            tools: self.tools,
            unstable: Vec::new(),
        }
    }

    fn parse(body: &[u8]) -> Option<Self> {
        let value: Value = serde_json::from_slice(body).ok()?;
        let strings = |key: &str| -> Option<Vec<String>> {
            value
                .get(key)?
                .as_array()?
                .iter()
                .map(|item| item.as_str().map(str::to_owned))
                .collect()
        };
        Some(Self {
            notes: strings("notes")?,
            targets: strings("targets")?.into_iter().collect(),
            tools: strings("tools")?,
        })
    }
}

/// Stamp of a quality run that found nothing, keyed on the exact text of every file it reads.
#[derive(Debug)]
pub(crate) struct CleanStamp {
    stamp: SourceStamp,
}

impl CleanStamp {
    pub(crate) fn hits(request: &QualityRequest, workspace: &Path) -> bool {
        Self::lookup(request, workspace).is_some_and(|clean| clean.recorded().is_some())
    }

    pub(crate) fn lookup(request: &QualityRequest, workspace: &Path) -> Option<Self> {
        let eligible = !request.applies()
            && !request.online
            && request.common.reports.is_empty()
            && !request
                .bazel_options
                .iter()
                .any(|option| option.starts_with(BREAKING_AGAINST_OPTION));
        if !eligible {
            return None;
        }
        let startup = &request.bazel_startup_options;
        let argv = [format!("{request:?}")];
        let overrides =
            ModuleScan::with_user_rcs(workspace, startup, &request.bazel_options).key(&argv)?;
        let file = format!("{QUALITY_CLEAN}/{}", request.command.name());
        let key = [argv.concat(), overrides];
        Some(Self {
            stamp: SourceStamp::exact(workspace, &file, &key, startup),
        })
    }

    pub(crate) fn record(&self, collected: &Collected) {
        if !collected.is_clean() {
            return;
        }
        let body = json!({
            "notes": collected.skip_notes,
            "targets": collected.targets,
            "tools": collected.tools,
        });
        self.stamp.write(body.to_string().as_bytes());
    }

    pub(crate) fn recorded(&self) -> Option<Recorded> {
        Recorded::parse(&self.stamp.read()?)
    }
}
