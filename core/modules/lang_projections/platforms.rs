use crate::manifests::{json_decode_line, str_at};
use alloc::collections::BTreeSet;
use core::fmt::Write as _;
use serde_json::{Map, Value};

pub(super) const PLATFORMS_REFRESH: &str = "Generated from platforms/platforms.json by //core/modules:lang_projections; refresh with `bazel run //core/modules:update_lang_projections`.";

pub(super) struct PlatformTable {
    cpu_constraints: Value,
    emulated_by: Map<String, Value>,
    glibc: String,
    host: Vec<String>,
    host_glibc: String,
    min_os: Map<String, Value>,
    os_constraints: Value,
    pub(super) platforms: Map<String, Value>,
    supported: Vec<String>,
}

pub(super) fn platform_constraints(
    name: &str,
    row: &Value,
    table: &Value,
) -> Result<Vec<Value>, String> {
    let os = str_at(row.get("os").unwrap_or(&Value::Null), &format!("{name} os"))?;
    let cpu = str_at(
        row.get("cpu").unwrap_or(&Value::Null),
        &format!("{name} cpu"),
    )?;
    let mut constraints = table
        .get("os")
        .and_then(|os_table| os_table.get(os))
        .and_then(Value::as_array)
        .ok_or_else(|| format!("{name}: os {os} is not in the os table"))?
        .clone();
    let cpu_constraint = table
        .get("cpu")
        .and_then(|cpu_table| cpu_table.get(cpu))
        .filter(|constraint| constraint.is_string())
        .ok_or_else(|| format!("{name}: cpu {cpu} is not in the cpu table"))?;
    if !constraints.contains(cpu_constraint) {
        constraints.push(cpu_constraint.clone());
    }
    Ok(constraints)
}

fn min_os_floors(table: &Value) -> Result<Map<String, Value>, String> {
    let floors = table["min_os"]
        .as_object()
        .ok_or("platforms.json min_os is not an object")?;
    for (os, version) in floors {
        let _checked_version = str_at(version, &format!("platforms.json min_os {os}"))?;
        if table["os"].get(os).is_none() {
            return Err(format!("platforms.json min_os {os} is not in the os table"));
        }
    }
    Ok(floors.clone())
}

pub(super) fn platform_table(table: &Value) -> Result<PlatformTable, String> {
    let rows = table["platforms"]
        .as_object()
        .ok_or("platforms.json platforms is not an object")?;
    let mut found = PlatformTable {
        platforms: Map::new(),
        os_constraints: table["os"].clone(),
        cpu_constraints: table["cpu"].clone(),
        host: Vec::new(),
        supported: Vec::new(),
        emulated_by: Map::new(),
        glibc: str_at(&table["glibc"], "platforms.json glibc")?.to_owned(),
        host_glibc: str_at(&table["host_glibc"], "platforms.json host_glibc")?.to_owned(),
        min_os: min_os_floors(table)?,
    };
    for (name, row) in rows {
        let mut entry = row
            .as_object()
            .ok_or_else(|| format!("{name} is not an object"))?
            .clone();
        for key in ["owner", "rust", "c"] {
            let _checked_key = str_at(&row[key], &format!("{name} {key}"))?;
        }
        if let Some(listed) = row.get("names") {
            let names = listed
                .as_object()
                .ok_or_else(|| format!("{name} names is not an object"))?;
            for (scheme, value) in names {
                let _checked_name = str_at(value, &format!("{name} names {scheme}"))?;
            }
        }
        if let Some(declared) = row.get("emulated_by") {
            let emulator = str_at(declared, &format!("{name} emulated_by"))?;
            if emulator == name
                || rows.get(emulator).and_then(|other| other["host"].as_bool()) != Some(true)
            {
                return Err(format!(
                    "{name} is emulated_by {emulator}, which is not another host platform"
                ));
            }
            let _previous_3 = found
                .emulated_by
                .insert(name.clone(), Value::String(emulator.to_owned()));
        }
        let host = row["host"]
            .as_bool()
            .ok_or_else(|| format!("{name} host is not a boolean"))?;
        let supported = row["supported"]
            .as_bool()
            .ok_or_else(|| format!("{name} supported is not a boolean"))?;
        if supported && !host {
            return Err(format!("{name} is supported but not a host"));
        }
        let reason = row
            .get("unsupported")
            .map(|declared| str_at(declared, &format!("{name} unsupported")))
            .transpose()?
            .unwrap_or_default();
        if (host && !supported) == reason.is_empty() {
            return Err(format!(
                "{name}: a host that is not supported says why in unsupported, and no other platform does"
            ));
        }
        let issue = row
            .get("issue")
            .map(|declared| {
                declared
                    .as_u64()
                    .filter(|number| *number > 0)
                    .ok_or_else(|| format!("{name} issue is not an issue number"))
            })
            .transpose()?;
        if reason.is_empty() == issue.is_some() {
            return Err(format!(
                "{name}: a host that is not supported names its issue number in issue, and no other platform does"
            ));
        }
        if host {
            found.host.push(name.clone());
        }
        if supported {
            found.supported.push(name.clone());
        }
        let _previous_4 = entry.insert(
            "constraints".to_owned(),
            Value::Array(platform_constraints(name, row, table)?),
        );
        let _previous_5 = entry
            .entry("libc")
            .or_insert_with(|| Value::Object(Map::new()));
        let _previous_6 = found.platforms.insert(name.clone(), Value::Object(entry));
    }
    Ok(found)
}

