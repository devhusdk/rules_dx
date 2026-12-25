use crate::aspects::{aspect_names, is_shard};
use crate::manifests::str_at;
use crate::registries::REFRESH;
use alloc::collections::{BTreeMap, BTreeSet};
use core::fmt::Write as _;
use serde_json::Value;

#[derive(Debug, PartialEq)]
pub(super) struct QualityMember {
    pub(super) bzl: String,
    pub(super) capabilities: BTreeSet<String>,
    pub(super) id: String,
    pub(super) member: String,
}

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

pub(super) fn quality_rows(
    manifests: &BTreeMap<String, Value>,
    core: &Value,
) -> Result<Vec<QualityMember>, String> {
    let mut rows = Vec::new();
    for manifest in manifests.values() {
        let quality = &manifest["quality"];
        if quality.is_null() {
            continue;
        }
        let name = str_at(&manifest["name"], "name")?;
        let mut ids = vec![name];
        if !quality["family"].is_null() {
            ids.push(str_at(&quality["family"], "quality family")?);
        }
        for id in ids {
            rows.push((id.to_owned(), quality));
        }
    }
    let core_rows = core["quality"]
        .as_array()
        .ok_or("core_aspects quality is not a list")?;
    let mut tool_members = Vec::new();
    for row in core_rows {
        if !row["family"].is_null() {
            rows.push((
                str_at(&row["family"], "core_aspects family")?.to_owned(),
                row,
            ));
            continue;
        }
        if let Some(tool) = row_tool(row)? {
            tool_members.push(QualityMember {
                member: format!("{}_MEMBER", tool.to_uppercase()),
                id: tool,
                bzl: rules_dx_label(str_at(&row["bzl"], "bzl")?),
                capabilities: shard_capabilities(row)?,
            });
        }
    }
    let mut capabilities: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for manifest in manifests.values() {
        add_capabilities(&mut capabilities, &manifest["quality"])?;
    }
    for row in core_rows {
        if row["family"].is_null() && row_tool(row)?.is_some() {
            continue;
        }
        add_capabilities(&mut capabilities, row)?;
    }
    let mut members = rows
        .into_iter()
        .map(|(id, row)| {
            let bzl = rules_dx_label(str_at(&row["bzl"], "bzl")?);
            let bzl_capabilities = capabilities.get(&bzl).cloned().unwrap_or_default();
            Ok(QualityMember {
                id,
                bzl,
                member: "MEMBER".to_owned(),
                capabilities: bzl_capabilities,
            })
        })
        .collect::<Result<Vec<_>, String>>()?;
    members.extend(tool_members);
    Ok(members)
}

fn row_tool(row: &Value) -> Result<Option<String>, String> {
    let tools = row["tools"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default();
    if tools.len() > 1 {
        return Err(format!(
            "core_aspects row {} names more than one tool",
            row["bzl"]
        ));
    }
    tools
        .first()
        .map(|tool| str_at(tool, "core_aspects tool").map(str::to_owned))
        .transpose()
}

fn shard_capabilities(row: &Value) -> Result<BTreeSet<String>, String> {
    let mut capabilities = BTreeMap::new();
    add_capabilities(&mut capabilities, row)?;
    Ok(capabilities.into_values().flatten().collect())
}

fn add_capabilities(
    capabilities: &mut BTreeMap<String, BTreeSet<String>>,
    row: &Value,
) -> Result<(), String> {
    if row.is_null() {
        return Ok(());
    }
    let entry = capabilities
        .entry(rules_dx_label(str_at(&row["bzl"], "bzl")?))
        .or_default();
    if let Some(groups) = row["aspects"].as_object() {
        for (capability, names) in groups {
            if aspect_names(names)?.iter().any(|name| is_shard(name)) {
                let _previous = entry.insert(capability.clone());
            }
        }
    }
    Ok(())
}

pub(super) fn quality_members_bzl(
    manifests: &BTreeMap<String, Value>,
    core: &Value,
) -> Result<String, String> {
    let mut members: BTreeMap<String, QualityMember> = BTreeMap::new();
    for member in quality_rows(manifests, core)? {
        if let Some(other) = members.get(&member.id)
            && (&other.bzl, &other.member) != (&member.bzl, &member.member)
        {
            return Err(format!(
                "quality family {} names both {} and {}",
                member.id, other.bzl, member.bzl
            ));
        }
        let _previous = members.insert(member.id.clone(), member);
    }
    let mut text =
        format!("\"\"\"{REFRESH}\"\"\"\n\nvisibility([\"//core/...\"])\n\nQUALITY_MEMBERS = {{\n");
    for (id, member) in &members {
        let caps: Vec<String> = member
            .capabilities
            .iter()
            .map(|cap| format!("\"{cap}\""))
            .collect();
        let symbol = if member.member == "MEMBER" {
            String::new()
        } else {
            format!(", \"member\": \"{}\"", member.member)
        };
        writeln!(
            text,
            "    \"{id}\": {{\"bzl\": \"{}\", \"capabilities\": [{}]{symbol}}},",
            member.bzl,
            caps.join(", ")
        )
        .map_err(|error| error.to_string())?;
    }
    text.push_str("}\n\nQUALITY_ATTR_ASPECTS = {\n");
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
    text.push_str("}\n\nQUALITY_CARRIERS = [\n");
    for file in carrier_files(manifests, core)? {
        writeln!(text, "    \"{file}\",").map_err(|error| error.to_string())?;
    }
    text.push_str("]\n");
    Ok(text)
}

fn carrier_files(
    manifests: &BTreeMap<String, Value>,
    core: &Value,
) -> Result<BTreeSet<String>, String> {
    let names = |key: &str| {
        core[key]
            .as_array()
            .ok_or_else(|| format!("core_aspects {key} is not a list"))?
            .iter()
            .map(|name| str_at(name, key).map(str::to_owned))
            .collect::<Result<BTreeSet<String>, String>>()
    };
    let without_defs = names("languages_without_defs")?;
    let languages = manifests
        .values()
        .map(|manifest| str_at(&manifest["name"], "name").map(str::to_owned))
        .collect::<Result<BTreeSet<String>, String>>()?;
    if let Some(unknown) = without_defs.difference(&languages).next() {
        return Err(format!(
            "core_aspects languages_without_defs: no lang.json names {unknown}"
        ));
    }
    let mut files = names("carriers")?;
    files.extend(
        languages
            .difference(&without_defs)
            .map(|name| format!("//{name}/private:defs.bzl")),
    );
    Ok(files)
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
