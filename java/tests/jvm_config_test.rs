//! Reads the shipped JVM config files and the pinned tools' own rule lists, and compares exact rule sets.
//!
//! Each config is "every rule of the pinned tool minus the documented exclusions", so a tool upgrade
//! that adds a rule fails here until the rule is either picked up or excluded with a reason.
extern crate alloc;

#[cfg(test)]
mod tests {
    use alloc::collections::{BTreeMap, BTreeSet};
    use core::iter::once;
    use std::fs::{self, File};
    use std::io::{self, Read as _};
    use std::path::{Path, PathBuf};

    use dx_testing::{env_file, env_files, resolve_runfiles};
    use quick_xml::events::{BytesStart, Event};
    use quick_xml::{Reader, XmlVersion};
    use zip::ZipArchive;

    type Set = BTreeSet<String>;

    /// detekt rules the config leaves off.
    const DETEKT_EXCLUDED: &[(&str, &str)] = &[(
        "comments/AbsentOrWrongFileLicense",
        "needs a license template the repo does not have",
    )];

    /// PMD rules the config leaves out: incorrect next to another check, or against Java idiom.
    const PMD_EXCLUDED: &[(&str, &str)] = &[
        (
            "codestyle/AtLeastOneConstructor",
            "contradicts UnnecessaryConstructor",
        ),
        ("codestyle/OnlyOneReturn", "forbids early returns"),
        (
            "codestyle/LocalVariableDeclarationShouldBeAtStartOfBlock",
            "contradicts PrematureDeclaration and VariableDeclarationUsageDistance",
        ),
        (
            "design/LoosePackageCoupling",
            "needs a package list to do anything",
        ),
        (
            "errorprone/WrongTestAnnotation",
            "by default it accepts only JUnit Jupiter",
        ),
    ];

    /// Warts the config leaves off, grouped by reason; the others are listed in the config files.
    const WART_EXCLUDED: &[(&str, &[&str])] = &[
        (
            "a group whose members the config lists one by one",
            &["Unsafe"],
        ),
        (
            "bans every == and has no alternative without a typeclass library",
            &["Equals"],
        ),
        (
            "bans every non-tail recursive walk of a tree, with no simple alternative",
            &["Recursion"],
        ),
    ];

    fn config(path: &str) -> String {
        let file = resolve_runfiles(&format!("_main/core/quality/configs/{path}"));
        fs::read_to_string(&file).unwrap_or_else(|error| panic!("{path}: {error}"))
    }

    fn jar_entry(jar: &Path, name: &str) -> String {
        let file = File::open(jar).unwrap_or_else(|error| panic!("{}: {error}", jar.display()));
        let mut archive =
            ZipArchive::new(file).unwrap_or_else(|error| panic!("{}: {error}", jar.display()));
        let member = archive
            .by_name(name)
            .unwrap_or_else(|error| panic!("{} lacks {name}: {error}", jar.display()));
        io::read_to_string(member)
            .unwrap_or_else(|error| panic!("{}: {name}: {error}", jar.display()))
    }

    fn attribute(element: &BytesStart<'_>, key: &str) -> Option<String> {
        element.attributes().find_map(|result| {
            let attr = result.unwrap_or_else(|error| panic!("bad attribute: {error}"));
            (attr.key.as_ref() == key.as_bytes()).then(|| {
                attr.normalized_value(XmlVersion::Implicit1_0)
                    .unwrap_or_else(|error| panic!("bad {key} value: {error}"))
                    .into_owned()
            })
        })
    }

