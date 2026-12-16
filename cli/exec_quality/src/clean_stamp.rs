#[cfg(test)]
#[path = "clean_stamp_tests.rs"]
mod tests;

use crate::results::{Collected, SkipNotes};
use alloc::collections::{BTreeMap, BTreeSet};
use dx_bep::target_key;
use dx_path::state::QUALITY_CLEAN;
use dx_plan::args::{BREAKING_AGAINST_OPTION, QualityRequest, stamp_options};
use dx_plan::resolve::ResolvedScope;
use dx_plan::resolve::module_scan::ModuleScan;
use dx_plan::resolve::source_stamp::SourceStamp;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

const WHOLE_REPO: &str = "//...";

/// What a clean quality run reported besides its findings, replayed when nothing it reads changed.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Recorded {
    pub notes: SkipNotes,
    pub quiet: BTreeSet<String>,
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
            quiet: self.quiet,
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
        let notes = value
            .get("notes")?
            .as_object()?
            .iter()
            .map(|(label, lines)| {
                let lines = lines
                    .as_array()?
                    .iter()
                    .map(|line| line.as_str().map(str::to_owned));
                Some((label.clone(), lines.collect::<Option<_>>()?))
            })
            .collect::<Option<_>>()?;
        Some(Self {
            notes,
            quiet: strings("quiet")?.into_iter().collect(),
            targets: strings("targets")?.into_iter().collect(),
            tools: strings("tools")?,
        })
    }

    fn within(self, scope: &ResolvedScope) -> Option<Self> {
        let labels: BTreeSet<String> = scope
            .targets
            .iter()
            .map(|target| target_key(target))
            .collect::<Option<_>>()?;
        let keys = |found: BTreeSet<String>| -> BTreeSet<String> {
            found
                .into_iter()
                .filter_map(|target| target_key(&target))
                .filter(|key| labels.contains(key))
                .collect()
        };
        let targets = keys(self.targets);
        let quiet = keys(self.quiet);
        if labels
            .iter()
            .any(|label| !targets.contains(label) && !quiet.contains(label))
        {
            return None;
        }
        let notes = self
            .notes
            .into_iter()
            .filter(|(label, _)| target_key(label).is_some_and(|key| labels.contains(&key)))
            .collect();
        Some(Self {
            notes,
            quiet,
            targets,
            tools: self.tools,
        })
    }
}

/// Stamp of a quality run that found nothing, keyed on the exact text of every file it reads.
#[derive(Debug)]
pub(crate) struct CleanStamp {
    stamp: SourceStamp,
    startup: Vec<String>,
    whole: Option<(String, [String; 2])>,
    workspace: PathBuf,
}

impl CleanStamp {
    pub(crate) fn hits(request: &QualityRequest, scope: &ResolvedScope, workspace: &Path) -> bool {
        Self::lookup(request, workspace).is_some_and(|clean| clean.recorded(scope).is_some())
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
        let options = stamp_options(&request.bazel_options);
        let scan = ModuleScan::with_user_rcs(workspace, startup, &options);
        let name = request.command.name();
        let keyed = |targets: &[String]| -> Option<[String; 2]> {
            let argv = [key_text(request, &options, targets)];
            let overrides = scan.key(&argv)?;
            Some([argv.concat(), overrides])
        };
        let whole_repo = [WHOLE_REPO.to_owned()];
        let (file, key, whole) = if request.targets.is_empty() || request.targets == whole_repo {
            (format!("{QUALITY_CLEAN}/{name}"), keyed(&whole_repo)?, None)
        } else {
            let whole = keyed(&whole_repo).map(|key| (format!("{QUALITY_CLEAN}/{name}"), key));
            (
                format!("{QUALITY_CLEAN}/{name}-scoped"),
                keyed(&request.targets)?,
                whole,
            )
        };
        Some(Self {
            stamp: SourceStamp::exact(workspace, &file, &key, startup),
            startup: startup.clone(),
            whole,
            workspace: workspace.to_path_buf(),
        })
    }

    pub(crate) fn record(&self, collected: &Collected) {
        if !collected.is_clean() {
            return;
        }
        let body = json!({
            "notes": collected.skip_notes,
            "quiet": collected.quiet.difference(&collected.targets).collect::<Vec<_>>(),
            "targets": collected.targets,
            "tools": collected.tools,
        });
        self.stamp.write(body.to_string().as_bytes());
    }

    /// Its own clean run, else a whole-repo one that reported every target in `scope`.
    pub(crate) fn recorded(&self, scope: &ResolvedScope) -> Option<Recorded> {
        if let Some(own) = self.stamp.read().as_deref().and_then(Recorded::parse) {
            return Some(own);
        }
        let (file, key) = self.whole.as_ref()?;
        let whole = SourceStamp::exact(&self.workspace, file, key, &self.startup);
        Recorded::parse(&whole.read()?)?.within(scope)
    }
}

/// The request as the stamp keys it: everything that decides which findings the run can report.
fn key_text(request: &QualityRequest, options: &[String], targets: &[String]) -> String {
    format!(
        "{:?}",
        (
            options,
            &request.bazel_startup_options,
            request.command,
            request.mode,
            request.online,
            &request.platforms,
            targets,
            request.unsafe_fixes,
            &request.workspace,
        )
    )
}
