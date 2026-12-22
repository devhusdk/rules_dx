use crate::manifests::{manifests, read_manifest};
use crate::platforms::{PlatformTable, platform_table};
use crate::toolchains::{ToolchainRow, toolchain_rows, toolchains_build};
use alloc::collections::{BTreeMap, BTreeSet};
use core::iter;
use serde_json::Value;
use std::env;
use std::path::PathBuf;

struct Committed {
    platforms: PlatformTable,
    table: Value,
    toolchains: BTreeMap<String, (Value, Vec<ToolchainRow>)>,
}

fn runfile(key: &str) -> PathBuf {
    dx_testing::rlocation(key).unwrap_or_else(|error| panic!("{key}: {error}"))
}

fn lang_json_paths() -> Vec<PathBuf> {
    env::var("DX_LANG_JSON")
        .expect("DX_LANG_JSON")
        .split(' ')
        .map(runfile)
        .collect()
}

fn committed() -> Committed {
    let table = read_manifest(&runfile(
        &env::var("DX_PLATFORMS_JSON").expect("DX_PLATFORMS_JSON"),
    ))
    .expect("platforms.json");
    let platforms = platform_table(&table).expect("platform table");
    let toolchains: BTreeMap<String, (Value, Vec<ToolchainRow>)> = manifests(&lang_json_paths())
        .expect("lang.json")
        .languages
        .into_iter()
        .filter(|(_, manifest)| manifest.get("toolchains").is_some())
        .map(|(lang, manifest)| {
            let rows = toolchain_rows(&lang, &manifest, &platforms)
                .unwrap_or_else(|error| panic!("{error}"));
            (lang, (manifest, rows))
        })
        .collect();
    assert!(
        !toolchains.is_empty(),
        "no lang.json has a toolchains block"
    );
    Committed {
        platforms,
        table,
        toolchains,
    }
}

fn strings(value: &Value) -> Vec<String> {
    value
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(str::to_owned)
        .collect()
}

fn constraints(row: &ToolchainRow) -> impl Iterator<Item = &String> {
    row.exec.iter().chain(&row.target).flatten()
}

#[test]
fn every_host_platform_has_a_toolchain() {
    let committed = committed();
    for (lang, (manifest, rows)) in &committed.toolchains {
        let have: BTreeSet<BTreeSet<String>> = rows
            .iter()
            .map(|row| {
                row.exec
                    .as_ref()
                    .or(row.target.as_ref())
                    .into_iter()
                    .flatten()
                    .cloned()
                    .collect()
            })
            .collect();
        let anywhere = have.contains(&BTreeSet::new());
        let spec = &manifest["toolchains"];
        for (name, row) in &committed.platforms.platforms {
            let offered = manifest["platforms"]
                .as_array()
                .is_none_or(|list| list.iter().any(|item| item == name.as_str()));
            let external = strings(&spec["external"]).contains(name);
            if row["host"] == true && offered && !external {
                let mut wanted: BTreeSet<String> =
                    strings(&row["constraints"]).into_iter().collect();
                wanted.extend(strings(
                    &spec["constraints"]["os"][row["os"].as_str().expect("os")],
                ));
                wanted.extend(strings(&spec["constraints"]["platform"][name.as_str()]));
                assert!(
                    anywhere || have.contains(&wanted),
                    "toolchains/{lang} has no toolchain for {name}"
                );
            }
        }
    }
}

fn table_labels(table: &Value) -> BTreeSet<String> {
    let mut labels = BTreeSet::new();
    for axis in ["os", "cpu"] {
        for value in table[axis].as_object().expect("axis").values() {
            labels.extend(
                value
                    .as_array()
                    .map_or_else(|| vec![value], |items| items.iter().collect())
                    .into_iter()
                    .filter_map(Value::as_str)
                    .map(str::to_owned),
            );
        }
    }
    for row in table["platforms"].as_object().expect("platforms").values() {
        for libc in row["libc"]
            .as_object()
            .into_iter()
            .flat_map(|libc| libc.values())
        {
            labels.extend(strings(&libc["constraints"]));
        }
    }
    labels
}

