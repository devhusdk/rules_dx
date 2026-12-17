use alloc::collections::{BTreeMap, BTreeSet};
use dx_error::DxError;
use std::path::Path;

use super::impact_graph::impact_graph;
use super::labels::{build_setting, is_starlark_file, main_repo_label};
use super::tokens::string_literals;

#[derive(Debug, Default, PartialEq, Eq)]
pub struct ImplicitDependencies {
    pub aspect_tools: BTreeMap<String, BTreeSet<String>>,
    pub configured: BTreeMap<String, BTreeSet<String>>,
    pub global: BTreeSet<String>,
    pub settings: BTreeMap<String, BTreeSet<String>>,
}

#[inline]
pub fn implicit_dependencies(
    workspace: &Path,
    aspect_labels: &[String],
) -> Result<ImplicitDependencies, DxError> {
    let graph = impact_graph(workspace, aspect_labels)?;
    let names = &graph.graph.names;
    let mut implicit = ImplicitDependencies::default();
    for entry in &graph.bazelrc_flag_labels {
        let flag = &entry.flag;
        let Some(value) = main_repo_label(&entry.label, names) else {
            continue;
        };
        let propagated = (flag == "experimental_propagate_custom_flag").then(|| value.clone());
        match (build_setting(flag, names).or(propagated), &entry.config) {
            (Some(setting), _) => {
                let _inserted = implicit.settings.entry(value).or_default().insert(setting);
            }
            (None, Some(config)) => {
                let _inserted = implicit
                    .configured
                    .entry(value)
                    .or_default()
                    .insert(config.clone());
            }
            (None, None) => {
                let _inserted = implicit.global.insert(value);
            }
        }
    }
    for rel in &graph.aspect_inputs {
        let Some(text) = graph.graph.text_of(rel)? else {
            continue;
        };
        let labels = string_literals(&text)
            .into_iter()
            .filter(|literal| literal.starts_with("//") || literal.starts_with('@'))
            .filter(|literal| !is_starlark_file(literal))
            .filter_map(|literal| main_repo_label(literal, names));
        if graph.bazelrc_aspect_inputs.contains(rel) {
            implicit.global.extend(labels);
        } else {
            let users = graph.aspects_whose(|inputs| inputs.contains(rel));
            for label in labels {
                implicit
                    .aspect_tools
                    .entry(label)
                    .or_default()
                    .extend(users.iter().cloned());
            }
        }
    }
    let global = &implicit.global;
    implicit
        .configured
        .retain(|value, _| !global.contains(value));
    implicit
        .aspect_tools
        .retain(|value, _| !global.contains(value));
    implicit.settings.retain(|value, _| !global.contains(value));
    Ok(implicit)
}
