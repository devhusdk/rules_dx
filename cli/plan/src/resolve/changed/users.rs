use std::path::Path;

use alloc::collections::BTreeSet;

use super::scope::{push_aspect_widened, push_widened, rdeps_scope};
use super::types::{AspectWidening, Implicit, WidenedScope};
use crate::resolve::{RuleGraph, implicit_cache};

pub(super) struct Users<'a> {
    pub(super) aspect_labels: &'a [String],
    pub(super) graph: &'a RuleGraph,
    pub(super) implicit: &'a Implicit,
    pub(super) workspace: &'a Path,
}

impl Users<'_> {
    pub(super) fn implicit_of<'cell>(
        cell: &'cell Implicit,
        workspace: &Path,
        aspect_labels: &[String],
    ) -> &'cell Result<dx_adopt::ImplicitDependencies, dx_error::DxError> {
        cell.get_or_init(|| implicit_cache::implicit_dependencies(workspace, aspect_labels))
    }

    pub(super) fn widen(
        &self,
        seeds: &[String],
        reached: &[String],
        what: &str,
        widened: &mut Vec<WidenedScope>,
        aspect_widened: &mut Vec<AspectWidening>,
        targets: &mut Vec<String>,
    ) {
        self.widen_toolchain(seeds, what, widened);
        let implicit =
            match Self::implicit_of(self.implicit, self.workspace, self.aspect_labels).as_ref() {
                Ok(found) => found,
                Err(detail) => {
                    push_widened(
                        widened,
                        "//...".to_owned(),
                        format!("cannot read load graph: {detail}"),
                    );
                    return;
                }
            };
        if let Some(used) = reached
            .iter()
            .find(|label| implicit.global.contains(label.as_str()))
        {
            push_widened(
                widened,
                "//...".to_owned(),
                format!("{what} reach {used}, which bazelrc flags use"),
            );
            return;
        }
        if let Some(used) = reached
            .iter()
            .find(|label| implicit.aspect_tools.contains_key(label.as_str()))
        {
            push_aspect_widened(
                aspect_widened,
                format!("{what} reach {used}, which aspects use"),
                reached
                    .iter()
                    .filter_map(|label| implicit.aspect_tools.get(label.as_str()))
                    .flatten()
                    .cloned(),
            );
        }
        let reached: BTreeSet<&str> = reached.iter().map(String::as_str).collect();
        for (value, settings) in implicit.settings.iter().filter(|entry| {
            let value = &entry.0;
            reached.contains(value.as_str())
        }) {
            let settings: Vec<String> = settings.iter().cloned().collect();
            let readers = self.graph.readers_of(&settings);
            self.widen_toolchain(&readers, &format!("readers of {value}"), widened);
            targets.extend(readers);
            widened.push(WidenedScope {
                scope: rdeps_scope(&settings),
                reason: format!("{what} reach {value}, the value of {}", settings.join(", ")),
                repos: settings,
            });
        }
    }

    pub(super) fn widen_implicit_users(
        &self,
        labels: &[String],
        owners: &[String],
        widened: &mut Vec<WidenedScope>,
        aspect_widened: &mut Vec<AspectWidening>,
        targets: &mut Vec<String>,
    ) {
        let reached: Vec<String> = labels
            .iter()
            .cloned()
            .chain(self.graph.reached_rules(owners))
            .collect();
        self.widen(
            owners,
            &reached,
            "changed files",
            widened,
            aspect_widened,
            targets,
        );
    }

    pub(super) fn widen_repo_users(
        &self,
        seeds: &[String],
        what: &str,
        widened: &mut Vec<WidenedScope>,
        aspect_widened: &mut Vec<AspectWidening>,
        targets: &mut Vec<String>,
    ) {
        if seeds.is_empty() {
            return;
        }
        self.widen(
            seeds,
            &self.graph.reached_rules(seeds),
            what,
            widened,
            aspect_widened,
            targets,
        );
    }

    pub(super) fn widen_toolchain(
        &self,
        seeds: &[String],
        what: &str,
        widened: &mut Vec<WidenedScope>,
    ) {
        if let Some(toolchain) = self
            .graph
            .reached_of_kind(seeds, |kind| kind == "toolchain")
            .first()
        {
            push_widened(
                widened,
                "//...".to_owned(),
                format!("{what} reach toolchain {toolchain}"),
            );
        }
    }
}
