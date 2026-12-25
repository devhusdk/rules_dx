use alloc::collections::{BTreeMap, BTreeSet};
use core::str::from_utf8;

use dx_generate::tools_gen::{TOOL_CONFIGS, ToolConfig};
use dx_generate::{base_path, bases_dir};
use dx_merge::merge3::{Labels, Merge3, merge3};
use dx_process_core::shell::{shell_note, word as shell_word, workspace_flag};

use crate::ownership::split_override_header;
use crate::rule_keys::{rule_report, rule_settings};

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct UpgradeIntent {
    pub apply: bool,
    pub workspace: Option<String>,
}

#[must_use]
#[inline]
pub fn upgrade_retry(to: &str, intent: &UpgradeIntent, windows: bool) -> String {
    let shell = shell_note(intent.workspace.as_deref().as_slice(), windows);
    let mut command = format!("run{shell} `dx upgrade --to {}", shell_word(to));
    if intent.apply {
        command.push_str(" --apply");
    }
    if let Some(workspace) = intent.workspace.as_ref() {
        command.push(' ');
        command.push_str(&workspace_flag(workspace, windows));
    }
    command.push('`');
    command
}

#[must_use]
#[inline]
pub fn base_changes(
    old: &BTreeMap<String, Vec<u8>>,
    new: &BTreeMap<String, Vec<u8>>,
) -> Vec<String> {
    old.keys()
        .chain(new.keys())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .flat_map(|path| {
            let change = match (old.get(path), new.get(path)) {
                (Some(before), Some(after)) if before != after => "changed",
                (None, Some(_)) => "added",
                (Some(_), None) => "removed",
                _ => return Vec::new(),
            };
            let found = TOOL_CONFIGS
                .iter()
                .find(|candidate| base_path(candidate).as_deref() == Some(path));
            let tool = found.map_or_else(
                || {
                    path.strip_prefix(&format!("{}/", bases_dir()))
                        .and_then(|rest| rest.split('/').next())
                        .unwrap_or(path)
                        .to_owned()
                },
                |tool_config| tool_config.id.to_owned(),
            );
            if change == "changed"
                && let Some(tool_config) = found
                && let (Some(before), Some(after)) = (old.get(path), new.get(path))
                && let Some(report) = rule_report_for(tool_config, before, after)
            {
                return report;
            }
            vec![format!("{tool}: base {change} ({path})")]
        })
        .collect()
}

fn rule_report_for(config: &ToolConfig, old: &[u8], new: &[u8]) -> Option<Vec<String>> {
    if config.rule_keys.is_empty() {
        return None;
    }
    let read = |bytes: &[u8]| rule_settings(config.ext, config.rule_keys, from_utf8(bytes).ok()?);
    let report = rule_report(config.id, &read(old)?, &read(new)?);
    (!report.is_empty()).then_some(report)
}

#[must_use]
#[inline]
pub fn merge_override(
    root: &str,
    ancestor: &str,
    new_base: &str,
    old_sha: &str,
    new_sha: &str,
) -> Merge3 {
    let (original_header, body) = split_override_header(root);
    let header = original_header.replacen(
        &format!("dx: override of base {old_sha}"),
        &format!("dx: override of base {new_sha}"),
        1,
    );
    let old = format!("old base {old_sha}");
    let labels = Labels {
        ours: "your file",
        base: &old,
        theirs: "new base",
    };
    match merge3(ancestor, body, new_base, labels) {
        Merge3::Merged(text) => Merge3::Merged(format!("{header}{text}")),
        Merge3::Conflicts { text, hunks } => Merge3::Conflicts {
            text: format!("{header}{text}"),
            hunks,
        },
    }
}

#[must_use]
#[inline]
pub fn override_conflict_message(file: &str) -> String {
    format!("{file}: merge conflict, resolve the markers")
}

