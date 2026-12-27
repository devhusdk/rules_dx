use crate::manifests::str_at;
use crate::registries::REFRESH;
use core::fmt::Write as _;
use serde_json::Value;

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
