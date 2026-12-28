use std::collections::BTreeSet;
use std::io::Read as _;

use dx_testing::{env_file, resolve_runfiles};
use quick_xml::events::{BytesStart, Event};
use quick_xml::{Reader, XmlVersion};

const PMD_CATEGORIES: &[&str] = &[
    "bestpractices",
    "codestyle",
    "design",
    "documentation",
    "errorprone",
    "multithreading",
    "performance",
    "security",
];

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
    (
        "bestpractices/LiteralsFirstInComparisons",
        "contradicts Error Prone YodaCondition",
    ),
    (
        "bestpractices/LooseCoupling",
        "contradicts Error Prone PreferredInterfaceType and ImmutableMemberCollection",
    ),
    (
        "bestpractices/SystemPrintln",
        "duplicates Error Prone SystemOut",
    ),
    (
        "performance/AvoidFileStream",
        "the finalizer cost it guards against is gone since JDK 10",
    ),
    ("multithreading/DoNotUseThreads", "targets J2EE containers"),
    ("codestyle/LocalHomeNamingConvention", "targets EJB"),
    (
        "codestyle/LocalInterfaceSessionNamingConvention",
        "targets EJB",
    ),
    ("codestyle/MDBAndSessionBeanNamingConvention", "targets EJB"),
    ("codestyle/RemoteInterfaceNamingConvention", "targets EJB"),
    (
        "codestyle/RemoteSessionInterfaceNamingConvention",
        "targets EJB",
    ),
    (
        "codestyle/ModifierOrder",
        "style that google-java-format covers",
    ),
    (
        "codestyle/UnnecessaryImport",
        "style that google-java-format covers",
    ),
    (
        "documentation/CommentSize",
        "style that google-java-format covers",
    ),
    (
        "codestyle/CallSuperInConstructor",
        "style that google-java-format or taste covers",
    ),
    (
        "codestyle/CommentDefaultAccessModifier",
        "style that google-java-format or taste covers",
    ),
    (
        "codestyle/ConfusingTernary",
        "style that google-java-format or taste covers",
    ),
    (
        "codestyle/FieldDeclarationsShouldBeAtStartOfClass",
        "style that google-java-format or taste covers",
    ),
    (
        "codestyle/LocalVariableCouldBeFinal",
        "style that google-java-format or taste covers",
    ),
    (
        "codestyle/MethodArgumentCouldBeFinal",
        "style that google-java-format or taste covers",
    ),
    (
        "codestyle/LongVariable",
        "style that google-java-format or taste covers",
    ),
    (
        "codestyle/ShortClassName",
        "style that google-java-format or taste covers",
    ),
    (
        "codestyle/ShortMethodName",
        "style that google-java-format or taste covers",
    ),
    (
        "codestyle/ShortVariable",
        "style that google-java-format or taste covers",
    ),
    (
        "codestyle/TooManyStaticImports",
        "style that google-java-format or taste covers",
    ),
    (
        "codestyle/UseExplicitTypes",
        "style that google-java-format or taste covers",
    ),
    (
        "codestyle/UselessParentheses",
        "style that google-java-format or taste covers",
    ),
    (
        "codestyle/UseUnderscoresInNumericLiterals",
        "style that google-java-format or taste covers",
    ),
    (
        "codestyle/VariableCanBeInlined",
        "style that google-java-format or taste covers",
    ),
    (
        "design/LawOfDemeter",
        "style that google-java-format or taste covers",
    ),
    (
        "bestpractices/UnitTestContainsTooManyAsserts",
        "splits one behavior across tests to keep one assert each",
    ),
    (
        "errorprone/TestClassWithoutTestCases",
        "flags main-based tests that java_test runs with use_testrunner = False",
    ),
];

const DETEKT_EXCLUDED: &[(&str, &str)] = &[(
    "comments/AbsentOrWrongFileLicense",
    "needs a license template the repo does not have",
)];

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

type Set = BTreeSet<String>;

