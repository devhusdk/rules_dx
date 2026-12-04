//! Reads the real JVM tier files and the pinned tools' own rule lists, and compares exact rule sets.
//!
//! Strict is "every rule of the pinned tool minus the documented exclusions", so a tool upgrade
//! that adds a rule fails here until the rule is either picked up or excluded with a reason.
use std::collections::BTreeSet;
use std::io::Read;

use dx_testing::{env_file, env_files, resolve_runfiles};
use quick_xml::events::{BytesStart, Event};
use quick_xml::{Reader, XmlVersion};

type Set = BTreeSet<String>;

/// PMD rules strict leaves out: incorrect next to another strict check, or against Java idiom.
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

/// detekt rules strict leaves off.
const DETEKT_EXCLUDED: &[(&str, &str)] = &[(
    "comments/AbsentOrWrongFileLicense",
    "needs a license template the repo does not have",
)];

/// Warts strict leaves off, grouped by reason; the others are listed in the strict files.
const WART_EXCLUDED: &[(&str, &[&str])] = &[
    ("a group whose members strict lists one by one", &["Unsafe"]),
    (
        "bans every == and has no alternative without a typeclass library",
        &["Equals"],
    ),
    (
        "bans every non-tail recursive walk of a tree, with no simple alternative",
        &["Recursion"],
    ),
];

fn tier(path: &str) -> String {
    let file = resolve_runfiles(&format!("_main/core/quality/tiers/{path}"));
    std::fs::read_to_string(&file).unwrap_or_else(|error| panic!("{path}: {error}"))
}

fn jar_entry(jar: &std::path::Path, name: &str) -> String {
    let file = std::fs::File::open(jar).unwrap_or_else(|error| panic!("{jar:?}: {error}"));
    let mut archive = zip::ZipArchive::new(file).unwrap_or_else(|error| panic!("{jar:?}: {error}"));
    let mut text = String::new();
    archive
        .by_name(name)
        .unwrap_or_else(|error| panic!("{jar:?} lacks {name}: {error}"))
        .read_to_string(&mut text)
        .unwrap_or_else(|error| panic!("{jar:?}: {name}: {error}"));
    text
}

