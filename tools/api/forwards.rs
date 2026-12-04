extern crate alloc;

use alloc::collections::BTreeSet;

use serde::Serialize;
use serde_json::Value;

#[derive(Serialize)]
struct Forward {
    attrs: BTreeSet<String>,
    function: String,
    kind: String,
    label: String,
}

pub(crate) fn forwards_json(query: &str) -> Result<String, String> {
    let mut forwards = Vec::new();
    for line in query.lines().filter(|line| !line.trim().is_empty()) {
        let target: Value =
            serde_json::from_str(line).map_err(|error| format!("bazel query: {error}"))?;
        let Some(rule) = target.get("rule") else {
            continue;
        };
        let name = rule["name"]
            .as_str()
            .ok_or_else(|| format!("bazel query: a rule has no name: {line}"))?;
        let attrs = rule["attribute"]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or_default();
        let Some(function) = attrs
            .iter()
            .find(|attr| attr["name"] == "generator_function")
            .and_then(|attr| attr["stringValue"].as_str())
            .filter(|function| !function.is_empty())
        else {
            continue;
        };
        let kind = rule["ruleClass"]
            .as_str()
            .ok_or_else(|| format!("bazel query: {name} has no ruleClass"))?;
        forwards.push(Forward {
            attrs: attrs
                .iter()
                .filter(|attr| attr["explicitlySpecified"] == true)
                .filter_map(|attr| attr["name"].as_str())
                .filter(|attr_name| {
                    !attr_name.starts_with(['$', ':'])
                        && *attr_name != "name"
                        && !attr_name.starts_with("generator_")
                })
                .map(str::to_owned)
                .collect(),
            function: function.to_owned(),
            kind: kind.to_owned(),
            label: format!(
                "//{}",
                name.split_once("//").map_or(name, |(_, label)| label)
            ),
        });
    }
    forwards.sort_by(|left, right| left.label.cmp(&right.label));
    let mut text = serde_json::to_string_pretty(&forwards).map_err(|error| error.to_string())?;
    text.push('\n');
    Ok(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn target(name: &str, function: &str) -> String {
        serde_json::json!({
            "type": "RULE",
            "rule": {
                "name": name,
                "ruleClass": "rust_test",
                "location": "/abs/path/BUILD.bazel:1:1",
                "attribute": [
                    {"name": "name", "type": "STRING", "stringValue": "lib", "explicitlySpecified": true},
                    {"name": "generator_function", "type": "STRING", "stringValue": function, "explicitlySpecified": true},
                    {"name": "generator_name", "type": "STRING", "stringValue": "lib", "explicitlySpecified": true},
                    {"name": "edition", "type": "STRING", "stringValue": "2024", "explicitlySpecified": true},
                    {"name": "srcs", "type": "LABEL_LIST", "explicitlySpecified": true},
                    {"name": "crate_root", "type": "LABEL", "explicitlySpecified": false},
                    {"name": "$rule_implementation_hash", "type": "STRING", "stringValue": "8de8"},
                    {"name": "$toolchain", "type": "LABEL", "explicitlySpecified": true},
                    {"name": ":host", "type": "LABEL", "explicitlySpecified": true},
                ],
            },
        })
        .to_string()
    }

    #[test]
    fn forwards_keep_the_set_attrs_of_each_generated_rule_sorted_by_label() {
        let plain = serde_json::json!({
            "type": "RULE",
            "rule": {"name": "//pkg:plain", "ruleClass": "filegroup", "attribute": [
                {"name": "srcs", "type": "LABEL_LIST", "explicitlySpecified": true},
            ]},
        })
        .to_string();
        let output = [
            target("@@+api_fixtures+dx_api_fixtures//pkg:zeta", "demo_test"),
            plain,
            String::new(),
            target("@@+api_fixtures+dx_api_fixtures//pkg:alpha", "demo_test"),
        ]
        .join("\n");
        let json: Value = serde_json::from_str(&forwards_json(&output).expect("the output parses"))
            .expect("forwards.json parses");
        assert_eq!(
            json,
            serde_json::json!([
                {"label": "//pkg:alpha", "kind": "rust_test", "function": "demo_test", "attrs": ["edition", "srcs"]},
                {"label": "//pkg:zeta", "kind": "rust_test", "function": "demo_test", "attrs": ["edition", "srcs"]},
            ])
        );
    }

    #[test]
    fn forwards_reject_a_rule_without_a_class() {
        let output = target("//pkg:lib", "demo_test").replace("\"ruleClass\"", "\"class\"");
        assert_eq!(
            forwards_json(&output),
            Err("bazel query: //pkg:lib has no ruleClass".to_owned())
        );
    }
}