    /// The `<rule>` elements that sit directly under `<ruleset>`, as `(attribute, deprecated)`.
    fn ruleset_rules(xml: &str, key: &str) -> Vec<(String, bool)> {
        let mut reader = Reader::from_str(xml);
        let (mut depth, mut rules) = (0usize, Vec::new());
        loop {
            let event = reader
                .read_event()
                .unwrap_or_else(|error| panic!("bad XML: {error}"));
            let (found, opens) = match event {
                Event::Start(start) => (Some(start), true),
                Event::Empty(start) => (Some(start), false),
                Event::End(_) => {
                    depth = depth.saturating_sub(1);
                    (None, false)
                }
                Event::Eof => return rules,
                Event::Text(_)
                | Event::CData(_)
                | Event::Comment(_)
                | Event::Decl(_)
                | Event::PI(_)
                | Event::DocType(_)
                | Event::GeneralRef(_) => (None, false),
            };
            if let Some(element) = found {
                if depth == 1 && element.name().as_ref() == b"rule" {
                    let value = attribute(&element, key)
                        .unwrap_or_else(|| panic!("<rule> without a {key} attribute"));
                    let deprecated = attribute(element, "deprecated").as_deref() == Some("true");
                    rules.push((value, deprecated));
                }
                if opens {
                    depth = depth.saturating_add(1);
                }
            }
        }
    }

    fn pmd_jar() -> PathBuf {
        env_files("PMD_JARS")
            .into_iter()
            .find(|jar| {
                jar.file_name()
                    .and_then(|name| name.to_str())
                    .is_some_and(|name| name.starts_with("pmd-java-"))
            })
            .expect("the PMD distribution has pmd-java")
    }

    fn pmd_config(file: &str) -> Vec<String> {
        ruleset_rules(&config(file), "ref")
            .into_iter()
            .map(|(reference, _)| {
                reference
                    .strip_prefix("category/java/")
                    .and_then(|rest| rest.split_once(".xml/"))
                    .map_or_else(
                        || panic!("{file}: unexpected rule reference {reference}"),
                        |(category, rule)| format!("{category}/{rule}"),
                    )
            })
            .collect()
    }

    fn unique(rules: Vec<String>, what: &str) -> Set {
        let count = rules.len();
        let set: Set = rules.into_iter().collect();
        assert_eq!(set.len(), count, "{what} lists a rule twice");
        set
    }

    fn diff(left: &Set, right: &Set) -> Vec<String> {
        left.difference(right).cloned().collect()
    }

    fn pmd_all_rules() -> Set {
        let jar = pmd_jar();
        let mut all = Set::new();
        for category in [
            "bestpractices",
            "codestyle",
            "design",
            "documentation",
            "errorprone",
            "multithreading",
            "performance",
            "security",
        ] {
            let xml = jar_entry(&jar, &format!("category/java/{category}.xml"));
            all.extend(
                ruleset_rules(&xml, "name")
                    .into_iter()
                    .filter_map(|(name, deprecated)| {
                        (!deprecated).then(|| format!("{category}/{name}"))
                    }),
            );
        }
        all
    }

    #[test]
    fn pmd_config_is_every_rule_of_the_pinned_pmd_minus_the_documented_exclusions() {
        let all = pmd_all_rules();
        assert!(all.len() > 250, "read only {} PMD rules", all.len());
        let excluded = PMD_EXCLUDED
            .iter()
            .map(|entry| entry.0.to_owned())
            .collect();
        let shipped = unique(pmd_config("pmd/config.xml"), "PMD config");
        assert_eq!(
            diff(&excluded, &all),
            Vec::<String>::new(),
            "excluded rules PMD lacks"
        );
        assert_eq!(
            diff(&all, &shipped),
            diff(&excluded, &Set::new()),
            "the config misses rules"
        );
        assert_eq!(
            diff(&shipped, &all),
            Vec::<String>::new(),
            "the config lists unknown rules"
        );
    }

