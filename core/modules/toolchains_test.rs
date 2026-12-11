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
        labels.extend(iter::once(
            table["cpu"][row["cpu"].as_str().expect("cpu")]
                .as_str()
                .expect("cpu label")
                .to_owned(),
        ));
        labels
    }

    fn hub_of(target: &str) -> String {
        let hub = target.split("//").next().expect("hub");
        hub.split('{').next().expect("hub").to_owned()
    }

    const PLATFORM_KEY_LOAD: &str = "load(\"//core:platform_key.bzl\", \"platform_constraints\")\n";

    fn expand_platform_constraints(build: &str, table: &Value) -> String {
        build
            .replace(PLATFORM_KEY_LOAD, "")
            .lines()
            .map(|line| {
                let Some((head, call)) = line.split_once("platform_constraints(\"") else {
                    return line.to_owned();
                };
                let (key, rest) = call.split_once("\")").expect("closing quote");
                let labels = platform_labels(table, key)
                    .into_iter()
                    .map(|label| format!("\"{label}\""));
                let extra = rest
                    .strip_prefix(" + [")
                    .and_then(|tail| tail.strip_suffix("],"))
                    .map(str::to_owned);
                let all = labels.chain(extra).collect::<Vec<_>>().join(", ");
                format!("{head}[{all}],")
            })
            .collect::<Vec<_>>()
            .join("\n")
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
            check(
                &lang,
                &table,
                &manifest,
                &expand_platform_constraints(&build, &table),
            );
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
            let at = committed
                .lines()
                .zip(generated.lines())
                .position(|(have, want)| have != want)
                .unwrap_or_else(|| committed.lines().count().min(generated.lines().count()));
            assert!(
                committed == generated,
                "toolchains/{lang}/BUILD.bazel differs from the generator at line {}:\n- committed: {:?}\n+ generated: {:?}\nrun `bazel run //core/modules:update_lang_projections`",
                at + 1,
                committed.lines().nth(at),
                generated.lines().nth(at)
            );
        }
    }

    #[test]
    fn every_host_platform_has_a_toolchain() {
        each_package(|lang, table, manifest, build| {
            let have: BTreeSet<BTreeSet<String>> = toolchains(build)
                .into_iter()
                .map(|toolchain| toolchain.constraints)
                .collect();
            for (name, row) in table["platforms"].as_object().expect("platforms") {
                let offered = manifest["platforms"]
                    .as_array()
                    .is_none_or(|list| list.iter().any(|item| item == name.as_str()));
                let anywhere = have.contains(&BTreeSet::new());
                let external = strings(&manifest["toolchains"]["external"]).contains(name);
                if row["host"] == true && offered && !external {
                    let mut wanted = platform_labels(table, name);
                    let constraints = &manifest["toolchains"]["constraints"];
                    wanted.extend(strings(&constraints["os"][row["os"].as_str().expect("os")]));
                    wanted.extend(strings(&constraints["platform"][name.as_str()]));
                    assert!(
                        anywhere || have.contains(&wanted),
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