fn config(path: &str) -> String {
    let file = resolve_runfiles(&format!("_main/core/quality/configs/{path}"));
    std::fs::read_to_string(&file).unwrap_or_else(|error| panic!("{path}: {error}"))
}

fn jar_entry(jar: &std::path::Path, name: &str) -> String {
    let file =
        std::fs::File::open(jar).unwrap_or_else(|error| panic!("\"{}\": {error}", jar.display()));
    let mut archive =
        zip::ZipArchive::new(file).unwrap_or_else(|error| panic!("\"{}\": {error}", jar.display()));
    let mut text = String::new();
    let _read = archive
        .by_name(name)
        .unwrap_or_else(|error| panic!("\"{}\" lacks {name}: {error}", jar.display()))
        .read_to_string(&mut text)
        .unwrap_or_else(|error| panic!("\"{}\": {name}: {error}", jar.display()));
    text
}

fn attribute(element: &BytesStart<'_>, key: &str) -> Option<String> {
    element.attributes().find_map(|candidate| {
        let attr = candidate.unwrap_or_else(|error| panic!("bad attribute: {error}"));
        (attr.key.as_ref() == key.as_bytes()).then(|| {
            attr.normalized_value(XmlVersion::Implicit1_0)
                .unwrap_or_else(|error| panic!("bad {key} value: {error}"))
                .into_owned()
        })
    })
}

fn ruleset_rules(xml: &str, key: &str) -> Vec<(String, bool)> {
    let mut reader = Reader::from_str(xml);
    let (mut depth, mut rules) = (0usize, Vec::new());
    loop {
        let event = reader
            .read_event()
            .unwrap_or_else(|error| panic!("bad XML: {error}"));
        let (element, opens) = match &event {
            Event::Start(element) => (Some(element), true),
            Event::Empty(element) => (Some(element), false),
            &Event::End(_) => {
                depth -= 1;
                (None, false)
            }
            &Event::Eof => return rules,
            &(Event::Text(_)
            | Event::CData(_)
            | Event::Comment(_)
            | Event::Decl(_)
            | Event::PI(_)
            | Event::DocType(_)
            | Event::GeneralRef(_)) => (None, false),
        };
        if let Some(opened) = element {
            if depth == 1 && opened.name().as_ref() == b"rule" {
                let value = attribute(opened, key)
                    .unwrap_or_else(|| panic!("<rule> without a {key} attribute"));
                let deprecated = attribute(opened, "deprecated").as_deref() == Some("true");
                rules.push((value, deprecated));
            }
            if opens {
                depth += 1;
            }
        }
    }
}

fn pmd_excludes(file: &str) -> Vec<String> {
    let text = config(file);
    let mut reader = Reader::from_str(&text);
    let (mut category, mut categories, mut excludes) = (String::new(), Set::new(), Vec::new());
    loop {
        match reader
            .read_event()
            .unwrap_or_else(|error| panic!("{file}: bad XML: {error}"))
        {
            Event::Start(element) | Event::Empty(element) => {
                if element.name().as_ref() == b"rule" {
                    let reference = attribute(&element, "ref")
                        .unwrap_or_else(|| panic!("{file}: <rule> without a ref"));
                    reference
                        .strip_prefix("category/java/")
                        .and_then(|rest| rest.strip_suffix(".xml"))
                        .unwrap_or_else(|| panic!("{file}: {reference} is not a whole category"))
                        .clone_into(&mut category);
                    assert!(
                        categories.insert(category.clone()),
                        "{file} lists {category} twice"
                    );
                } else if element.name().as_ref() == b"exclude" {
                    let name = attribute(&element, "name")
                        .unwrap_or_else(|| panic!("{file}: <exclude> without a name"));
                    excludes.push(format!("{category}/{name}"));
                }
            }
            Event::Eof => break,
            _ => {}
        }
    }
    assert_eq!(
        categories,
        PMD_CATEGORIES.iter().map(|&name| name.to_owned()).collect(),
        "{file} does not reference every category"
    );
    excludes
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
    let jar = env_file("PMD_JAR");
    let mut all = Set::new();
    for category in PMD_CATEGORIES {
        let xml = jar_entry(&jar, &format!("category/java/{category}.xml"));
        for (name, deprecated) in ruleset_rules(&xml, "name") {
            if !deprecated {
                let _inserted = all.insert(format!("{category}/{name}"));
            }
        }
    }
    all
}