fn attribute(element: &BytesStart<'_>, key: &str) -> Option<String> {
    element.attributes().find_map(|attr| {
        let attr = attr.unwrap_or_else(|error| panic!("bad attribute: {error}"));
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
    let (mut depth, mut rules) = (0_usize, Vec::new());
    loop {
        let event = reader
            .read_event()
            .unwrap_or_else(|error| panic!("bad XML: {error}"));
        let (element, opens) = match &event {
            Event::Start(element) => (Some(element), true),
            Event::Empty(element) => (Some(element), false),
            Event::End(_) => {
                depth -= 1;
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
        if let Some(element) = element {
            if depth == 1 && element.name().as_ref() == b"rule" {
                let value = attribute(element, key)
                    .unwrap_or_else(|| panic!("<rule> without a {key} attribute"));
                let deprecated = attribute(element, "deprecated").as_deref() == Some("true");
                rules.push((value, deprecated));
            }
            if opens {
                depth += 1;
            }
        }
    }
}

fn pmd_jar() -> std::path::PathBuf {
    env_files("PMD_JARS")
        .into_iter()
        .find(|jar| {
            jar.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.starts_with("pmd-java-"))
        })
        .expect("the PMD distribution has pmd-java")
}

fn pmd_rule_names(xml: &str, what: &str) -> Vec<String> {
    ruleset_rules(xml, "ref")
        .into_iter()
        .map(|(reference, _)| {
            reference
                .strip_prefix("category/java/")
                .and_then(|rest| rest.split_once(".xml/"))
                .map(|(category, rule)| format!("{category}/{rule}"))
                .unwrap_or_else(|| panic!("{what}: unexpected rule reference {reference}"))
        })
        .collect()
}

fn pmd_tier(file: &str) -> Vec<String> {
    pmd_rule_names(&tier(file), file)
}

fn unique(rules: Vec<String>, what: &str) -> Set {
    let count = rules.len();
    let set: Set = rules.into_iter().collect();
    assert_eq!(set.len(), count, "{what} lists a rule twice");
    set
}

fn strings(list: &[&str]) -> Set {
    list.iter().map(|rule| (*rule).to_owned()).collect()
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
        for (name, deprecated) in ruleset_rules(&xml, "name") {
            if !deprecated {
                all.insert(format!("{category}/{name}"));
            }
        }
    }
    all
}

#[test]
fn pmd_strict_is_every_rule_of_the_pinned_pmd_minus_the_documented_exclusions() {
    let all = pmd_all_rules();
    assert!(all.len() > 250, "read only {} PMD rules", all.len());
    let excluded = PMD_EXCLUDED
        .iter()
        .map(|(rule, _)| (*rule).to_owned())
        .collect();
    let strict = unique(pmd_tier("pmd/strict.xml"), "strict PMD");
    assert_eq!(
        diff(&excluded, &all),
        Vec::<String>::new(),
        "excluded rules PMD lacks"
    );
    assert_eq!(
        diff(&all, &strict),
        diff(&excluded, &Set::new()),
        "strict misses rules"
    );
    assert_eq!(
        diff(&strict, &all),
        Vec::<String>::new(),
        "strict lists unknown rules"
    );
}

#[test]
fn pmd_standard_is_the_pinned_pmds_own_quickstart_ruleset() {
    let references = ruleset_rules(&tier("pmd/standard.xml"), "ref");
    assert_eq!(
        references,
        [("rulesets/java/quickstart.xml".to_owned(), false)],
        "standard adds or drops nothing next to the quickstart ruleset"
    );
}

#[test]
fn pmd_strict_keeps_every_rule_of_the_pinned_pmds_quickstart_ruleset() {
    let quickstart = unique(
        pmd_rule_names(
            &jar_entry(&pmd_jar(), "rulesets/java/quickstart.xml"),
            "quickstart",
        ),
        "quickstart PMD",
    );
    assert!(!quickstart.is_empty(), "read no quickstart rules");
    let strict = unique(pmd_tier("pmd/strict.xml"), "strict PMD");
    assert_eq!(
        diff(&quickstart, &strict),
        Vec::<String>::new(),
        "strict drops a quickstart rule"
    );
}

/// `ruleset/Rule` for every rule that a detekt config maps, with whether it is active.
fn detekt_rules(text: &str, what: &str) -> Vec<(String, bool)> {
    let document: yaml_serde::Value =
        yaml_serde::from_str(text).unwrap_or_else(|error| panic!("{what}: {error}"));
    let mut rules = Vec::new();
    for (ruleset, body) in document.as_mapping().expect("detekt config is a mapping") {
        let ruleset = ruleset.as_str().expect("ruleset names are strings");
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
        for (rule, settings) in body.as_mapping().into_iter().flatten() {
            let Some(active) = settings.get("active") else {
                continue;
            };
            let rule = rule.as_str().expect("rule names are strings");
            rules.push((format!("{ruleset}/{rule}"), active.as_bool() == Some(true)));
        }
    }
    rules
}

fn active(rules: &[(String, bool)]) -> Set {
    rules
        .iter()
        .filter(|(_, on)| *on)
        .map(|(rule, _)| rule.clone())
        .collect()
}

fn detekt_tier(file: &str) -> Vec<(String, bool)> {
    detekt_rules(&tier(file), file)
}

#[test]
fn detekt_strict_is_every_rule_of_the_pinned_detekt_minus_the_documented_exclusions() {
    let default = detekt_rules(
        &jar_entry(&env_file("DETEKT_JAR"), "default-detekt-config.yml"),
        "default detekt config",
    );
    let all: Set = default.iter().map(|(rule, _)| rule.clone()).collect();
    assert!(all.len() > 200, "read only {} detekt rules", all.len());
    let strict = detekt_tier("detekt/strict.yml");
    assert_eq!(
        unique(
            strict.iter().map(|(rule, _)| rule.clone()).collect(),
            "strict detekt"
        ),
        all,
        "strict detekt does not configure exactly the pinned rules"
    );
    let excluded: Set = DETEKT_EXCLUDED
        .iter()
        .map(|(rule, _)| (*rule).to_owned())
        .collect();
    assert_eq!(diff(&all, &active(&strict)), diff(&excluded, &Set::new()));
    assert!(tier("detekt/strict.yml").contains("warningsAsErrors: true"));
}

#[test]
fn detekt_standard_activates_exactly_the_rules_detekt_activates_by_default() {
    let default = detekt_rules(
        &jar_entry(&env_file("DETEKT_JAR"), "default-detekt-config.yml"),
        "default detekt config",
    );
    let standard = detekt_tier("detekt/standard.yml");
    assert_eq!(active(&standard), active(&default));
    let names =
        |rules: &[(String, bool)]| -> Set { rules.iter().map(|(rule, _)| rule.clone()).collect() };
    assert_eq!(names(&standard), names(&default));
}

#[test]
fn detekt_strict_keeps_every_rule_detekt_activates_by_default() {
    let standard = detekt_tier("detekt/standard.yml");
    let strict = detekt_tier("detekt/strict.yml");
    assert_eq!(
        diff(&active(&standard), &active(&strict)),
        Vec::<String>::new()
    );
}

/// The rules and `Key.option = value` settings of a scalafix `.conf`, read line by line.
fn scalafix(file: &str) -> (Set, Set) {
    let (mut rules, mut settings, mut inside) = (Set::new(), Set::new(), false);
    for line in tier(file)
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
    {
        match line {
            "rules = [" => inside = true,
            "]" => inside = false,
            _ if inside => {
                rules.insert(line.to_owned());
            }
            _ => {
                settings.insert(line.to_owned());
            }
        }
    }
    (rules, settings)
}

#[test]
fn scalafix_strict_adds_syntax_bans_standard_leaves_out() {
    let ((standard_rules, standard), (strict_rules, strict)) = (
        scalafix("scalafix/standard.conf"),
        scalafix("scalafix/strict.conf"),
    );
    assert_eq!(
        standard_rules,
        strings(&[
            "RemoveUnused",
            "DisableSyntax",
            "LeakingImplicitClassVal",
            "NoValInForComprehension",
            "NoAutoTupling",
        ])
    );
    assert_eq!(
        diff(&strict_rules, &standard_rules),
        [
            "ExplicitResultTypes",
            "OrganizeImports",
            "ProcedureSyntax",
            "RedundantSyntax"
        ]
    );
    assert_eq!(diff(&standard_rules, &strict_rules), Vec::<String>::new());
    assert_eq!(
        standard,
        strings(&[
            "DisableSyntax.noFinalize = true",
            "DisableSyntax.noReturns = true",
            "DisableSyntax.noValInAbstract = true",
        ])
    );
    let options = [
        "noAsInstanceOf",
        "noContravariantTypes",
        "noCovariantTypes",
        "noDefaultArgs",
        "noFinalVal",
        "noImplicitConversion",
        "noImplicitObject",
        "noIsInstanceOf",
        "noNulls",
        "noSemicolons",
        "noTabs",
        "noThrows",
        "noUniversalEquality",
        "noValPatterns",
        "noVars",
        "noWhileLoops",
        "noXml",
    ];
    let mut added: Set = options
        .iter()
        .map(|option| format!("DisableSyntax.{option} = true"))
        .collect();
    added.insert("OrganizeImports.removeUnused = false".to_owned());
    assert_eq!(
        diff(&strict, &standard),
        added.into_iter().collect::<Vec<_>>()
    );
    assert_eq!(diff(&standard, &strict), Vec::<String>::new());
}

fn lines(file: &str) -> Vec<String> {
    tier(file)
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(str::to_owned)
        .collect()
}

fn jar_names(jar: &std::path::Path) -> Vec<String> {
    let file = std::fs::File::open(jar).unwrap_or_else(|error| panic!("{jar:?}: {error}"));
    let mut archive = zip::ZipArchive::new(file).unwrap_or_else(|error| panic!("{jar:?}: {error}"));
    (0..archive.len())
        .map(|index| {
            archive
                .by_index_raw(index)
                .unwrap_or_else(|error| panic!("{jar:?}: {error}"))
                .name()
                .unwrap_or_else(|error| panic!("{jar:?}: {error}"))
                .into_owned()
        })
        .collect()
}

fn grouped(groups: &[(&str, &[&str])]) -> Set {
    groups
        .iter()
        .flat_map(|(_, names)| names.iter().map(|name| (*name).to_owned()))
        .collect()
}

#[test]
fn error_prone_standard_passes_no_flags_so_the_tool_default_applies() {
    assert_eq!(lines("errorprone/standard.flags"), Vec::<String>::new());
}

/// The super class and interfaces a class file names.
fn class_parents(class: &[u8]) -> Vec<String> {
    let u16_at = |at: usize| usize::from(u16::from_be_bytes([class[at], class[at + 1]]));
    let count = u16_at(8);
    let mut utf8 = std::collections::BTreeMap::new();
    let mut classes = std::collections::BTreeMap::new();
    let mut at = 10;
    let mut index = 1;
    while index < count {
        let tag = class[at];
        at += match tag {
            1 => {
                let len = u16_at(at + 1);
                utf8.insert(
                    index,
                    String::from_utf8_lossy(&class[at + 3..at + 3 + len]).into_owned(),
                );
                3 + len
            }
            7 => {
                classes.insert(index, u16_at(at + 1));
                3
            }
            8 | 16 | 19 | 20 => 3,
            15 => 4,
            3 | 4 | 9 | 10 | 11 | 12 | 17 | 18 => 5,
            5 | 6 => {
                index += 1;
                9
            }
            other => panic!("unknown constant pool tag {other}"),
        };
        index += 1;
    }
    let name = |entry: usize| classes.get(&entry).and_then(|n| utf8.get(n)).cloned();
    let interfaces = u16_at(at + 6);
    std::iter::once(name(u16_at(at + 4)))
        .chain((0..interfaces).map(|n| name(u16_at(at + 8 + 2 * n))))
        .flatten()
        .collect()
}

/// The warts of a plugin jar (Scala 2.13 addresses a nested wart as `Outer.Inner`, Scala 3 as `Outer$Inner`): every `warts/<Name>$.class` module that is a `WartTraverser`.
fn wart_names(jar_env: &str) -> Set {
    let path = env_file(jar_env);
    let file = std::fs::File::open(&path).unwrap_or_else(|error| panic!("{path:?}: {error}"));
    let mut archive =
        zip::ZipArchive::new(file).unwrap_or_else(|error| panic!("{path:?}: {error}"));
    let mut read = |entry: &str| -> Option<Vec<u8>> {
        let mut member = archive.by_name(entry).ok()?;
        let mut bytes = Vec::new();
        std::io::Read::read_to_end(&mut member, &mut bytes).ok()?;
        Some(bytes)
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
            (!wart.contains('/') && !wart.contains("$anon") && is_wart(&name[..name.len() - 6]))
                .then(|| wart.to_owned())
        })
        .collect()
}

#[test]
fn wartremover_strict_is_the_curated_set_of_each_pinned_plugin() {
    let excluded = grouped(WART_EXCLUDED);
    let common = unique(lines("wartremover/strict.txt"), "common warts");
    for (extras, jar) in [
        ("wartremover/strict_scala2.txt", "WARTREMOVER_2_13_JAR"),
        ("wartremover/strict_scala3.txt", "WARTREMOVER_3_JAR"),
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
        let strict: Set = common.union(&own).cloned().collect();
        assert_eq!(
            diff(&excluded, &all),
            Vec::<String>::new(),
            "{jar}: excluded warts it lacks"
        );
        assert_eq!(
            diff(&strict, &all),
            Vec::<String>::new(),
            "{jar}: strict lists unknown warts"
        );
        assert_eq!(
            diff(&all, &strict),
            diff(&excluded, &Set::new()),
            "{jar}: strict misses a wart that is not excluded"
        );
    }
}

#[test]
fn wartremover_standard_enables_no_warts_like_the_plugin_default() {
    assert_eq!(lines("wartremover/standard.txt"), Vec::<String>::new());
}
