use crate::projects::Project;
use alloc::collections::{BTreeMap, BTreeSet};
use dx_import::{Attribute, AttributeValue, Attributes, Rules};

const COMPILED: [&str; 3] = ["java_binary", "java_library", "java_test"];

const TESTED: [&str; 2] = ["java_test", "kotlin_test"];

const SPLIT_FLAGS: [&str; 5] = [
    "--add-exports",
    "--add-modules",
    "--add-opens",
    "--add-reads",
    "--limit-modules",
];

const ALREADY_SET: [&str; 3] = ["-Werror", "-Xlint:all", "-parameters"];

const KOTLIN_ALREADY_SET: [&str; 2] = ["-Xjsr305=strict", "-java-parameters"];

const LATE_ARGUMENTS: [&str; 2] = ["${argLine}", "@{argLine}"];

const COMPILER_FLAGS: [&str; 3] = ["-deprecation", "-g", "-nowarn"];

const COMPILER_PREFIXES: [&str; 9] = [
    "--add-exports=",
    "--add-modules=",
    "--add-reads=",
    "--limit-modules=",
    "-A",
    "-Xdiags:",
    "-Xdoclint",
    "-Xlint",
    "-g:",
];

const JVM_PREFIXES: [&str; 14] = [
    "--add-exports=",
    "--add-modules=",
    "--add-opens=",
    "--add-reads=",
    "--enable-native-access=",
    "--enable-preview",
    "-D",
    "-XX:",
    "-Xm",
    "-Xshare:",
    "-Xss",
    "-da",
    "-ea",
    "-enableassertions",
];

const PRIVATE_NAMES: [&str; 4] = ["CREDENTIAL", "PASSWORD", "SECRET", "TOKEN"];

const PRIVATE_LENGTH: usize = 6;

pub(crate) fn private_values() -> BTreeSet<String> {
    std::env::vars_os()
        .filter_map(|(_, value)| value.into_string().ok())
        .filter(|value| value.len() >= PRIVATE_LENGTH)
        .collect()
}

pub(crate) fn apply(projects: &mut [Project], private: &BTreeSet<String>) -> Attributes {
    let mut attributes = Attributes::new();
    let mut noted = [const { BTreeSet::new() }; 3];
    for project in projects {
        let folder = project
            .file
            .rsplit_once('/')
            .map_or("", |(folder, _)| folder)
            .to_owned();
        let wanted = attributes.entry(folder).or_default();
        let (javacopts, options) = compiler(&project.options, private);
        let (jvm_flags, env, test_options) = tested(project, private);
        if !javacopts.is_empty() {
            wanted.push(below(
                "javacopts",
                &COMPILED,
                AttributeValue::Names(javacopts),
            ));
        }
        if !jvm_flags.is_empty() {
            wanted.push(below(
                "jvm_flags",
                &TESTED,
                AttributeValue::Names(jvm_flags),
            ));
        }
        if !env.is_empty() {
            wanted.push(below("env", &TESTED, AttributeValue::Dict(env)));
        }
        let kotlin = project
            .kotlin_options
            .drain(..)
            .filter(|option| !KOTLIN_ALREADY_SET.contains(&option.as_str()))
            .collect();
        let [seen_options, seen_kotlin, seen_tests] = &mut noted;
        project.options = first_seen(options, seen_options);
        project.kotlin_options = first_seen(kotlin, seen_kotlin);
        project.test_options = first_seen(test_options, seen_tests);
    }
    attributes
}

fn below(name: &str, kinds: &[&str], value: AttributeValue) -> Attribute {
    Attribute {
        name: name.to_owned(),
        on: Rules::Below(kinds.iter().map(|&kind| kind.to_owned()).collect()),
        value,
        is_file: false,
    }
}

fn first_seen(names: Vec<String>, seen: &mut BTreeSet<String>) -> Vec<String> {
    names
        .into_iter()
        .filter(|name| seen.insert(name.clone()))
        .collect()
}

fn joined(args: &[String]) -> Vec<String> {
    let mut found = Vec::new();
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        match args
            .clone()
            .next()
            .filter(|_| SPLIT_FLAGS.contains(&arg.as_str()))
        {
            Some(value) => {
                found.push(format!("{arg}={value}"));
                let _value = args.next();
            }
            None => found.push(arg.clone()),
        }
    }
    found
}

fn compiler(options: &[String], private: &BTreeSet<String>) -> (Vec<String>, Vec<String>) {
    let mut seen = BTreeSet::new();
    first_seen(joined(options), &mut seen)
        .into_iter()
        .filter(|option| !ALREADY_SET.contains(&option.as_str()))
        .partition(|option| {
            let known = COMPILER_FLAGS.contains(&option.as_str())
                || COMPILER_PREFIXES
                    .iter()
                    .any(|prefix| option.starts_with(prefix));
            known && is_portable(option, private)
        })
}

fn tested(
    project: &Project,
    private: &BTreeSet<String>,
) -> (Vec<String>, BTreeMap<String, String>, Vec<String>) {
    let mut left = project.test_options.clone();
    let mut flags = Vec::new();
    for arg in joined(&project.jvm_args) {
        if LATE_ARGUMENTS.contains(&arg.as_str()) {
            continue;
        }
        let known = JVM_PREFIXES.iter().any(|prefix| arg.starts_with(prefix));
        if known && is_portable(&arg, private) {
            flags.push(arg);
        } else {
            left.push(format!("argument {arg}"));
        }
    }
    for (name, value) in &project.test_properties {
        let flag = format!("-D{name}={value}");
        if is_portable(&flag, private) {
            flags.push(flag);
        } else {
            left.push(format!("system property {name}"));
        }
    }
    let mut env = BTreeMap::new();
    for (name, value) in &project.test_env {
        if is_portable(&format!("{name}={value}"), private) {
            let _previous = env.insert(name.clone(), value.clone());
        } else {
            left.push(format!("environment variable {name}"));
        }
    }
    (first_seen(flags, &mut BTreeSet::new()), env, left)
}

fn is_portable(setting: &str, private: &BTreeSet<String>) -> bool {
    let (name, value) = setting.split_once('=').unwrap_or((setting, ""));
    let name = name.to_ascii_uppercase();
    let is_secret = PRIVATE_NAMES.iter().any(|word| name.contains(word)) || private.contains(value);
    let is_expanded = setting
        .chars()
        .any(|one| one.is_whitespace() || matches!(one, '"' | '\'' | '$' | '\\'))
        || setting.contains("@{");
    let is_local = setting.split(['=', ':', ',']).any(|part| {
        (part.starts_with('/') && !part.starts_with("//"))
            || ["./", "../", "build/", "src/", "target/"]
                .iter()
                .any(|start| part.starts_with(start))
    });
    !is_secret && !is_expanded && !is_local
}
