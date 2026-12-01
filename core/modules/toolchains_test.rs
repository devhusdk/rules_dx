//! The generated `toolchains/<lang>` packages cover the platform table and stay load-free, light and ordered.

use std::collections::BTreeSet;
use std::path::Path;

use serde_json::Value;

struct Toolchain {
    constraints: BTreeSet<String>,
    labels: Vec<String>,
}

fn json(path: &Path) -> Value {
    serde_json::from_str(&std::fs::read_to_string(path).expect("read json")).expect("parse json")
}

fn quoted(text: &str) -> Vec<String> {
    text.split('"')
        .skip(1)
        .step_by(2)
        .map(str::to_owned)
        .collect()
}

fn toolchains(build: &str) -> Vec<Toolchain> {
    build
        .split("\ntoolchain(")
        .skip(1)
        .map(|block| {
            let block = block.split("\n)").next().expect("block");
            let exec = block
                .split("exec_compatible_with = [")
                .nth(1)
                .and_then(|rest| rest.split(']').next())
                .unwrap_or("");
            Toolchain {
                constraints: quoted(exec).into_iter().collect(),
                labels: quoted(block)
                    .into_iter()
                    .filter(|text| text.contains("//"))
                    .collect(),
            }
        })
        .collect()
}

fn packages(root: &Path) -> Vec<String> {
    let mut found: Vec<String> = std::fs::read_dir(root.join("toolchains"))
        .expect("read toolchains")
        .map(|entry| {
            entry
                .expect("entry")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    found.sort();
    found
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
    labels
}

fn platform_labels(table: &Value, name: &str) -> BTreeSet<String> {
    let row = &table["platforms"][name];
    let mut labels = BTreeSet::new();
    let os = &table["os"][row["os"].as_str().expect("os")];
    labels.extend(
        os.as_array()
            .expect("os list")
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_owned),
    );
    labels.insert(
        table["cpu"][row["cpu"].as_str().expect("cpu")]
            .as_str()
            .expect("cpu label")
            .to_owned(),
    );
    labels
}

fn each_package(check: impl Fn(&str, &Value, &Value, &str)) {
    let root = dx_testing::rules_dx_source().unwrap();
    let table = json(&root.join("platforms/platforms.json"));
    let names = packages(&root);
    assert!(!names.is_empty(), "no toolchains/<lang> package");
    for lang in names {
        let manifest = json(&root.join(&lang).join("lang.json"));
        let build =
            std::fs::read_to_string(root.join("toolchains").join(&lang).join("BUILD.bazel"))
                .expect("read BUILD.bazel");
        check(&lang, &table, &manifest, &build);
    }
}

#[test]
fn every_host_platform_has_a_toolchain() {
    each_package(|lang, table, _, build| {
        let have: BTreeSet<BTreeSet<String>> = toolchains(build)
            .into_iter()
            .map(|toolchain| toolchain.constraints)
            .collect();
        for (name, row) in table["platforms"].as_object().expect("platforms") {
            if row["host"] == true {
                assert!(
                    have.contains(&platform_labels(table, name)),
                    "toolchains/{lang} has no toolchain for {name}"
                );
            }
        }
    });
}

#[test]
fn packages_have_no_load() {
    each_package(|lang, _, _, build| {
        assert!(!build.contains("load("), "toolchains/{lang} loads a .bzl");
    });
}

#[test]
fn outside_labels_come_from_the_table_platforms_or_the_language() {
    each_package(|lang, table, manifest, build| {
        let allowed = table_labels(table);
        let own = manifest["toolchains"]["type"].as_str().expect("type");
        let hub = manifest["toolchains"]["target"]
            .as_str()
            .expect("target")
            .split("//")
            .next()
            .expect("hub")
            .to_owned();
        for toolchain in toolchains(build) {
            for constraint in &toolchain.constraints {
                assert!(
                    allowed.contains(constraint),
                    "toolchains/{lang}: {constraint}"
                );
            }
            for label in &toolchain.labels {
                let ok = allowed.contains(label)
                    || label == own
                    || label.starts_with(&hub)
                    || label.starts_with("@platforms//");
                assert!(
                    ok,
                    "toolchains/{lang}: {label} is outside the table and the language"
                );
            }
        }
    });
}

#[test]
fn specific_toolchains_sort_before_general_ones() {
    each_package(|lang, _, _, build| {
        let found = toolchains(build);
        for (later, general) in found.iter().enumerate() {
            for specific in &found[later + 1..] {
                assert!(
                    !(general.constraints.is_subset(&specific.constraints)
                        && general.constraints != specific.constraints),
                    "toolchains/{lang}: {:?} comes before the more specific {:?}",
                    general.constraints,
                    specific.constraints
                );
            }
        }
    });
}
