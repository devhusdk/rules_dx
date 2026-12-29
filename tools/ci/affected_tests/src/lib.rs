extern crate alloc;

use alloc::collections::{BTreeSet, VecDeque};
use core::time::Duration;
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::process::Command;

use dx_process_core::capture::{run_checked, run_git};
use serde::Deserialize;

const QUERY_TIMEOUT: Duration = Duration::from_mins(30);

pub const QUERY: [&str; 5] = [
    "query",
    "--order_output=no",
    "--output=streamed_jsonproto",
    "--noproto:locations",
    "--proto:output_rule_attrs=tags",
];

pub const EVERY_TARGET: &str = "//...:*";

const BUILT_FROM_HERE: [&str; 14] = [
    "@dx_api_fixtures",
    "@dx_consumer_completion",
    "@dx_consumer_entry",
    "@dx_consumer_scaffold",
    "@dx_consumer_sets",
    "@dx_elvis",
    "@dx_erlfmt",
    "@dx_ex_fuzz",
    "@dx_gazelle",
    "@dx_msys2_sh",
    "@dx_perl_cpan",
    "@dx_prebuilt",
    "@dx_scala_toolchains",
    "@dx_workspace",
];

const DISPATCH_INPUT_BYTES: usize = 60_000;

const LISTS_EVERY_PATH: &str = "dx_test_tags_sources";

const READ_BY_MODULE_EXTENSIONS: [&str; 3] = ["MODULE.bazel", "lang.json", "pins.json"];

