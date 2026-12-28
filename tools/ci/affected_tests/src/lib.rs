extern crate alloc;

use alloc::collections::BTreeSet;
use std::collections::{HashMap, HashSet};

use serde::Deserialize;

pub const QUERY: [&str; 6] = [
    "query",
    "--order_output=no",
    "--output=streamed_jsonproto",
    "--noproto:locations",
    "--proto:output_rule_attrs=tags",
    "//...:*",
];

const READ_BY_MODULE_EXTENSIONS: [&str; 3] = ["MODULE.bazel", "lang.json", "pins.json"];

#[derive(Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct Affected {
    pub tests: BTreeSet<String>,
    pub unfollowed: Vec<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Target {
    generated_file: Option<GeneratedFile>,
    rule: Option<Rule>,
    source_file: Option<SourceFile>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GeneratedFile {
    generating_rule: String,
    name: String,
}

#[derive(Deserialize)]
struct SourceFile {
    name: String,
    #[serde(default)]
    subinclude: Vec<String>,
}

#[derive(Deserialize)]
struct Rule {
    #[serde(default)]
    attribute: Vec<Attribute>,
    name: String,
    #[serde(default, rename = "ruleInput")]
    inputs: Vec<String>,
    #[serde(default)]
    test: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Attribute {
    name: String,
    #[serde(default)]
    string_list_value: Vec<String>,
}

#[derive(Default)]
struct Graph {
    build_files: HashMap<String, String>,
    rules: HashMap<String, Vec<String>>,
    tests: HashSet<String>,
    users: HashMap<String, Vec<String>>,
}

impl Graph {
    fn add(&mut self, target: Target) {
        if let Some(GeneratedFile {
            generating_rule,
            name,
        }) = target.generated_file
        {
            self.add_user(generating_rule, &name);
        }
        if let Some(SourceFile { name, subinclude }) = target.source_file
            && let Some(package) = build_file_package(&name)
        {
            let _absent = self.build_files.insert(package.to_owned(), name.clone());
            for loaded in subinclude {
                self.add_user(loaded, &name);
            }
        }
        if let Some(Rule {
            attribute,
            name,
            inputs,
            test,
        }) = target.rule
        {
            let manual = attribute.iter().any(|attr| {
                attr.name == "tags" && attr.string_list_value.iter().any(|tag| tag == "manual")
            });
            if test && !manual {
                let _new = self.tests.insert(name.clone());
            }
            for input in inputs {
                self.add_user(input, &name);
            }
            self.rules
                .entry(package_of(&name).to_owned())
                .or_default()
                .push(name);
        }
    }

    fn add_user(&mut self, input: String, user: &str) {
        self.users.entry(input).or_default().push(user.to_owned());
    }

    fn follows(&self, label: &str) -> bool {
        build_file_package(label).is_some()
            || self
                .users_of(label)
                .iter()
                .any(|user| !has_extension(label, "bzl") || build_file_package(user).is_some())
    }

    fn labels_of(&self, path: &str) -> Vec<String> {
        let Some(package) = self.package_holding(path) else {
            return Vec::new();
        };
        let mut name = path
            .strip_prefix(package.trim_start_matches('/'))
            .unwrap_or(path)
            .trim_start_matches('/');
        let mut labels = vec![format!("{package}:{name}")];
        while let Some((directory, _)) = name.rsplit_once('/') {
            labels.push(format!("{package}:{directory}"));
            name = directory;
        }
        labels
    }

    fn package_holding(&self, path: &str) -> Option<&str> {
        let mut directory = path;
        loop {
            directory = directory.rsplit_once('/').map_or("", |(parent, _)| parent);
            if let Some((package, _)) = self.build_files.get_key_value(&format!("//{directory}")) {
                return Some(package);
            }
            if directory.is_empty() {
                return None;
            }
        }
    }

    fn parse(query: &str) -> Result<Self, String> {
        let mut graph = Self::default();
        for line in query.lines() {
            graph.add(
                serde_json::from_str(line)
                    .map_err(|error| format!("bazel query wrote {line:.200}: {error}"))?,
            );
        }
        Ok(graph)
    }

    fn reach(&self, mut pending: Vec<String>) -> HashSet<String> {
        let mut reached = HashSet::new();
        while let Some(label) = pending.pop() {
            if reached.contains(&label) {
                continue;
            }
            if let Some(package) = build_file_package(&label) {
                pending.extend(self.rules.get(package).into_iter().flatten().cloned());
            }
            pending.extend(self.users_of(&label).iter().cloned());
            let _new = reached.insert(label);
        }
        reached
    }

    fn used_from(&self, module: &str) -> Vec<String> {
        self.users
            .keys()
            .filter(|label| {
                label
                    .trim_start_matches('@')
                    .strip_prefix(module)
                    .is_some_and(|rest| rest.starts_with("//") && label.starts_with('@'))
            })
            .cloned()
            .collect()
    }

    fn users_of(&self, label: &str) -> &[String] {
        self.users.get(label).map_or(&[], Vec::as_slice)
    }
}

#[inline]
pub fn select(query: &str, present: &[String], deleted: &[String]) -> Result<Affected, String> {
    let graph = Graph::parse(query)?;
    let mut affected = Affected::default();
    let mut seeds = Vec::new();
    for path in deleted {
        let package = graph.package_holding(path);
        seeds.extend(
            package
                .and_then(|name| graph.build_files.get(name))
                .cloned(),
        );
    }
    for path in present {
        let mut labels = graph.labels_of(path);
        if let Some(module) = patched_module(path) {
            labels.extend(graph.used_from(module));
        }
        let name = path
            .rsplit_once('/')
            .map_or(path.as_str(), |(_, name)| name);
        if READ_BY_MODULE_EXTENSIONS.contains(&name)
            || !labels.iter().any(|label| graph.follows(label))
        {
            affected.unfollowed.push(path.clone());
        }
        seeds.extend(labels);
    }
    affected.tests = graph
        .reach(seeds)
        .into_iter()
        .filter(|label| graph.tests.contains(label))
        .collect();
    Ok(affected)
}

fn build_file_package(label: &str) -> Option<&str> {
    let (package, name) = label.split_once(':')?;
    (package.starts_with("//") && matches!(name, "BUILD" | "BUILD.bazel")).then_some(package)
}

fn has_extension(label: &str, extension: &str) -> bool {
    label
        .rsplit_once('.')
        .is_some_and(|(_, found)| found == extension)
}

fn package_of(label: &str) -> &str {
    label.split_once(':').map_or(label, |(package, _)| package)
}

fn patched_module(path: &str) -> Option<&str> {
    let (module, _) = path.strip_prefix("patches/")?.split_once('/')?;
    has_extension(path, "patch").then_some(module)
}
