use alloc::collections::{BTreeMap, BTreeSet};
use core::iter;
use dx_error::stdio::counted;

use serde_json::Value;

pub(crate) type RuleSettings = BTreeMap<String, String>;

pub(crate) fn rule_settings(ext: &str, keys: &[&str], text: &str) -> Option<RuleSettings> {
    let root = match ext {
        "toml" => serde_json::to_value(text.parse::<toml::Table>().ok()?).ok()?,
        "json" => serde_json::from_str(text).ok()?,
        "yaml" => yaml_value(text),
        _ => return None,
    };
    let mut found: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for key in keys {
        let Some(value) = key.split('.').try_fold(&root, |node, part| node.get(part)) else {
            continue;
        };
        let label = key.rsplit('.').next().unwrap_or(key);
        collect(value, &mut Vec::new(), label, &mut found);
    }
    Some(
        found
            .into_iter()
            .map(|(rule, settings)| (rule, settings.into_iter().collect::<Vec<_>>().join(", ")))
            .collect(),
    )
}

fn scalar(value: &Value) -> String {
    value
        .as_str()
        .map_or_else(|| value.to_string(), str::to_owned)
}

fn collect(
    value: &Value,
    path: &mut Vec<String>,
    label: &str,
    found: &mut BTreeMap<String, BTreeSet<String>>,
) {
    if let Some(map) = value.as_object() {
        for (key, child) in map {
            path.push(key.clone());
            collect(child, path, label, found);
            drop(path.pop());
        }
    } else if let Some(items) = value.as_array() {
        let words = iter::once(label).chain(path.iter().map(String::as_str));
        let setting = words.collect::<Vec<_>>().join(" ");
        for item in items {
            let _is_new = found
                .entry(scalar(item))
                .or_default()
                .insert(setting.clone());
        }
    } else if !path.is_empty() {
        let _is_new = found
            .entry(path.join("/"))
            .or_default()
            .insert(scalar(value));
    }
}

fn yaml_scalar(raw: &str) -> Value {
    let text = raw.trim();
    let unquoted = ['"', '\'']
        .iter()
        .find_map(|quote| text.strip_prefix(*quote)?.strip_suffix(*quote))
        .unwrap_or(text);
    Value::String(unquoted.to_owned())
}

fn yaml_value(text: &str) -> Value {
    let lines: Vec<(usize, &str)> = text
        .lines()
        .filter_map(|line| {
            let body = line.split(" #").next().unwrap_or(line).trim_end();
            let trimmed = body.trim_start();
            (!trimmed.is_empty() && !trimmed.starts_with('#') && !trimmed.starts_with("---"))
                .then_some((body.len() - trimmed.len(), trimmed))
        })
        .collect();
    yaml_block(&lines, &mut 0, 0)
}

fn yaml_block(lines: &[(usize, &str)], at: &mut usize, indent: usize) -> Value {
    let mut map = serde_json::Map::new();
    while let Some(&(depth, line)) = lines.get(*at) {
        if depth < indent {
            break;
        }
        *at += 1;
        let Some((key, rest)) = line.split_once(':') else {
            continue;
        };
        let name = scalar(&yaml_scalar(key));
        let child = if rest.trim().is_empty() {
            match lines.get(*at) {
                Some(&(next, _)) if next > depth => yaml_block(lines, at, next),
                _ => Value::Null,
            }
        } else {
            yaml_scalar(rest)
        };
        drop(map.insert(name, child));
    }
    Value::Object(map)
}

fn disabled(setting: &str) -> bool {
    matches!(
        setting,
        "off" | "disable" | "disabled" | "false" | "ignore" | "0" | "\"off\""
    )
}

fn fold_options(settings: &RuleSettings, other: &RuleSettings) -> RuleSettings {
    let mut folded = RuleSettings::new();
    let mut options: BTreeMap<&str, Vec<String>> = BTreeMap::new();
    for (key, setting) in settings {
        let split = key
            .match_indices('/')
            .filter_map(|(at, _)| key.split_at_checked(at))
            .find(|&(parent, _)| other.contains_key(parent) && !settings.contains_key(parent));
        match split {
            Some((parent, option)) => options.entry(parent).or_default().push(format!(
                "{}={setting}",
                option.strip_prefix('/').unwrap_or(option)
            )),
            None => {
                drop(folded.insert(key.clone(), setting.clone()));
            }
        }
    }
    for (parent, option_list) in options {
        drop(folded.insert(parent.to_owned(), option_list.join(", ")));
    }
    folded
}