    /// `ruleset/Rule` for every rule that a detekt config maps, with whether it is active.
    fn detekt_rules(text: &str, what: &str) -> Vec<(String, bool)> {
        let document: yaml_serde::Value =
            yaml_serde::from_str(text).unwrap_or_else(|error| panic!("{what}: {error}"));
        let mut rules = Vec::new();
        for (ruleset_key, body) in document.as_mapping().expect("detekt config is a mapping") {
            let ruleset = ruleset_key.as_str().expect("ruleset names are strings");
            if [
                "build",
                "config",
                "processors",
                "console-reports",
                "output-reports",
            ]
            .contains(&ruleset)
            {
                continue;
            }
            for (rule_key, settings) in body.as_mapping().into_iter().flatten() {
                let Some(active) = settings.get("active") else {
                    continue;
                };
                let rule = rule_key.as_str().expect("rule names are strings");
                rules.push((format!("{ruleset}/{rule}"), active.as_bool() == Some(true)));
            }
        }
        rules
    }

    fn active(rules: &[(String, bool)]) -> Set {
        rules
            .iter()
            .filter(|rule| rule.1)
            .map(|rule| rule.0.clone())
            .collect()
    }

    fn detekt_config(file: &str) -> Vec<(String, bool)> {
        detekt_rules(&config(file), file)
    }

    #[test]
    fn detekt_config_is_every_rule_of_the_pinned_detekt_minus_the_documented_exclusions() {
        let default = detekt_rules(
            &jar_entry(&env_file("DETEKT_JAR"), "default-detekt-config.yml"),
            "default detekt config",
        );
        let all: Set = default.iter().map(|rule| rule.0.clone()).collect();
        assert!(all.len() > 200, "read only {} detekt rules", all.len());
        let shipped = detekt_config("detekt/config.yml");
        assert_eq!(
            unique(
                shipped.iter().map(|rule| rule.0.clone()).collect(),
                "detekt config"
            ),
            all,
            "the detekt config does not configure exactly the pinned rules"
        );
        let excluded: Set = DETEKT_EXCLUDED
            .iter()
            .map(|entry| entry.0.to_owned())
            .collect();
        assert_eq!(diff(&all, &active(&shipped)), diff(&excluded, &Set::new()));
        assert!(config("detekt/config.yml").contains("warningsAsErrors: true"));
    }

    fn lines(file: &str) -> Vec<String> {
        config(file)
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .map(str::to_owned)
            .collect()
    }

    fn jar_names(jar: &Path) -> Vec<String> {
        let file = File::open(jar).unwrap_or_else(|error| panic!("{}: {error}", jar.display()));
        let mut archive =
            ZipArchive::new(file).unwrap_or_else(|error| panic!("{}: {error}", jar.display()));
        (0..archive.len())
            .map(|index| {
                archive
                    .by_index_raw(index)
                    .unwrap_or_else(|error| panic!("{}: {error}", jar.display()))
                    .name()
                    .unwrap_or_else(|error| panic!("{}: {error}", jar.display()))
                    .into_owned()
            })
            .collect()
    }

    fn grouped(groups: &[(&str, &[&str])]) -> Set {
        groups
            .iter()
            .flat_map(|group| group.1.iter().map(|name| (*name).to_owned()))
            .collect()
    }

    /// The big-endian `u16` of a class file at `at`.
    fn be16(class: &[u8], at: usize) -> usize {
        let high = usize::from(class[at]);
        let low = usize::from(class[at.saturating_add(1)]);
        high.saturating_mul(256).saturating_add(low)
    }