pub(super) fn constraint_call(
    text: &mut String,
    attr: &str,
    key: &str,
    extra: &[String],
) -> Result<(), String> {
    write!(text, "    {attr} = platform_constraints(\"{key}\")")
        .map_err(|error| error.to_string())?;
    match extra {
        [] => {}
        [label] => write!(text, " + [\"{label}\"]").map_err(|error| error.to_string())?,
        _ => {
            text.push_str(" + [\n");
            for label in extra {
                writeln!(text, "        \"{label}\",").map_err(|error| error.to_string())?;
            }
            text.push_str("    ]");
        }
    }
    text.push_str(",\n");
    Ok(())
}

pub(super) fn label_list(text: &mut String, attr: &str, labels: &[String]) -> Result<(), String> {
    writeln!(text, "    {attr} = [").map_err(|error| error.to_string())?;
    for label in labels {
        writeln!(text, "        \"{label}\",").map_err(|error| error.to_string())?;
    }
    text.push_str("    ],\n");
    Ok(())
}

pub(super) fn platforms_bzl(table: &Value) -> Result<String, String> {
    let parsed = platform_table(table)?;
    let platforms = json_decode_line("PLATFORMS", &Value::Object(parsed.platforms))?;
    let os = json_decode_line("OS_CONSTRAINTS", &parsed.os_constraints)?;
    let cpu = json_decode_line("CPU_CONSTRAINTS", &parsed.cpu_constraints)?;
    let emulated_by = json_decode_line("EMULATED_BY", &Value::Object(parsed.emulated_by))?;
    let glibc = Value::String(parsed.glibc);
    let host_glibc = Value::String(parsed.host_glibc);
    let min_os = json_decode_line("MIN_OS_FLOOR", &Value::Object(parsed.min_os))?;
    let host = name_list(&parsed.host)?;
    let supported = name_list(&parsed.supported)?;
    Ok(format!(
        "\"\"\"{PLATFORMS_REFRESH}\"\"\"\n\nvisibility(\"public\")\n\n{platforms}\n{os}\n{cpu}\n{emulated_by}\nGLIBC_FLOOR = {glibc}\n\nHOST_GLIBC_FLOOR = {host_glibc}\n\n{min_os}\nHOST_PLATFORMS = {host}\n\nSUPPORTED_PLATFORMS = {supported}\n"
    ))
}

pub(super) fn platform_keys_bzl(table: &Value) -> Result<String, String> {
    let parsed = platform_table(table)?;
    let mut keys = Map::new();
    for (name, row) in parsed.platforms {
        let fields = ["os", "cpu", "constraints", "names"]
            .into_iter()
            .filter_map(|field| {
                row.get(field)
                    .map(|value| (field.to_owned(), value.clone()))
            })
            .collect();
        let _previous = keys.insert(name, Value::Object(fields));
    }
    let platforms = json_decode_line("PLATFORMS", &Value::Object(keys))?;
    let host = name_list(&parsed.host)?;
    Ok(format!(
        "\"\"\"{PLATFORMS_REFRESH}\"\"\"\n\nvisibility(\"public\")\n\n{platforms}\nHOST_PLATFORMS = {host}\n"
    ))
}

fn name_list(names: &[String]) -> Result<String, String> {
    let quoted = names
        .iter()
        .map(|name| serde_json::to_string(name).map_err(|error| error.to_string()))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(format!("[{}]", quoted.join(", ")))
}

fn rust_names(name: &str, doc: &str, names: &[String]) -> Result<String, String> {
    Ok(format!(
        "/// {doc}\npub const {name}: [&str; {}] = {};\n",
        names.len(),
        name_list(names)?
    ))
}

pub(super) fn platforms_rs(table: &Value) -> Result<String, String> {
    let parsed = platform_table(table)?;
    let mut triples = BTreeSet::new();
    for (name, row) in &parsed.platforms {
        let _new = triples.insert(str_at(&row["rust"], &format!("{name} rust"))?.to_owned());
        for (libc, variant) in row["libc"].as_object().into_iter().flatten() {
            let triple = str_at(&variant["rust"], &format!("{name} libc {libc} rust"))?;
            let _new_libc = triples.insert(triple.to_owned());
        }
    }
    let mut reasons = Vec::new();
    for (name, row) in &parsed.platforms {
        if let Some(reason) = row.get("unsupported") {
            reasons.push(format!("({}, {reason})", Value::String(name.clone())));
        }
    }
    Ok(format!(
        "//! Platforms the rules support and the ones that can host the toolchain.\n\n{}{}/// Hosts that no language supports, with the reason.\npub const UNSUPPORTED_HOSTS: [(&str, &str); {}] = [{}];\n{}",
        rust_names(
            "HOST_PLATFORMS",
            "Platforms that can host the toolchain.",
            &parsed.host
        )?,
        rust_names(
            "SUPPORTED_PLATFORMS",
            "Platforms the rules support.",
            &parsed.supported
        )?,
        reasons.len(),
        reasons.join(", "),
        rust_names(
            "RUST_TRIPLES",
            "Rust target triples of every platform and libc variant, sorted.",
            &triples.into_iter().collect::<Vec<_>>()
        )?
    ))
}
