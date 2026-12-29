use crate::manifests::str_at;
use alloc::collections::BTreeSet;
use serde_json::{Map, Value};

pub(super) struct PlatformTable {
    host: Vec<String>,
    pub(super) platforms: Map<String, Value>,
}

fn platform_constraints(name: &str, row: &Value, table: &Value) -> Result<Vec<Value>, String> {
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

fn check_min_os(table: &Value) -> Result<(), String> {
    let floors = table["min_os"]
        .as_object()
        .ok_or("platforms.json min_os is not an object")?;
    for (os, version) in floors {
        let _checked_version = str_at(version, &format!("platforms.json min_os {os}"))?;
        if table["os"].get(os).is_none() {
            return Err(format!("platforms.json min_os {os} is not in the os table"));
        }
    }
    Ok(())
}

fn check_floors(table: &Value) -> Result<(), String> {
    for key in ["glibc", "host_glibc"] {
        let _checked_floor = str_at(&table[key], &format!("platforms.json {key}"))?;
    }
    check_min_os(table)
}

pub(super) fn platform_table(table: &Value) -> Result<PlatformTable, String> {
    check_floors(table)?;
    let rows = table["platforms"]
        .as_object()
        .ok_or("platforms.json platforms is not an object")?;
    let mut found = PlatformTable {
        platforms: Map::new(),
        host: Vec::new(),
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
        }
        let host = row["host"]
            .as_bool()
            .ok_or_else(|| format!("{name} host is not a boolean"))?;
        if host {
            found.host.push(name.clone());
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
        if let Some(cross) = row.get("rust_cross") {
            let triple = str_at(cross, &format!("{name} rust_cross"))?;
            let _new_cross = triples.insert(triple.to_owned());
        }
        for (libc, variant) in row["libc"].as_object().into_iter().flatten() {
            let triple = str_at(&variant["rust"], &format!("{name} libc {libc} rust"))?;
            let _new_libc = triples.insert(triple.to_owned());
        }
    }
    Ok(format!(
        "//! Platforms that can host the toolchain.\n\n{}{}",
        rust_names(
            "HOST_PLATFORMS",
            "Platforms that can host the toolchain.",
            &parsed.host
        )?,
        rust_names(
            "RUST_TRIPLES",
            "Rust target triples of every platform and libc variant, sorted.",
            &triples.into_iter().collect::<Vec<_>>()
        )?
    ))
}