#[test]
fn the_patched_pmd_core_sources_are_of_the_pinned_pmd() {
    let sources = std::fs::read_to_string(env_file("PMD_CORE_SRC_POM")).expect("read the sources");
    assert_eq!(
        jar_entry(
            &env_file("PMD_CORE_JAR"),
            "META-INF/maven/net.sourceforge.pmd/pmd-core/pom.properties"
        ),
        sources,
        "pin dx_pmd_core_src in java/pins.json to the version in java/private/deps/pmd/gradle/libs.versions.toml"
    );
}

#[test]
fn pmd_config_is_every_rule_of_the_pinned_pmd_minus_the_documented_exclusions() {
    let all = pmd_all_rules();
    assert!(!all.is_empty(), "read no PMD rules");
    let excluded = PMD_EXCLUDED
        .iter()
        .map(|&(rule, _)| rule.to_owned())
        .collect();
    assert_eq!(
        diff(&excluded, &all),
        Vec::<String>::new(),
        "excluded rules PMD lacks"
    );
    let shipped = unique(pmd_excludes("pmd/config.xml"), "PMD config");
    assert_eq!(
        diff(&excluded, &shipped),
        Vec::<String>::new(),
        "the config runs rules that are documented as excluded"
    );
    assert_eq!(
        diff(&shipped, &excluded),
        Vec::<String>::new(),
        "the config excludes rules without a documented reason"
    );
}

fn detekt_rules(text: &str, what: &str) -> Vec<(String, bool)> {
    let document: yaml_serde::Value =
        yaml_serde::from_str(text).unwrap_or_else(|error| panic!("{what}: {error}"));
    let mut rules = Vec::new();
    for (ruleset, body) in document.as_mapping().expect("detekt config is a mapping") {
        let ruleset_name = ruleset.as_str().expect("ruleset names are strings");
        if [
            "build",
            "config",
            "processors",
            "console-reports",
            "output-reports",
        ]
        .contains(&ruleset_name)
        {
            continue;
        }
        for (rule, settings) in body.as_mapping().into_iter().flatten() {
            let Some(active) = settings.get("active") else {
                continue;
            };
            let rule_name = rule.as_str().expect("rule names are strings");
            rules.push((
                format!("{ruleset_name}/{rule_name}"),
                active.as_bool() == Some(true),
            ));
        }
    }
    rules
}

fn active(rules: &[(String, bool)]) -> Set {
    rules
        .iter()
        .filter(|&&(_, on)| on)
        .map(|(rule, _)| rule.clone())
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
    let all: Set = default.iter().map(|(rule, _)| rule.clone()).collect();
    assert!(!all.is_empty(), "read no detekt rules");
    let shipped = detekt_config("detekt/config.yml");
    assert_eq!(
        unique(
            shipped.iter().map(|(rule, _)| rule.clone()).collect(),
            "detekt config"
        ),
        all,
        "the detekt config does not configure exactly the pinned rules"
    );
    let excluded: Set = DETEKT_EXCLUDED
        .iter()
        .map(|&(rule, _)| rule.to_owned())
        .collect();
    assert_eq!(diff(&all, &active(&shipped)), diff(&excluded, &Set::new()));
    assert!(config("detekt/config.yml").contains("warningsAsErrors: true"));
}

