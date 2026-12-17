use std::path::Path;

use alloc::collections::BTreeSet;

use super::scope::{push_aspect_widened, push_widened, rdeps_scope};
use super::types::{AspectWidening, Implicit, Toolchains, WidenedScope};
use crate::resolve::{RuleGraph, implicit_cache};
use dx_process::rc::model::ActiveConfigs;

pub(super) struct Users<'a> {
    pub(super) active_configs: &'a ActiveConfigs,
    pub(super) aspect_labels: &'a [String],
    pub(super) graph: &'a RuleGraph,
    pub(super) implicit: &'a Implicit,
    pub(super) toolchains: &'a Toolchains,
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
        labels: &[String],
        rules: &[String],
        what: &str,
        widened: &mut Vec<WidenedScope>,
        aspect_widened: &mut Vec<AspectWidening>,
        targets: &mut Vec<String>,
    ) {
        self.record_toolchains(self.graph.of_kind(rules, "toolchain"), what);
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
        let reached = || labels.iter().chain(rules);
        let flags_use = |label: &str| {
            implicit.global.contains(label)
                || implicit.configured.get(label).is_some_and(|configs| {
                    configs
                        .iter()
                        .any(|config| self.active_configs.includes(Some(config)))
                })
        };
        if let Some(used) = reached().find(|label| {
            flags_use(label.as_str()) && !self.toolchains.borrow().contains_key(*label)
        }) {
            push_widened(
                widened,
                "//...".to_owned(),
                format!("{what} reach {used}, which bazelrc flags use"),
            );
            return;
        }
        if let Some(used) =
            reached().find(|label| implicit.aspect_tools.contains_key(label.as_str()))
        {
            push_aspect_widened(
                aspect_widened,
                format!("{what} reach {used}, which aspects use"),
                reached()
                    .filter_map(|label| implicit.aspect_tools.get(label.as_str()))
                    .flatten()
                    .cloned(),
            );
        }
        let reached: BTreeSet<&str> = reached().map(String::as_str).collect();
        for (value, settings) in implicit.settings.iter().filter(|entry| {
            let value = &entry.0;
            reached.contains(value.as_str())
        }) {
            let settings: Vec<String> = settings.iter().cloned().collect();
            let readers = self.graph.readers_of(&settings);
            self.record_toolchains(
                self.graph
                    .reached_rules_of_kind(&readers, |kind| kind == "toolchain"),
                &format!("readers of {value}"),
            );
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
        self.widen(
            labels,
            &self.graph.reached_rules(owners),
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
            &[],
            &self.graph.reached_rules(seeds),
            what,
            widened,
            aspect_widened,
            targets,
        );
    }

    pub(super) fn widen_toolchain(&self, scopes: &[String], what: &str) {
        self.record_toolchains(
            self.graph
                .reached_of_kind(scopes, |kind| kind == "toolchain"),
            what,
        );
    }

    fn record_toolchains(&self, found: impl IntoIterator<Item = impl Into<String>>, what: &str) {
        let mut toolchains = self.toolchains.borrow_mut();
        for toolchain in found {
            let _what = toolchains
                .entry(toolchain.into())
                .or_insert_with(|| what.to_owned());
        }
    }
}