pub(crate) fn rule_report(
    tool: &str,
    before_all: &RuleSettings,
    after_all: &RuleSettings,
) -> Vec<String> {
    let old = &fold_options(before_all, after_all);
    let new = &fold_options(after_all, before_all);
    let mut lines = Vec::new();
    let (mut enabled, mut off, mut changed) = (0u32, 0u32, 0u32);
    let rules = old.keys().chain(new.keys()).collect::<BTreeSet<_>>();
    for rule in rules {
        match (old.get(rule), new.get(rule)) {
            (None, Some(after)) if !disabled(after) => {
                enabled = enabled.saturating_add(1);
                lines.push(format!("  + {rule} ({after})"));
            }
            (None, Some(after)) => {
                off = off.saturating_add(1);
                lines.push(format!("  - {rule} ({after})"));
            }
            (Some(before), None) if !disabled(before) => {
                off = off.saturating_add(1);
                lines.push(format!("  - {rule} (removed)"));
            }
            (Some(before), Some(after)) if before != after => {
                if disabled(before) && !disabled(after) {
                    enabled = enabled.saturating_add(1);
                    lines.push(format!("  + {rule} ({after})"));
                } else if disabled(after) && !disabled(before) {
                    off = off.saturating_add(1);
                    lines.push(format!("  - {rule} ({after})"));
                } else {
                    changed = changed.saturating_add(1);
                    lines.push(format!("  ~ {rule}: {before} -> {after}"));
                }
            }
            _ => {}
        }
    }
    if lines.is_empty() {
        return lines;
    }
    lines.insert(
        0,
        format!(
            "{tool}: {} enabled, {off} disabled, {changed} changed",
            counted(enabled, "rule", "rules")
        ),
    );
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings(entries: &[(&str, &str)]) -> RuleSettings {
        entries
            .iter()
            .map(|&(rule, setting)| (rule.to_owned(), setting.to_owned()))
            .collect()
    }

    #[test]
    fn toml_reads_lists_and_per_file_tables() {
        let text = "[lint]\nselect = [\"E\", \"F401\"]\nignore = [\"E501\"]\n\n[lint.per-file-ignores]\n\"t.py\" = [\"S101\"]\n";
        let keys = ["lint.select", "lint.ignore", "lint.per-file-ignores"];
        assert_eq!(
            rule_settings("toml", &keys, text),
            Some(settings(&[
                ("E", "select"),
                ("F401", "select"),
                ("E501", "ignore"),
                ("S101", "per-file-ignores t.py"),
            ]))
        );
        assert_eq!(rule_settings("toml", &keys, "= bad"), None);
    }

    #[test]
    fn json_reads_nested_rule_groups() {
        let text = r#"{"linter": {"rules": {"preset": "none", "a11y": {"useAltText": "error", "noAutofocus": "off"}}}}"#;
        assert_eq!(
            rule_settings("json", &["linter.rules"], text),
            Some(settings(&[
                ("preset", "none"),
                ("a11y/useAltText", "error"),
                ("a11y/noAutofocus", "off"),
            ]))
        );
    }

    #[test]
    fn yaml_reads_rule_mappings() {
        let text = "# c\nrules:\n  anchors: enable\n  truthy:\n    check-keys: false\n  line-length: 'disable'\nother: x\n";
        assert_eq!(
            rule_settings("yaml", &["rules"], text),
            Some(settings(&[
                ("anchors", "enable"),
                ("truthy/check-keys", "false"),
                ("line-length", "disable"),
            ]))
        );
        assert_eq!(rule_settings("mjs", &["rules"], text), None);
    }

    #[test]
    fn report_counts_enabled_disabled_and_changed() {
        let old = settings(&[("a", "error"), ("b", "error"), ("c", "warn")]);
        let new = settings(&[("a", "off"), ("c", "error"), ("d", "error")]);
        assert_eq!(
            rule_report("biome", &old, &new),
            [
                "biome: 1 rule enabled, 2 disabled, 1 changed",
                "  - a (off)",
                "  - b (removed)",
                "  ~ c: warn -> error",
                "  + d (error)",
            ]
        );
        assert_eq!(rule_report("biome", &old, &old), Vec::<String>::new());
    }

    #[test]
    fn report_shows_a_rule_that_gains_options_as_changed() {
        let old_text = "rules:\n  anchors: enable\n  truthy: disable\n";
        let new_text = "rules:\n  anchors:\n    forbid-undeclared-aliases: true\n    forbid-unused-anchors: true\n  truthy: disable\n";
        let old = rule_settings("yaml", &["rules"], old_text).unwrap_or_default();
        let new = rule_settings("yaml", &["rules"], new_text).unwrap_or_default();
        let expected = [
            "yamllint: 0 rules enabled, 0 disabled, 1 changed",
            "  ~ anchors: enable -> forbid-undeclared-aliases=true, forbid-unused-anchors=true",
        ];
        assert_eq!(rule_report("yamllint", &old, &new), expected);
        assert_eq!(
            rule_report("yamllint", &new, &old),
            [
                "yamllint: 0 rules enabled, 0 disabled, 1 changed",
                "  ~ anchors: forbid-undeclared-aliases=true, forbid-unused-anchors=true -> enable",
            ]
        );

        let before = settings(&[("a11y/noX", "error")]);
        let after = settings(&[("a11y/noX/level", "error"), ("a11y/noX/options/max", "2")]);
        assert_eq!(
            rule_report("biome", &before, &after),
            [
                "biome: 0 rules enabled, 0 disabled, 1 changed",
                "  ~ a11y/noX: error -> level=error, options/max=2",
            ]
        );
    }
}