#[test]
fn detekt_forbids_suppressing_every_active_rule_and_rule_set() {
    let file = "detekt/config.yml";
    let document: yaml_serde::Value =
        yaml_serde::from_str(&config(file)).unwrap_or_else(|error| panic!("{file}: {error}"));
    let forbidden: Set = document["style"]["ForbiddenSuppress"]["rules"]
        .as_sequence()
        .expect("ForbiddenSuppress lists rules")
        .iter()
        .map(|rule| rule.as_str().expect("rule names are strings").to_owned())
        .collect();
    let mut want: Set = active(&detekt_config(file))
        .iter()
        .flat_map(|rule| rule.split('/').map(str::to_owned))
        .collect();
    let _new: bool = want.insert("all".to_owned());
    assert_eq!(forbidden, want);
}

fn lines(file: &str) -> Vec<String> {
    config(file)
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(str::to_owned)
        .collect()
}

fn jar_names(jar: &std::path::Path) -> Vec<String> {
    let file =
        std::fs::File::open(jar).unwrap_or_else(|error| panic!("\"{}\": {error}", jar.display()));
    let mut archive =
        zip::ZipArchive::new(file).unwrap_or_else(|error| panic!("\"{}\": {error}", jar.display()));
    (0..archive.len())
        .map(|index| {
            archive
                .by_index_raw(index)
                .unwrap_or_else(|error| panic!("\"{}\": {error}", jar.display()))
                .name()
                .unwrap_or_else(|error| panic!("\"{}\": {error}", jar.display()))
                .into_owned()
        })
        .collect()
}

fn grouped(groups: &[(&str, &[&str])]) -> Set {
    groups
        .iter()
        .flat_map(|&(_, names)| names.iter().map(|name| (*name).to_owned()))
        .collect()
}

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
                let _previous = utf8.insert(
                    index,
                    String::from_utf8_lossy(&class[at + 3..at + 3 + len]).into_owned(),
                );
                3 + len
            }
            7 => {
                let _previous = classes.insert(index, u16_at(at + 1));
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
    core::iter::once(name(u16_at(at + 4)))
        .chain((0..interfaces).map(|n| name(u16_at(at + 8 + 2 * n))))
        .flatten()
        .collect()
}

fn wart_names(jar_env: &str) -> Set {
    let path = env_file(jar_env);
    let file = std::fs::File::open(&path)
        .unwrap_or_else(|error| panic!("\"{}\": {error}", path.display()));
    let mut archive = zip::ZipArchive::new(file)
        .unwrap_or_else(|error| panic!("\"{}\": {error}", path.display()));
    let mut read = |entry: &str| -> Option<Vec<u8>> {
        let mut member = archive.by_name(entry).ok()?;
        let mut bytes = Vec::new();
        let _read = member.read_to_end(&mut bytes).ok()?;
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

const WART_EXCLUDED_SCALA2: &[(&str, &[&str])] = &[
    ("fires on the _ of every F[_] that Scala 2 infers", &["Any"]),
    (
        "fires on the default argument call that Scala 2 types as Nothing",
        &["Nothing"],
    ),
];

#[test]
fn wartremover_config_is_the_curated_set_of_each_pinned_plugin() {
    let common = unique(lines("wartremover/config.txt"), "common warts");
    let newer = "wartremover/plugin_3_6.txt";
    for (extras, jar, own_excluded) in [
        (
            vec!["wartremover/scala2.txt", newer],
            "WARTREMOVER_2_13_JAR",
            WART_EXCLUDED_SCALA2,
        ),
        (
            vec!["wartremover/scala3.txt", newer],
            "WARTREMOVER_3_JAR",
            &[],
        ),
        (vec!["wartremover/scala3.txt"], "WARTREMOVER_3_6_JAR", &[]),
    ] {
        let excluded: Set = grouped(WART_EXCLUDED)
            .union(&grouped(own_excluded))
            .cloned()
            .collect();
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
        assert!(!all.is_empty(), "{jar}: read no warts");
        let own = unique(extras.iter().flat_map(|path| lines(path)).collect(), jar);
        assert_eq!(
            common.intersection(&own).collect::<Vec<_>>(),
            Vec::<&String>::new(),
            "{jar}: a list repeats a common wart"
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