#[must_use]
#[inline]
pub fn override_missing_base_message(file: &str, sha: &str, tool: &str) -> String {
    format!("{file}: base {sha} not in history; compare with dx config diff {tool}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn files(entries: &[(&str, &str)]) -> BTreeMap<String, Vec<u8>> {
        entries
            .iter()
            .map(|&(path, text)| (path.to_owned(), text.as_bytes().to_vec()))
            .collect()
    }

    #[test]
    fn base_changes_lists_changed_added_and_removed_bases() {
        let old = files(&[
            (".cache/dx/config/ruff/base.toml", "old\n"),
            (".cache/dx/config/eslint/base.mjs", "same\n"),
            (".cache/dx/config/tsconfig/base.json", "gone\n"),
            (".cache/dx/config/vale/styles/Dx/Filler.yml", "old\n"),
        ]);
        let new = files(&[
            (".cache/dx/config/ruff/base.toml", "new\n"),
            (".cache/dx/config/eslint/base.mjs", "same\n"),
            (".cache/dx/config/biome/base.json", "new\n"),
            (".cache/dx/config/vale/styles/Dx/Filler.yml", "new\n"),
        ]);
        assert_eq!(
            base_changes(&old, &new),
            [
                "biome: base added (.cache/dx/config/biome/base.json)",
                "ruff: base changed (.cache/dx/config/ruff/base.toml)",
                "tsc: base removed (.cache/dx/config/tsconfig/base.json)",
                "vale: base changed (.cache/dx/config/vale/styles/Dx/Filler.yml)",
            ]
        );
        assert_eq!(base_changes(&old, &old), Vec::<String>::new());
    }

    #[test]
    fn base_changes_reports_rules_a_stale_ruff_base_lacks() {
        let old = files(&[(
            ".cache/dx/config/ruff/base.toml",
            "[lint]\nselect = [\"E\"]\nignore = [\"E501\"]\n",
        )]);
        let new = files(&[(
            ".cache/dx/config/ruff/base.toml",
            "[lint]\nselect = [\"E\", \"F401\"]\nignore = [\"E501\"]\n",
        )]);
        assert_eq!(
            base_changes(&old, &new),
            [
                "ruff: 1 rule enabled, 0 disabled, 0 changed",
                "  + F401 (select)",
            ]
        );
        let unrelated = files(&[(
            ".cache/dx/config/ruff/base.toml",
            "[lint]\nselect = [\"E\"]\nignore = [\"E501\"]\n# note\n",
        )]);
        assert_eq!(
            base_changes(&old, &unrelated),
            ["ruff: base changed (.cache/dx/config/ruff/base.toml)"]
        );
    }

    #[test]
    fn merge_override_keeps_your_edit_and_takes_the_base_change() {
        let root = "# dx: override of base aaa\n- warn: {name: mine}\n- warn: {name: x}\n";
        let merged = merge_override(
            root,
            "- warn: {name: x}\n",
            "- warn: {name: x}\n- warn: {name: new}\n",
            "aaa",
            "bbb",
        );
        assert_eq!(
            merged,
            Merge3::Merged(
                "# dx: override of base bbb\n- warn: {name: mine}\n- warn: {name: x}\n- warn: {name: new}\n"
                    .to_owned()
            )
        );
    }

    #[test]
    fn merge_override_leaves_markers_on_a_conflict() {
        let root = "// dx: override of base aaa\nkey = 2\n";
        let Merge3::Conflicts { text, hunks } =
            merge_override(root, "key = 1\n", "key = 3\n", "aaa", "bbb")
        else {
            panic!("expected a conflict");
        };
        assert_eq!(hunks, 1);
        assert!(text.starts_with("// dx: override of base bbb\n<<<<<<< your file\nkey = 2\n"));
        assert!(text.contains("||||||| old base aaa\nkey = 1\n"), "{text}");
        assert!(text.contains(">>>>>>> new base\n"), "{text}");
    }

    #[test]
    fn merge_override_rewrites_only_the_header_sha() {
        let root = "# dx: override of base aaa (keep)\nx: aaa\n";
        assert_eq!(
            merge_override(root, "x: aaa\n", "x: aaa\n", "aaa", "bbb"),
            Merge3::Merged("# dx: override of base bbb (keep)\nx: aaa\n".to_owned())
        );
        assert_eq!(
            override_conflict_message(".hlint.yaml"),
            ".hlint.yaml: merge conflict, resolve the markers"
        );
        assert_eq!(
            override_missing_base_message(".hlint.yaml", "abc", "hlint"),
            ".hlint.yaml: base abc not in history; compare with dx config diff hlint"
        );
    }

    #[test]
    fn recovery_reruns_the_same_upgrade() {
        let check = UpgradeIntent::default();
        assert_eq!(
            upgrade_retry("2.0.0", &check, false),
            "run `dx upgrade --to 2.0.0`"
        );
        let apply = UpgradeIntent {
            apply: true,
            workspace: None,
        };
        assert_eq!(
            upgrade_retry("1.0.0", &apply, false),
            "run `dx upgrade --to 1.0.0 --apply`"
        );
    }

    #[test]
    fn shell_word_matches_dx_shell_quote_allowlist() {
        assert_eq!(shell_word("50%,core"), "50%,core");
        assert_eq!(shell_word("tag:v1,x=y@z+w"), "tag:v1,x=y@z+w");
        assert_eq!(shell_word("my repo"), "'my repo'");
        assert_eq!(shell_word("a$b"), "'a$b'");
    }

    #[test]
    fn recovery_keeps_the_named_workspace() {
        for (workspace, windows, expected) in [
            (
                "my repo",
                false,
                "run `dx upgrade --to 2.0.0 --apply --workspace='my repo'`",
            ),
            (
                "my repo",
                true,
                "run `dx upgrade --to 2.0.0 --apply --workspace=\"my repo\"`",
            ),
            (
                "%NAME%",
                true,
                "run in PowerShell `dx upgrade --to 2.0.0 --apply --workspace='%NAME%'`",
            ),
        ] {
            let intent = UpgradeIntent {
                apply: true,
                workspace: Some(workspace.to_owned()),
            };
            assert_eq!(upgrade_retry("2.0.0", &intent, windows), expected);
        }
    }
}