fn hub_of(target: &str) -> String {
    let hub = target.split("//").next().expect("hub");
    hub.split('{').next().expect("hub").to_owned()
}

#[test]
fn outside_labels_come_from_the_table_platforms_or_the_language() {
    let committed = committed();
    let allowed = table_labels(&committed.table);
    for (lang, (manifest, rows)) in &committed.toolchains {
        let spec = &manifest["toolchains"];
        let kinds: Vec<&Value> = iter::once(spec)
            .chain(spec["extra"].as_array().into_iter().flatten())
            .collect();
        let mut owns = BTreeSet::new();
        let mut hubs = Vec::new();
        let mut own_constraints = BTreeSet::new();
        for kind in &kinds {
            let _new = owns.insert(kind["type"].as_str().expect("type").to_owned());
            owns.extend(strings(&kind["target_settings"]));
            hubs.push(hub_of(kind["target"].as_str().expect("target")));
            for group in kind["constraints"]
                .as_object()
                .into_iter()
                .flat_map(|object| object.values())
            {
                for labels in group
                    .as_object()
                    .into_iter()
                    .flat_map(|object| object.values())
                {
                    own_constraints.extend(strings(labels));
                }
            }
            for values in kind["variants"]
                .as_object()
                .into_iter()
                .flat_map(|object| object.values())
            {
                for value in values
                    .as_object()
                    .into_iter()
                    .flat_map(|object| object.values())
                {
                    own_constraints.extend(strings(&value["constraints"]));
                    owns.extend(strings(&value["target_settings"]));
                }
            }
        }
        for row in rows {
            for constraint in constraints(row) {
                assert!(
                    allowed.contains(constraint) || own_constraints.contains(constraint),
                    "toolchains/{lang} {}: {constraint}",
                    row.name
                );
            }
            for label in row
                .settings
                .iter()
                .chain([&row.toolchain, &row.toolchain_type])
            {
                assert!(
                    allowed.contains(label)
                        || owns.contains(label)
                        || own_constraints.contains(label)
                        || hubs.iter().any(|hub| label.starts_with(hub.as_str()))
                        || label.starts_with("@platforms//"),
                    "toolchains/{lang} {}: {label} is outside the table and the language",
                    row.name
                );
            }
        }
    }
}

#[test]
fn specific_toolchains_sort_before_general_ones() {
    let committed = committed();
    for (lang, (_, rows)) in &committed.toolchains {
        let sided: Vec<(&str, BTreeSet<(&str, &String)>)> = rows
            .iter()
            .map(|row| {
                let exec = row.exec.iter().flatten().map(|label| ("exec", label));
                let target = row.target.iter().flatten().map(|label| ("target", label));
                (row.name.as_str(), exec.chain(target).collect())
            })
            .collect();
        for (at, &(general_name, ref general)) in sided.iter().enumerate() {
            for &(specific_name, ref specific) in sided.iter().skip(at + 1) {
                assert!(
                    !(general.is_subset(specific) && general != specific),
                    "toolchains/{lang}: {general_name} sorts before the more specific {specific_name}"
                );
            }
        }
    }
}

#[test]
fn packages_load_nothing_but_platform_constraints() {
    let committed = committed();
    for (lang, (manifest, _)) in &committed.toolchains {
        let build = toolchains_build(lang, manifest, &committed.table)
            .unwrap_or_else(|error| panic!("{error}"));
        for line in build.lines().filter(|line| line.starts_with("load(")) {
            assert_eq!(
                line, "load(\"//core:platform_key.bzl\", \"platform_constraints\")",
                "toolchains/{lang} loads a .bzl"
            );
        }
    }
}

#[test]
fn every_lang_json_is_a_language_or_a_non_language() {
    let paths = lang_json_paths();
    let found = manifests(&paths).expect("lang.json");
    assert!(found.non_languages.contains_key("appimage"));
    assert!(!found.languages.contains_key("appimage"));
    assert_eq!(
        found.languages.len() + found.non_languages.len(),
        paths.len()
    );
}
