use std::path::Path;

use alloc::collections::{BTreeMap, BTreeSet};

const POLICY_KIND: &str = "workspace_policy";

const DEFAULT_POLICY: &str = "//config:default_workspace_policy";

/// The tool a native config rule of `kind` configures, such as `eslint` for `eslint_config`.
pub(crate) fn config_tool(kind: &str) -> Option<&'static str> {
    let tool = kind.strip_suffix("_config")?;
    dx_config::TOOLS
        .iter()
        .copied()
        .find(|known| *known == tool)
}

/// Whether `kind` is the rule kind of a workspace policy.
pub(crate) fn is_policy(kind: &str) -> bool {
    kind == POLICY_KIND
}

/// Whether dx renders the policy `label` from dx.toml or the curated defaults.
pub(crate) fn is_rendered_policy(label: &str) -> bool {
    label.starts_with("//.dx:") || label.ends_with(DEFAULT_POLICY)
}

fn family_marks() -> BTreeMap<&'static str, BTreeSet<&'static str>> {
    let mut marks: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
    for language in dx_families::quality_marks() {
        marks
            .entry(language.family.as_str())
            .or_default()
            .extend(language.marks.iter().map(String::as_str));
    }
    for family in dx_families::core_families() {
        marks
            .entry(family.family.as_str())
            .or_default()
            .extend(family.marks.iter().map(String::as_str));
    }
    marks
}

/// The tools that read the config of `tool`: the tool itself and those that borrow its config.
fn readers_of(tool: &str) -> BTreeSet<&str> {
    dx_config::CONFIG_TOOL_ALIASES
        .iter()
        .filter(|alias| alias.1 == tool)
        .map(|alias| alias.0)
        .chain([tool])
        .collect()
}

/// The file marks of every family that runs a tool reading the config of one of `tools`, under
/// dx.toml or the curated defaults, or `None` when such a tool runs in no family or in one
/// without marks.
pub(crate) fn tool_marks(workspace: &Path, tools: &BTreeSet<&str>) -> Option<BTreeSet<String>> {
    let config = dx_config::load(workspace).ok()?;
    let selections = [
        dx_config::effective(None).ok()?,
        dx_config::effective(config.as_ref()).ok()?,
    ];
    let readers: BTreeMap<&str, BTreeSet<&str>> =
        tools.iter().map(|tool| (*tool, readers_of(tool))).collect();
    let known = family_marks();
    let mut marks = BTreeSet::new();
    let mut used: BTreeSet<&str> = BTreeSet::new();
    for selection in &selections {
        for (family, chosen) in &selection.families {
            let selected: Vec<&str> = [
                &chosen.lint,
                &chosen.format,
                &chosen.typecheck,
                &chosen.audit,
            ]
            .into_iter()
            .flatten()
            .map(String::as_str)
            .filter(|tool| readers.values().any(|names| names.contains(tool)))
            .collect();
            if selected.is_empty() {
                continue;
            }
            let found = known
                .get(family.as_str())
                .filter(|found| !found.is_empty())?;
            used.extend(selected);
            marks.extend(found.iter().map(|mark| (*mark).to_owned()));
        }
    }
    readers
        .values()
        .all(|names| names.iter().any(|name| used.contains(name)))
        .then_some(marks)
}

#[cfg(test)]
mod tests {
    use super::*;
    use dx_test_scratch::write;

    fn tools(names: &[&'static str]) -> BTreeSet<&'static str> {
        names.iter().copied().collect()
    }

    #[test]
    fn config_rule_kinds_name_their_tool() {
        assert_eq!(config_tool("eslint_config"), Some("eslint"));
        assert_eq!(config_tool("typos_config"), Some("typos"));
        assert_eq!(config_tool("ts_config"), None);
        assert_eq!(config_tool("eslint"), None);
    }

    #[test]
    fn rendered_policies_are_the_generated_one_and_the_defaults() {
        assert!(is_rendered_policy("//.dx:policy"));
        assert!(is_rendered_policy("//config:default_workspace_policy"));
        assert!(is_rendered_policy(
            "@rules_dx//config:default_workspace_policy"
        ));
        assert!(!is_rendered_policy("//lint:policy"));
    }

    #[test]
    fn a_framework_lint_tool_reaches_only_its_families() {
        let scratch = dx_test_scratch::scratch("dx-tool-scope-eslint-").unwrap();
        let marks = tool_marks(scratch.path(), &tools(&["eslint"])).expect("marks");
        for mark in [".vue", ".svelte", ".astro", ".mdx"] {
            assert!(marks.contains(mark), "{mark} {marks:?}");
        }
        for mark in [".cc", ".rs", ".py", ".ts"] {
            assert!(!marks.contains(mark), "{mark} {marks:?}");
        }
    }

    #[test]
    fn dx_toml_adds_the_families_it_moves_a_tool_to() {
        let scratch = dx_test_scratch::scratch("dx-tool-scope-toml-").unwrap();
        write(
            scratch.path(),
            "dx.toml",
            "schema_version = 1\n\n[families.typescript]\nlint = [\"eslint\"]\n",
        )
        .unwrap();
        let marks = tool_marks(scratch.path(), &tools(&["eslint"])).expect("marks");
        assert!(marks.contains(".ts"), "{marks:?}");
        assert!(marks.contains(".vue"), "{marks:?}");
    }

    #[test]
    fn a_tool_a_family_without_file_marks_runs_does_not_narrow() {
        let scratch = dx_test_scratch::scratch("dx-tool-scope-typos-").unwrap();
        assert_eq!(tool_marks(scratch.path(), &tools(&["typos"])), None);
    }

    #[test]
    fn a_borrowed_config_reaches_the_families_of_the_tool_that_borrows_it() {
        let scratch = dx_test_scratch::scratch("dx-tool-scope-alias-").unwrap();
        let helm = tool_marks(scratch.path(), &tools(&["helm"])).expect("helm");
        let shared = tool_marks(scratch.path(), &tools(&["kubeconform"])).expect("kubeconform");
        assert!(!helm.is_empty());
        assert!(helm.is_subset(&shared), "{helm:?} {shared:?}");
    }

    #[test]
    fn a_tool_no_family_runs_does_not_narrow() {
        let scratch = dx_test_scratch::scratch("dx-tool-scope-none-").unwrap();
        assert_eq!(tool_marks(scratch.path(), &tools(&["not_a_tool"])), None);
    }

    #[test]
    fn an_unreadable_dx_toml_does_not_narrow() {
        let scratch = dx_test_scratch::scratch("dx-tool-scope-bad-").unwrap();
        write(scratch.path(), "dx.toml", "schema_version = \n").unwrap();
        assert_eq!(tool_marks(scratch.path(), &tools(&["eslint"])), None);
    }
}