    /// The super class and interfaces a class file names.
    fn class_parents(class: &[u8]) -> Vec<String> {
        let count = be16(class, 8);
        let mut utf8 = BTreeMap::new();
        let mut classes = BTreeMap::new();
        let mut at = 10usize;
        let mut index = 1usize;
        while index < count {
            let tag = class[at];
            let step: usize = match tag {
                1 => {
                    let len = be16(class, at.saturating_add(1));
                    let start = at.saturating_add(3);
                    let _previous = utf8.insert(
                        index,
                        String::from_utf8_lossy(&class[start..start.saturating_add(len)])
                            .into_owned(),
                    );
                    len.saturating_add(3)
                }
                7 => {
                    let _previous = classes.insert(index, be16(class, at.saturating_add(1)));
                    3
                }
                8 | 16 | 19 | 20 => 3,
                15 => 4,
                3 | 4 | 9 | 10 | 11 | 12 | 17 | 18 => 5,
                5 | 6 => {
                    index = index.saturating_add(1);
                    9
                }
                other => panic!("unknown constant pool tag {other}"),
            };
            at = at.saturating_add(step);
            index = index.saturating_add(1);
        }
        let name = |entry: usize| classes.get(&entry).and_then(|n| utf8.get(n)).cloned();
        let interfaces = be16(class, at.saturating_add(6));
        once(name(be16(class, at.saturating_add(4))))
            .chain((0..interfaces).map(|n| {
                name(be16(
                    class,
                    at.saturating_add(8).saturating_add(n.saturating_mul(2)),
                ))
            }))
            .flatten()
            .collect()
    }

    /// The warts of a plugin jar (Scala 2.13 addresses a nested wart as `Outer.Inner`, Scala 3 as `Outer$Inner`): every `warts/<Name>$.class` module that is a `WartTraverser`.
    fn wart_names(jar_env: &str) -> Set {
        let path = env_file(jar_env);
        let file = File::open(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
        let mut archive =
            ZipArchive::new(file).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
        let mut read = |entry: &str| -> Option<Vec<u8>> {
            let mut member = archive.by_name(entry).ok()?;
            let mut bytes = Vec::new();
            member.read_to_end(&mut bytes).ok().map(|_len| bytes)
        };
        let mut is_wart = |class: &str| -> bool {
            let mut pending = vec![class.to_owned()];
            let mut seen = Set::new();
            while let Some(next) = pending.pop() {
                if next == "org/wartremover/WartTraverser" {
                    return true;
                }
                if let Some(bytes) = seen
                    .insert(next.clone())
                    .then(|| read(&format!("{next}.class")))
                    .flatten()
                {
                    pending.extend(class_parents(&bytes));
                }
            }
            false
        };
        jar_names(&path)
            .iter()
            .filter_map(|name| {
                let wart = name
                    .strip_prefix("org/wartremover/warts/")?
                    .strip_suffix("$.class")?;
                let class = name.strip_suffix(".class")?;
                (!wart.contains('/') && !wart.contains("$anon") && is_wart(class))
                    .then(|| wart.to_owned())
            })
            .collect()
    }

    #[test]
    fn wartremover_config_is_the_curated_set_of_each_pinned_plugin() {
        let excluded = grouped(WART_EXCLUDED);
        let common = unique(lines("wartremover/config.txt"), "common warts");
        for (extras, jar) in [
            ("wartremover/scala2.txt", "WARTREMOVER_2_13_JAR"),
            ("wartremover/scala3.txt", "WARTREMOVER_3_JAR"),
        ] {
            let all: Set = wart_names(jar)
                .into_iter()
                .map(|name| {
                    if jar == "WARTREMOVER_2_13_JAR" {
                        name.replace('$', ".")
                    } else {
                        name
                    }
                })
                .collect();
            assert!(all.len() > 50, "read only {} warts", all.len());
            let own = unique(lines(extras), extras);
            assert_eq!(
                common.intersection(&own).collect::<Vec<_>>(),
                Vec::<&String>::new(),
                "{extras} repeats a common wart"
            );
            let shipped: Set = common.union(&own).cloned().collect();
            assert_eq!(
                diff(&excluded, &all),
                Vec::<String>::new(),
                "{jar}: excluded warts it lacks"
            );
            assert_eq!(
                diff(&shipped, &all),
                Vec::<String>::new(),
                "{jar}: the config lists unknown warts"
            );
            assert_eq!(
                diff(&all, &shipped),
                diff(&excluded, &Set::new()),
                "{jar}: the config misses a wart that is not excluded"
            );
        }
    }
}
