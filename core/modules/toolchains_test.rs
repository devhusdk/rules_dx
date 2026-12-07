//! The generated `toolchains/<lang>` packages cover the platform table and stay load-free, light and ordered.

extern crate alloc;

#[cfg(test)]
mod tests {
    use alloc::collections::BTreeSet;
    use std::path::Path;

    use core::iter;
    use serde_json::Value;
    use std::env;
    use std::fs;

    struct Toolchain {
        constraints: BTreeSet<String>,
        labels: Vec<String>,
        name: String,
        sided: BTreeSet<String>,
    }

    fn json(path: &Path) -> Value {
        serde_json::from_str(&fs::read_to_string(path).expect("read json")).expect("parse json")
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
            .map(|chunk| {
                let block = chunk.split("\n)").next().expect("block");
                let exec = block
                    .split("exec_compatible_with = [")
                    .nth(1)
                    .or_else(|| block.split("target_compatible_with = [").nth(1))
                    .and_then(|rest| rest.split(']').next())
                    .unwrap_or("");
                let list = |attr: &str| {
                    block
                        .split(&format!("{attr} = ["))
                        .nth(1)
                        .and_then(|rest| rest.split(']').next())
                        .map(quoted)
                        .unwrap_or_default()
                };
                let sided = ["exec_compatible_with", "target_compatible_with"]
                    .iter()
                    .flat_map(|attr| {
                        list(attr)
                            .into_iter()
                            .map(move |label| format!("{attr}:{label}"))
                    })
                    .collect();
                Toolchain {
                    constraints: quoted(exec).into_iter().collect(),
                    labels: quoted(block)
                        .into_iter()
                        .filter(|text| text.contains("//"))
                        .collect(),
                    name: block
                        .split("name = \"")
                        .nth(1)
                        .and_then(|rest| rest.split('"').next())
                        .expect("toolchain name")
                        .to_owned(),
                    sided,
                }
            })
            .collect()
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

    fn packages(root: &Path) -> Vec<String> {
        let mut found: Vec<String> = fs::read_dir(root.join("toolchains"))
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

    fn each_package(check: impl Fn(&str, &Value, &Value, &str)) {
        let root = dx_testing::rules_dx_source().unwrap();
        let table = json(&root.join("platforms/platforms.json"));
        let names = packages(&root);
        assert!(!names.is_empty(), "no toolchains/<lang> package");
        for lang in names {
            let manifest = json(&root.join(&lang).join("lang.json"));
            let build = fs::read_to_string(root.join("toolchains").join(&lang).join("BUILD.bazel"))
                .expect("read BUILD.bazel");
            check(&lang, &table, &manifest, &build);
        }
    }

    #[test]
    fn committed_toolchains_match_the_generator() {
        let root = dx_testing::rules_dx_source().unwrap();
        let generator = dx_testing::rlocation(
            &env::var("DX_LANG_PROJECTIONS").expect("DX_LANG_PROJECTIONS names the generator"),
        )
        .expect("generator runfile");
        let out = dx_test_scratch::scratch("toolchains").unwrap();
        let langs = packages(&root);
        assert!(!langs.is_empty(), "no toolchains/<lang> package");
        let core_aspects = format!(
            "core_aspects={}",
            root.join("core/quality/core_aspects.json").display()
        );
        let platforms = format!(
            "platforms_json={}",
            root.join("platforms/platforms.json").display()
        );
        let outputs: Vec<String> = langs
            .iter()
            .map(|lang| format!("toolchains/{lang}={}", out.path().join(lang).display()))
            .collect();
        let manifests: Vec<String> = langs
            .iter()
            .map(|lang| root.join(lang).join("lang.json").display().to_string())
            .collect();
        let mut args = vec![core_aspects.as_str(), platforms.as_str()];
        args.extend(outputs.iter().map(String::as_str));
        args.push("--");
        args.extend(manifests.iter().map(String::as_str));
        let run = dx_testing::run(&generator, &args, &[]).expect("run the generator");
        assert!(run.status.success(), "{}", run.stderr);
        for lang in &langs {
            let committed =
                fs::read_to_string(root.join("toolchains").join(lang).join("BUILD.bazel"))
                    .expect("read BUILD.bazel");
            let generated = fs::read_to_string(out.path().join(lang)).expect("read generated");
            assert!(
                committed == generated,
                "toolchains/{lang}/BUILD.bazel differs from the generator; run `bazel run //core/modules:update_lang_projections`"
            );
        }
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
            let spec = &manifest["toolchains"];
            let mut owns = vec![spec["type"].as_str().expect("type").to_owned()];
            let mut hubs = vec![hub_of(spec["target"].as_str().expect("target"))];
            owns.extend(strings(&spec["target_settings"]));
            let mut own_constraints = BTreeSet::new();
            for extra in spec["extra"].as_array().into_iter().flatten() {
                owns.push(extra["type"].as_str().expect("extra type").to_owned());
                owns.extend(strings(&extra["target_settings"]));
                hubs.push(hub_of(extra["target"].as_str().expect("extra target")));
            }
            let kinds = iter::once(spec).chain(spec["extra"].as_array().into_iter().flatten());
            for kind in kinds {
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
            for toolchain in toolchains(build) {
                for constraint in &toolchain.constraints {
                    assert!(
                        allowed.contains(constraint) || own_constraints.contains(constraint),
                        "toolchains/{lang}: {constraint}"
                    );
                }
                for label in &toolchain.labels {
                    let ok = allowed.contains(label)
                        || owns.contains(label)
                        || own_constraints.contains(label)
                        || hubs.iter().any(|hub| label.starts_with(hub.as_str()))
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
            let mut found = toolchains(build);
            found.sort_by(|left, right| left.name.cmp(&right.name));
            for (later, general) in found.iter().enumerate() {
                for specific in &found[later + 1..] {
                    assert!(
                        !(general.sided.is_subset(&specific.sided)
                            && general.sided != specific.sided),
                        "toolchains/{lang}: {} sorts before the more specific {}",
                        general.name,
                        specific.name
                    );
                }
            }
        });
    }
}
