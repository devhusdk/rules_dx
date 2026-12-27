use crate::aspects::{aspect_names, is_shard};
use crate::manifests::str_at;
use crate::registries::REFRESH;
use alloc::collections::{BTreeMap, BTreeSet};
use core::fmt::Write as _;
use serde_json::Value;

pub(super) fn conformance_quality_bzl(
    manifests: &BTreeMap<String, Value>,
) -> Result<String, String> {
    let mut loads: BTreeMap<(String, String), BTreeSet<String>> = BTreeMap::new();
    let mut subjects = Vec::new();
    for (lang, manifest) in manifests {
        let quality = &manifest["quality"];
        let mut kinds = Vec::new();
        for kind in ["format", "lint"] {
            let Some(listed) = quality
                .get("aspects")
                .and_then(|aspects| aspects.get(kind))
                .filter(|names| names.is_array())
            else {
                continue;
            };
            let names: Vec<String> = aspect_names(listed)?
                .into_iter()
                .filter(|n| is_shard(n))
                .collect();
            if names.is_empty() {
                continue;
            }
            let label = str_at(&quality["bzl"], "quality.bzl")?;
            let (package, file) = label
                .split_once(':')
                .ok_or_else(|| format!("{label}: quality.bzl is not package:file"))?;
            loads
                .entry((package.to_owned(), file.to_owned()))
                .or_default()
                .extend(names.iter().cloned());
            kinds.push((kind, names));
        }
        if !kinds.is_empty() {
            subjects.push((lang, kinds));
        }
    }
    let _previous = loads
        .entry(("core/testing".to_owned(), "config_subject.bzl".to_owned()))
        .or_default()
        .insert("config_subject_rule".to_owned());
    let mut text = format!("\"\"\"{REFRESH}\"\"\"\n\n");
    for (key, symbols) in &loads {
        let quoted: Vec<String> = symbols.iter().map(|name| format!("\"{name}\"")).collect();
        writeln!(
            text,
            "load(\"//{}:{}\", {})",
            key.0,
            key.1,
            quoted.join(", ")
        )
        .map_err(|error| error.to_string())?;
    }
    text.push_str("\nvisibility([\"//...\"])\n");
    for subject in &subjects {
        let lang = subject.0;
        for entry in &subject.1 {
            let kind = entry.0;
            write!(
                text,
                "\n{lang}_{kind}_subject = config_subject_rule([{}])\n",
                entry.1.join(", ")
            )
            .map_err(|error| error.to_string())?;
        }
    }
    text.push_str("\nQUALITY_SUBJECTS = {\n");
    for subject in &subjects {
        let lang = subject.0;
        writeln!(text, "    \"{lang}\": {{").map_err(|error| error.to_string())?;
        for entry in &subject.1 {
            let kind = entry.0;
            writeln!(text, "        \"{kind}\": {lang}_{kind}_subject,")
                .map_err(|error| error.to_string())?;
        }
        text.push_str("    },\n");
    }
    text.push_str("}\n");
    Ok(text)
}

pub(super) fn rules_dx_label(bzl: &str) -> String {
    format!("@rules_dx//{bzl}")
}

pub(super) fn quality_members_bzl(core: &Value) -> Result<String, String> {
    let mut text = format!(
        "\"\"\"{REFRESH}\"\"\"\n\nvisibility([\"//core/...\"])\n\nQUALITY_ATTR_ASPECTS = {{\n"
    );
    let groups = core["attr_aspects"]
        .as_object()
        .ok_or("core_aspects attr_aspects is not an object of attribute lists")?;
    for (group, names) in groups {
        let names = names
            .as_array()
            .ok_or_else(|| format!("core_aspects attr_aspects.{group} is not a list"))?;
        let quoted = names
            .iter()
            .map(|name| str_at(name, "attr_aspects attribute").map(|name| format!("\"{name}\"")))
            .collect::<Result<Vec<String>, String>>()?;
        writeln!(text, "    \"{group}\": [{}],", quoted.join(", "))
            .map_err(|error| error.to_string())?;
    }
    text.push_str("}\n\nQUALITY_INERT = {\n");
    for group in ["kinds", "rule_files"] {
        let names = core
            .get("inert")
            .and_then(|inert| inert.get(group))
            .and_then(Value::as_array)
            .ok_or_else(|| format!("core_aspects inert.{group} is not a list"))?;
        push_list(&mut text, group, names)?;
    }
    text.push_str("}\n");
    Ok(text)
}

fn push_list(text: &mut String, group: &str, names: &[Value]) -> Result<(), String> {
    writeln!(text, "    \"{group}\": [").map_err(|error| error.to_string())?;
    for name in names {
        writeln!(text, "        \"{}\",", str_at(name, group)?)
            .map_err(|error| error.to_string())?;
    }
    text.push_str("    ],\n");
    Ok(())
}