#[derive(Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct Affected {
    pub tests: BTreeSet<String>,
    pub nearest: Vec<String>,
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
    described: HashSet<String>,
    referenced: BTreeSet<String>,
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
            let _new = self.described.insert(name.clone());
            let _also = self.referenced.insert(generating_rule.clone());
            self.add_user(generating_rule, &name);
        }
        if let Some(SourceFile { name, subinclude }) = target.source_file {
            let _new = self.described.insert(name.clone());
            if let Some(package) = build_file_package(&name) {
                let _absent = self.build_files.insert(package.to_owned(), name.clone());
                for loaded in subinclude {
                    self.add_user(loaded, &name);
                }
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
            let _known = self.described.insert(name.clone());
            if test && !manual && name.starts_with("//") {
                let _new = self.tests.insert(name.clone());
            }
            self.referenced.extend(inputs.iter().cloned());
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

    fn reach(&self, seeds: Vec<String>) -> Vec<String> {
        let mut pending = VecDeque::from(seeds);
        let mut seen = HashSet::new();
        let mut reached = Vec::new();
        while let Some(label) = pending.pop_front() {
            if !seen.insert(label.clone()) {
                continue;
            }
            if let Some(package) = build_file_package(&label) {
                pending.extend(self.rules.get(package).into_iter().flatten().cloned());
            }
            pending.extend(self.users_of(&label).iter().cloned());
            reached.push(label);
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
pub fn since(base: &str) -> Result<(Affected, usize), String> {
    let changed = changed_files(base)?;
    Ok((affected_by(&read_graph()?, &changed)?, changed.len()))
}

#[inline]
pub fn since_each<const N: usize>(bases: [&str; N]) -> Result<[Affected; N], String> {
    let graph = read_graph()?;
    let mut found: [Affected; N] = std::array::from_fn(|_| Affected::default());
    for (affected, base) in found.iter_mut().zip(bases) {
        *affected = affected_by(&graph, &changed_files(base)?)?;
    }
    Ok(found)
}

#[inline]
#[must_use]
pub fn retest<'a>(ours: &'a Affected, theirs: &'a Affected) -> (BTreeSet<&'a str>, bool) {
    let (ours_known, theirs_known) = (ours.unfollowed.is_empty(), theirs.unfollowed.is_empty());
    let tests: BTreeSet<&str> = match (ours_known, theirs_known) {
        (true, true) => ours
            .tests
            .intersection(&theirs.tests)
            .map(String::as_str)
            .collect(),
        (false, true) => theirs.tests.iter().map(String::as_str).collect(),
        (_, false) => ours.tests.iter().map(String::as_str).collect(),
    };
    (tests, !ours_known && !theirs_known)
}

#[inline]
pub fn tests_of(patterns: &[String]) -> Result<BTreeSet<String>, String> {
    let found = query(&format!("tests(set(\"{}\"))", patterns.join("\" \"")))?;
    Ok(Graph::parse(&found)?.tests.into_iter().collect())
}

#[inline]
#[must_use]
pub fn scope(patterns: &[&str]) -> String {
    let exact = patterns.join(" ");
    if exact.len() <= DISPATCH_INPUT_BYTES {
        return exact;
    }
    patterns
        .iter()
        .map(|&pattern| folder_of(pattern))
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect::<Vec<_>>()
        .join(" ")
}

fn folder_of(pattern: &str) -> String {
    let package = package_of(pattern).trim_start_matches("//");
    match package.split('/').next() {
        Some(folder) if !folder.is_empty() => format!("//{folder}/..."),
        _ => pattern.to_owned(),
    }
}

#[inline]
pub fn unread(query: &str) -> Result<Vec<String>, String> {
    let graph = Graph::parse(query)?;
    Ok(graph
        .referenced
        .into_iter()
        .filter(|label| built_from_here(label) && !graph.described.contains(label))
        .collect())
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
    if !seeds.is_empty() {
        seeds.extend(graph.used_from(LISTS_EVERY_PATH));
    }
    affected.nearest = graph
        .reach(seeds)
        .into_iter()
        .filter(|label| graph.tests.contains(label))
        .collect();
    affected.tests = affected.nearest.iter().cloned().collect();
    Ok(affected)
}

fn affected_by(graph: &str, changed: &[String]) -> Result<Affected, String> {
    let (present, deleted): (Vec<String>, Vec<String>) = changed
        .iter()
        .cloned()
        .partition(|path| Path::new(path).symlink_metadata().is_ok());
    select(graph, &present, &deleted)
}

fn build_file_package(label: &str) -> Option<&str> {
    let (package, name) = label.split_once(':')?;
    (package.starts_with("//") && matches!(name, "BUILD" | "BUILD.bazel")).then_some(package)
}

fn built_from_here(label: &str) -> bool {
    label
        .split_once("//")
        .is_some_and(|(repository, _)| BUILT_FROM_HERE.contains(&repository))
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

fn read_graph() -> Result<String, String> {
    let mut graph = query(EVERY_TARGET)?;
    let mut asked = BTreeSet::new();
    loop {
        let mut labels = unread(&graph)?;
        labels.retain(|label| asked.insert(label.clone()));
        if labels.is_empty() {
            return Ok(graph);
        }
        graph.push_str(&query(&format!("set(\"{}\")", labels.join("\" \"")))?);
    }
}

fn query(expression: &str) -> Result<String, String> {
    let output = run_checked(
        Command::new("bazel").args(QUERY).arg(expression),
        QUERY_TIMEOUT,
    )
    .map_err(|error| error.to_string())?;
    Ok(output.stdout_text())
}

fn changed_files(base: &str) -> Result<Vec<String>, String> {
    let merge_base = git(&["merge-base", base, "HEAD"])?;
    let mut files = lines(&git(&[
        "diff",
        "--name-only",
        "--no-renames",
        "-z",
        merge_base.trim(),
    ])?);
    files.extend(lines(&git(&[
        "ls-files",
        "--others",
        "--exclude-standard",
        "-z",
    ])?));
    Ok(files)
}

#[inline]
pub fn git(args: &[&str]) -> Result<String, String> {
    let stdout = run_git(Path::new("."), args).map_err(|error| error.to_string())?;
    String::from_utf8(stdout).map_err(|error| format!("git {}: {error}", args.join(" ")))
}

fn lines(text: &str) -> Vec<String> {
    text.split_terminator('\0').map(str::to_owned).collect()
}
