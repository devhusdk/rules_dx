extern crate alloc;

use alloc::collections::{BTreeMap, BTreeSet};
use core::fmt::Write as _;
use serde_json::Value;
use std::fs;
use std::io::Result as IoResult;
use std::path::Path;

pub const ANY_LANG: &str = "*";

pub const COMPILED: &[&str] = &[
    "cc_", "gazelle_", "go_", "haskell_", "java_", "kt_jvm_", "rust_", "scala_",
];

pub const DOCS_FOREIGN: &[(&str, &[&str])] = &[("java", &["scala", "dokka", "kotlin"])];

pub const PREBUILT_HUB_REPO: &str = "rules_dx++dx_prebuilt+dx_prebuilt";

pub const RULE_SET_REPO: &str = "rules_dx++dx_pins+rules_";

pub const UPSTREAM_RUST_REPO: &str = "rules_rs++toolchains+default_rust_toolchains";

const CRATE_EXTENSION: &str = "rules_rs++crate";

const NPM_EXTENSION: &str = "aspect_rules_js++npm";

const GO_TOOL_REPO: &str = "dx_go_prebuilt_";

const PREBUILT_HUB: &str = "@dx_prebuilt//:";

const TOOLS_HUB: &str = "@dx_tools//:";

const WRAPPER: &str = "@rules_dx//core/quality/testdata:prebuilt_guard.bzl";

const WRAPPER_DOC: &str = "\"\"\"The check and docs aspects of the prebuilt guard's languages; refresh with `bazel run //core/quality/testdata:update_prebuilt_guard`.\"\"\"";

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Allowlist {
    pub labels: BTreeMap<String, BTreeSet<String>>,
    pub repos: BTreeMap<String, BTreeSet<String>>,
}

#[derive(Debug, PartialEq, Eq)]
pub struct BundleTool {
    pub launcher: String,
    pub name: String,
}

#[derive(Debug, PartialEq, Eq)]
pub struct GuardConsumer {
    pub commands: Vec<String>,
    pub consumer: Value,
    pub dx_preset: String,
    pub langs: Vec<String>,
    pub resolvers: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Recorded {
    Dir,
    File,
    Tree,
}

#[derive(Debug)]
pub struct TargetRoot {
    pub keys: Vec<String>,
    pub targets: Vec<String>,
    pub tool: String,
}

impl Allowlist {
    #[inline]
    #[must_use]
    pub fn labels_for(&self, langs: &[&str], host: &str) -> BTreeSet<String> {
        self.labels
            .iter()
            .filter(|(_, words)| {
                !words.contains(&format!("!{host}"))
                    && (words.iter().all(|word| word.starts_with('!'))
                        || langs.iter().any(|lang| words.contains(*lang)))
            })
            .map(|(label, _)| label.clone())
            .collect()
    }

    #[inline]
    #[must_use]
    pub fn repos_for(&self, langs: &[&str]) -> BTreeSet<String> {
        self.repos
            .iter()
            .filter(|(_, only)| langs.iter().any(|lang| only.contains(*lang)))
            .map(|(repo, _)| repo.clone())
            .collect()
    }
}

impl BundleTool {
    #[inline]
    #[must_use]
    pub fn hub_target(&self) -> String {
        format!("@@{PREBUILT_HUB_REPO}//:python_tool_{}", self.name)
    }
}

#[inline]
pub fn allowlist(text: &str) -> Result<Allowlist, String> {
    let mut list = Allowlist::default();
    for (number, raw) in text.lines().enumerate() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let (entry, reason) = line.split_once('#').unwrap_or((line, ""));
        if reason.trim().is_empty() {
            return Err(format!("line {}: no `# reason`: {line}", number + 1));
        }
        match entry.split_whitespace().collect::<Vec<_>>()[..] {
            ["label", label, ref langs @ ..] => {
                let _unused = list.labels.insert(
                    label.to_owned(),
                    langs.iter().map(|lang| (*lang).to_owned()).collect(),
                );
            }
            ["repo", repo, ref langs @ ..]
                if repo.starts_with(RULE_SET_REPO)
                    && repo.len() > RULE_SET_REPO.len()
                    && !langs.is_empty() =>
            {
                let _unused = list.repos.insert(
                    repo.to_owned(),
                    langs.iter().map(|lang| (*lang).to_owned()).collect(),
                );
            }
            _ => {
                return Err(format!(
                    "line {}: want `label <label> [<lang>...] [!<host>...]` or `repo {RULE_SET_REPO}<name> <lang>...`: {line}",
                    number + 1
                ));
            }
        }
    }
    Ok(list)
}

#[inline]
pub fn bundle_tools(text: &str) -> Result<Vec<BundleTool>, String> {
    text.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(
            |line| match line.split_whitespace().collect::<Vec<_>>()[..] {
                [name, launcher] => Ok(BundleTool {
                    launcher: launcher.to_owned(),
                    name: name.to_owned(),
                }),
                _ => Err(format!("want `<name> <launcher>`: {line}")),
            },
        )
        .collect()
}

#[inline]
#[must_use]
pub fn command_roots(repo: &str, labels: &[String]) -> Vec<String> {
    labels
        .iter()
        .map(|label| format!("{repo}//{label}"))
        .collect()
}

#[inline]
#[must_use]
pub fn compiled_binaries(cquery: &str) -> BTreeMap<String, BTreeSet<String>> {
    let mut found: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for line in cquery.lines() {
        let Some((kind, rest)) = line.split_once(" rule ") else {
            continue;
        };
        let bare = kind.trim().trim_start_matches('_');
        if !bare.ends_with("_binary") || !COMPILED.iter().any(|prefix| bare.starts_with(prefix)) {
            continue;
        }
        let label = rest.split_whitespace().next().unwrap_or_default();
        let repo = label_repo(label);
        if bare == "java_binary" && repo == PREBUILT_HUB_REPO {
            continue;
        }
        if repo.starts_with("rules_dx+") {
            let _unused = found
                .entry(label.to_owned())
                .or_default()
                .insert(line.trim().to_owned());
        }
    }
    found
}

fn cquery_repos(cquery: &str) -> BTreeSet<&str> {
    cquery
        .lines()
        .filter_map(|line| {
            line.split_whitespace()
                .nth(2)?
                .strip_prefix("@@")?
                .split_once("//")
        })
        .map(|(repo, _)| repo)
        .collect()
}

#[inline]
pub fn drop_jar_launchers(
    found: &mut BTreeMap<String, BTreeSet<String>>,
    sources: impl FnOnce(&[String]) -> Result<String, String>,
) -> Result<(), String> {
    let candidates: Vec<String> = found
        .iter()
        .filter(|(_, lines)| java_binary_only(lines))
        .map(|(label, _)| label.clone())
        .collect();
    if candidates.is_empty() {
        return Ok(());
    }
    let compiled = sources(&candidates)?;
    for label in candidates {
        if !compiled
            .lines()
            .any(|line| line.split_whitespace().next() == Some(label.as_str()))
        {
            let _unused = found.remove(&label);
        }
    }
    Ok(())
}

#[inline]
#[must_use]
pub fn drop_rule_set_repos(
    found: &mut BTreeMap<String, BTreeSet<String>>,
    repos: &BTreeSet<String>,
) -> BTreeSet<String> {
    let mut matched = BTreeSet::new();
    found.retain(|label, _| {
        let repo = label_repo(label);
        if repos.contains(repo) {
            let _unused = matched.insert(repo.to_owned());
            false
        } else {
            true
        }
    });
    matched
}

#[inline]
#[must_use]
pub fn eager_repos(
    fetched: &BTreeSet<String>,
    lazy: &BTreeMap<String, BTreeSet<String>>,
    langs: &[&str],
) -> Vec<String> {
    lazy.iter()
        .filter(|(repo, only)| {
            fetched.contains(*repo)
                && !only.contains(ANY_LANG)
                && !langs.iter().any(|lang| only.contains(*lang))
        })
        .map(|(repo, only)| {
            format!(
                "fetches @@{repo}, which lazy_repos.txt lets only {} consumers fetch",
                only.iter().cloned().collect::<Vec<_>>().join(" or ")
            )
        })
        .collect()
}

#[inline]
#[must_use]
pub fn foreign_docs_labels(cquery: &str, fragments: &[&str]) -> Vec<String> {
    cquery
        .lines()
        .filter_map(|line| line.split_whitespace().next())
        .filter(|label| fragments.iter().any(|fragment| label.contains(fragment)))
        .map(str::to_owned)
        .collect()
}

#[inline]
pub fn guard_aspects(
    table: &str,
    marks: &BTreeSet<String>,
    langs: &[&str],
) -> Result<(Vec<String>, Vec<String>), String> {
    let json: Value =
        serde_json::from_str(table).map_err(|error| format!("guard inputs: {error}"))?;
    let pick = |key: &str, has: &dyn Fn(&str) -> bool| -> Result<Vec<String>, String> {
        let entries = json
            .get(key)
            .and_then(Value::as_array)
            .ok_or_else(|| format!("guard inputs: no `{key}` list"))?;
        let mut picked = Vec::new();
        for entry in entries {
            let aspect = entry
                .get("aspect")
                .and_then(Value::as_str)
                .ok_or_else(|| format!("guard inputs: a `{key}` entry has no aspect"))?;
            let requires = entry
                .get("requires")
                .and_then(Value::as_array)
                .ok_or_else(|| format!("guard inputs: {aspect} has no `requires` list"))?;
            let met = |options: &Value| {
                options
                    .as_array()
                    .is_some_and(|list| list.iter().filter_map(Value::as_str).any(has))
            };
            if requires.iter().all(met) {
                picked.push(aspect.to_owned());
            }
        }
        Ok(picked)
    };
    Ok((
        pick("check", &|mark| marks.contains(mark))?,
        pick("docs", &|lang| langs.contains(&lang))?,
    ))
}

#[inline]
pub fn guard_consumer(text: &str) -> Result<GuardConsumer, String> {
    let json: Value =
        serde_json::from_str(text).map_err(|error| format!("guard consumer: {error}"))?;
    let strings = |key: &str| -> Result<Vec<String>, String> {
        json.get(key)
            .and_then(Value::as_array)
            .ok_or_else(|| format!("guard consumer: no `{key}` list"))?
            .iter()
            .map(|item| {
                item.as_str()
                    .map(str::to_owned)
                    .ok_or_else(|| format!("guard consumer: a `{key}` entry is not a string"))
            })
            .collect()
    };
    let langs = strings("langs")?;
    if langs.is_empty() {
        return Err("guard consumer: `langs` names no language".to_owned());
    }
    Ok(GuardConsumer {
        commands: strings("commands")?,
        consumer: json
            .get("consumer")
            .filter(|consumer| consumer.is_object())
            .cloned()
            .ok_or("guard consumer: no `consumer` object")?,
        dx_preset: json
            .get("dx_preset")
            .and_then(Value::as_str)
            .ok_or("guard consumer: no `dx_preset` string")?
            .to_owned(),
        langs,
        resolvers: strings("resolvers")?,
    })
}

#[inline]
#[must_use]
pub fn java_binary_only(lines: &BTreeSet<String>) -> bool {
    lines
        .iter()
        .all(|line| line.trim_start_matches('_').starts_with("java_binary "))
}

#[inline]
#[must_use]
pub fn jvm_sources_query(labels: &[String]) -> String {
    let set = format!("set({})", labels.join(" "));
    format!(
        "rdeps({set}, filter(\"^@@rules_dx\\+\", attr(srcs, \"\\[.+\\]\", kind(\"(java|kt_jvm|scala)_(?!runtime )\", deps({set})))))"
    )
}

fn label_repo(label: &str) -> &str {
    label
        .trim_start_matches('@')
        .split("//")
        .next()
        .unwrap_or_default()
}

#[inline]
pub fn lazy_repos(text: &str) -> Result<BTreeMap<String, BTreeSet<String>>, String> {
    let mut repos = BTreeMap::new();
    for (number, raw) in text.lines().enumerate() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let (entry, reason) = line.split_once('#').unwrap_or((line, ""));
        if reason.trim().is_empty() {
            return Err(format!("line {}: no `# reason`: {line}", number + 1));
        }
        match entry.split_whitespace().collect::<Vec<_>>()[..] {
            [repo, ref langs @ ..] if !langs.is_empty() && !repo.starts_with('@') => {
                if repos
                    .insert(
                        repo.to_owned(),
                        langs.iter().map(|lang| (*lang).to_owned()).collect(),
                    )
                    .is_some()
                {
                    return Err(format!("line {}: {repo} is listed twice", number + 1));
                }
            }
            _ => {
                return Err(format!(
                    "line {}: want `<canonical repo> <lang>...` or `<canonical repo> {ANY_LANG}`: {line}",
                    number + 1
                ));
            }
        }
    }
    Ok(repos)
}

fn npm_scope<'repo>(extension: &str, apparent: &'repo str) -> Option<(&'repo str, &'repo str)> {
    let (_, scoped) = apparent
        .split_once("__at_")
        .filter(|_| extension == NPM_EXTENSION)?;
    scoped.split_once('_')
}

#[inline]
#[must_use]
pub fn linter_repos(
    fetched: &BTreeSet<String>,
    linters: &BTreeMap<String, String>,
    go_targets: &[&str],
) -> BTreeMap<String, BTreeSet<String>> {
    let mut found: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for repo in fetched {
        let Some((extension, apparent)) = repo.rsplit_once('+') else {
            continue;
        };
        if extension == CRATE_EXTENSION {
            continue;
        }
        let (scope, name) = npm_scope(extension, apparent).unwrap_or(("", apparent));
        let scope = scope.replace('-', "_");
        let words = format!("_{}_", name.replace(['-', '.'], "_"));
        for (tool, label) in linters {
            let served_by_go = label
                .strip_prefix(PREBUILT_HUB)
                .is_some_and(|target| go_targets.contains(&target));
            if scope == *tool
                || words.contains(&format!("_{tool}_"))
                || served_by_go && apparent.starts_with(GO_TOOL_REPO)
            {
                let _new = found.entry(tool.clone()).or_default().insert(repo.clone());
            }
        }
    }
    found
}

#[inline]
pub fn linters(text: &str) -> Result<BTreeMap<String, String>, String> {
    let linters: BTreeMap<String, String> =
        serde_json::from_str(text).map_err(|error| format!("linters.json: {error}"))?;
    if linters.is_empty() {
        return Err("linters.json names no linter".to_owned());
    }
    Ok(linters)
}

#[inline]
#[must_use]
pub fn fetched_linter_problems(
    command: &str,
    found: &BTreeMap<String, BTreeSet<String>>,
) -> Vec<String> {
    found
        .iter()
        .flat_map(|(tool, repos)| {
            repos
                .iter()
                .map(move |repo| format!("`{command}` fetches @@{repo} of the linter {tool}"))
        })
        .collect()
}

#[derive(Debug)]
pub struct LinterClasses {
    languages: BTreeMap<String, BTreeSet<String>>,
    linters: BTreeMap<String, BTreeMap<String, BTreeSet<String>>>,
}

impl LinterClasses {
    #[inline]
    pub fn parse(text: &str) -> Result<Self, String> {
        let mut tables: BTreeMap<String, Value> =
            serde_json::from_str(text).map_err(|error| format!("linter_classes.json: {error}"))?;
        let mut table = |key: &str| {
            tables
                .remove(key)
                .ok_or_else(|| format!("linter_classes.json has no {key}"))
        };
        let parsed = |error: serde_json::Error| format!("linter_classes.json: {error}");
        Ok(Self {
            languages: serde_json::from_value(table("languages")?).map_err(parsed)?,
            linters: serde_json::from_value(table("linters")?).map_err(parsed)?,
        })
    }

    fn held(&self, lang: &str) -> Result<&BTreeSet<String>, String> {
        self.languages
            .get(lang)
            .ok_or_else(|| format!("linter_classes.json names no file class of {lang}"))
    }

    #[inline]
    pub fn serves(
        &self,
        lang: &str,
        capability: &str,
        found: &BTreeMap<String, BTreeSet<String>>,
    ) -> Result<bool, String> {
        let held = self.held(lang)?;
        Ok(found
            .keys()
            .filter_map(|tool| self.linters.get(tool)?.get(capability))
            .any(|classes| !classes.is_disjoint(held)))
    }

    #[inline]
    pub fn foreign_linter_problems(
        &self,
        lang: &str,
        found: &BTreeMap<String, BTreeSet<String>>,
    ) -> Result<Vec<String>, String> {
        let held = self.held(lang)?;
        let mut served: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
        for (tool, repos) in found {
            for repo in repos {
                served.entry(repo).or_default().push(tool);
            }
        }
        Ok(served
            .into_iter()
            .filter(|(_, tools)| {
                tools
                    .iter()
                    .filter_map(|&tool| self.linters.get(tool))
                    .flat_map(BTreeMap::values)
                    .all(|classes| classes.is_disjoint(held))
            })
            .map(|(repo, tools)| {
                format!(
                    "the {lang} checks fetch @@{repo}, but {} checks no {lang} file",
                    tools.join(", ")
                )
            })
            .collect())
    }
}

#[inline]
#[must_use]
pub fn unrecognized_linters(
    cquery: &str,
    linters: &BTreeMap<String, String>,
    found: &BTreeMap<String, BTreeSet<String>>,
) -> Vec<String> {
    let reached: BTreeSet<&str> = cquery
        .lines()
        .filter_map(|line| line.split_whitespace().nth(2))
        .collect();
    let hub_linters: Vec<&String> = linters
        .iter()
        .filter_map(|(tool, label)| Some((tool, label.strip_prefix(TOOLS_HUB)?)))
        .filter(|(_, target)| {
            reached.contains(format!("@@rules_dx++dx_tools+dx_tools//:{target}").as_str())
        })
        .map(|(tool, _)| tool)
        .collect();
    if hub_linters.is_empty() {
        return vec![format!("the check aspects reach no linter of {TOOLS_HUB}")];
    }
    hub_linters
        .into_iter()
        .filter(|tool| !found.contains_key(*tool))
        .map(|tool| {
            format!("the check aspects reach {tool}, but no fetched repository has its name")
        })
        .collect()
}

#[inline]
#[must_use]
pub fn missing_target_repos(cquery: &str, roots: &[TargetRoot]) -> Vec<String> {
    let repos = cquery_repos(cquery);
    roots
        .iter()
        .flat_map(|root| {
            root.keys
                .iter()
                .map(move |key| (root.tool.as_str(), key.as_str()))
        })
        .filter_map(|(tool, key)| match target_repo(tool, key) {
            Some(repo) if repos.contains(repo.as_str()) => None,
            Some(repo) => Some(format!("{tool} on {key} does not select @@{repo}")),
            None => Some(format!("{tool}: {key} is no registry platform key")),
        })
        .collect()
}

#[inline]
#[must_use]
pub fn problems(
    found: &BTreeMap<String, BTreeSet<String>>,
    allowed: &BTreeSet<String>,
) -> Vec<String> {
    let mut problems = unlisted(found, allowed);
    problems.extend(stale(found, allowed));
    problems
}

#[inline]
#[must_use]
pub fn real_input(path: &Path, recorded: Recorded, placeholder: &Path) -> bool {
    match recorded {
        Recorded::Dir => path.is_dir(),
        Recorded::File => {
            fs::canonicalize(path).is_ok_and(|real| real.is_file() && real != placeholder)
        }
        Recorded::Tree => fs::read_dir(path).is_ok_and(|entries| {
            entries.flatten().all(|entry| {
                let child = entry.path();
                let kind = if child.is_dir() {
                    Recorded::Tree
                } else {
                    Recorded::File
                };
                real_input(&child, kind, placeholder)
            })
        }),
    }
}

#[inline]
#[must_use]
pub fn recorded_rules_dx_inputs(text: &str) -> BTreeMap<String, Recorded> {
    text.split(['"', '\n'])
        .filter_map(|entry| {
            let (kind, rest) = entry.trim().split_once(":@@rules_dx+//")?;
            let (path, value) = rest.split_once(' ').unwrap_or((rest, ""));
            let recorded = match (kind, value) {
                ("DIRTREE", _) => Recorded::Tree,
                ("FILE", "DIR") => Recorded::Dir,
                ("FILE", "ENOENT") => return None,
                ("FILE", _) => Recorded::File,
                _ => return None,
            };
            Some((path.to_owned(), recorded))
        })
        .collect()
}

#[inline]
#[must_use]
pub fn release_platform(key: &str) -> Option<(&str, &str)> {
    let (os, cpu) = key.split_once('_')?;
    Some((os, if cpu == "arm64" { "aarch64" } else { cpu }))
}

#[inline]
#[must_use]
pub fn stale(
    found: &BTreeMap<String, BTreeSet<String>>,
    allowed: &BTreeSet<String>,
) -> Vec<String> {
    allowed
        .iter()
        .filter(|label| !found.contains_key(*label))
        .map(|label| format!("no longer compiled, remove it from the allowlist: {label}"))
        .collect()
}

#[inline]
#[must_use]
pub fn stale_repos(repos: &BTreeSet<String>, matched: &BTreeSet<String>) -> Vec<String> {
    repos
        .difference(matched)
        .map(|repo| format!("no longer compiled, remove it from the allowlist: repo {repo}"))
        .collect()
}

#[inline]
pub fn stub_bundle(tool: &BundleTool) -> IoResult<Vec<u8>> {
    let mut tar = dx_archive::TarWriter::new();
    tar.add_file(
        &format!("site-packages/{}_main.py", tool.launcher),
        format!("\"\"\"stub {}\"\"\"\n", tool.name).as_bytes(),
        0o644,
    )?;
    tar.finish()
}

#[inline]
#[must_use]
pub fn stub_url(path: &Path) -> String {
    let text = path.to_string_lossy().replace('\\', "/");
    if text.starts_with('/') {
        format!("file://{text}")
    } else {
        format!("file:///{text}")
    }
}

#[inline]
#[must_use]
pub fn target_guard_build(roots: &[TargetRoot]) -> String {
    let quoted = |items: &[String]| -> String {
        items.iter().fold(String::new(), |mut out, item| {
            writeln!(out, "        \"{item}\",").unwrap_or_default();
            out
        })
    };
    let mut build = String::from("load(\":defs.bzl\", \"target_root\")\n");
    for root in roots {
        writeln!(build, "\ntarget_root(\n    name = \"{}\",\n    testonly = True,\n    keys = [\n{}    ],\n    deps = [\n{}    ],\n)",
            root.tool,
            quoted(&root.keys),
            quoted(&root.targets)).unwrap_or_default();
    }
    let names: Vec<String> = roots.iter().map(|root| format!(":{}", root.tool)).collect();
    writeln!(
        build,
        "\nfilegroup(\n    name = \"targets\",\n    testonly = True,\n    srcs = [\n{}    ],\n)",
        quoted(&names)
    )
    .unwrap_or_default();
    build
}

#[inline]
#[must_use]
pub fn target_guard_bzl(rules_dx: &str) -> String {
    format!(
        "_PLATFORMS = Label(\"{rules_dx}//tools/platforms:BUILD.bazel\")\n\n\
         def _platforms_impl(_settings, attr):\n    return {{key: {{\"//command_line_option:platforms\": [str(_PLATFORMS.same_package_label(key))]}} for key in attr.keys}}\n\n\
         _platforms = transition(\n    implementation = _platforms_impl,\n    inputs = [],\n    outputs = [\"//command_line_option:platforms\"],\n)\n\n\
         def _root_impl(_ctx):\n    return []\n\n\
         target_root = rule(\n    implementation = _root_impl,\n    attrs = {{\n        \"keys\": attr.string_list(),\n        \"deps\": attr.label_list(cfg = _platforms, allow_files = True),\n    }},\n)\n"
    )
}

#[inline]
#[must_use]
pub fn target_repo(tool: &str, key: &str) -> Option<String> {
    let (os, cpu) = release_platform(key)?;
    Some(format!(
        "rules_dx++dx_prebuilt+dx_{tool}_prebuilt_{os}_{cpu}"
    ))
}

#[inline]
#[must_use]
pub fn unlisted(
    found: &BTreeMap<String, BTreeSet<String>>,
    allowed: &BTreeSet<String>,
) -> Vec<String> {
    found
        .iter()
        .filter(|(label, _)| !allowed.contains(*label))
        .flat_map(|(_, lines)| lines.iter().map(|line| format!("compiles {line}")))
        .collect()
}

#[inline]
#[must_use]
pub fn upstream_rust_repos(cquery: &str) -> Vec<String> {
    cquery_repos(cquery)
        .into_iter()
        .filter(|repo| repo.starts_with(UPSTREAM_RUST_REPO))
        .map(|repo| {
            format!("resolves rules_rs's default toolchain instead of the rules_dx hub: @@{repo}")
        })
        .collect()
}

#[inline]
#[must_use]
pub fn wrapper_build(targets: &[&str]) -> String {
    let deps = targets.iter().fold(String::new(), |mut out, target| {
        writeln!(out, "        \"{target}\",").unwrap_or_default();
        out
    });
    let mut build = format!("load(\"{WRAPPER}\", \"check_root\", \"docs_root\")\n");
    for name in ["check", "docs"] {
        writeln!(build, "\n{name}_root(\n    name = \"{name}\",\n    testonly = True,\n    deps = [\n{deps}    ],\n)").unwrap_or_default();
    }
    build
}

#[inline]
#[must_use]
pub fn checks_alone_build() -> String {
    format!(
        "load(\"{WRAPPER}\", \"check_root\")\n\nfilegroup(name = \"no_sources\")\n\ncheck_root(\n    name = \"check\",\n    testonly = True,\n    tags = [\"manual\"],\n    deps = [\":no_sources\"],\n)\n"
    )
}

#[inline]
#[must_use]
pub fn wrapper_bzl(check: &[String], docs: &[String]) -> String {
    let mut loads: BTreeMap<(&str, &str), BTreeSet<String>> = BTreeMap::new();
    let mut rules = String::from("def _root_impl(_ctx):\n    return []\n");
    for (prefix, aspects) in [("check", check), ("docs", docs)] {
        let mut names = Vec::new();
        for aspect in aspects {
            let (file, name) = aspect.split_once('%').unwrap_or((aspect, ""));
            let label = file.split_once(':').unwrap_or((file, ""));
            let _new: bool = loads
                .entry(label)
                .or_default()
                .insert(format!("_{name} = \"{name}\""));
            names.push(format!("_{name}"));
        }
        writeln!(rules, "\n{prefix}_root = rule(\n    implementation = _root_impl,\n    doc = \"Runs the {prefix} aspects of the guard's languages on `deps`.\",\n    attrs = {{\"deps\": attr.label_list(doc = \"Targets the aspects visit.\", aspects = [{}])}},\n)",
            names.join(", ")).unwrap_or_default();
    }
    let loads = loads
        .into_iter()
        .fold(String::new(), |mut out, ((package, file), names)| {
            let names = names.into_iter().collect::<Vec<String>>().join(", ");
            writeln!(out, "load(\"//{package}:{file}\", {names})").unwrap_or_default();
            out
        });
    format!("{WRAPPER_DOC}\n\n{loads}\nvisibility(\"public\")\n\n{rules}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn a_java_binary_without_rules_dx_sources_launches_jars() {
        assert_eq!(
            jvm_sources_query(&[
                "@@rules_dx+//t:detekt".to_owned(),
                "@@rules_dx+//t:javac_check".to_owned()
            ]),
            "rdeps(set(@@rules_dx+//t:detekt @@rules_dx+//t:javac_check), filter(\"^@@rules_dx\\+\", attr(srcs, \"\\[.+\\]\", kind(\"(java|kt_jvm|scala)_(?!runtime )\", deps(set(@@rules_dx+//t:detekt @@rules_dx+//t:javac_check))))))"
        );
        assert!(java_binary_only(&BTreeSet::from([
            "java_binary rule @@rules_dx+//t:detekt (abc)".to_owned(),
            "java_binary rule @@rules_dx+//t:detekt (exec)".to_owned(),
        ])));
        assert!(!java_binary_only(&BTreeSet::from([
            "rust_binary rule @@rules_dx+//cli/cli:dx (abc)".to_owned(),
        ])));
    }

    #[test]
    fn a_lazy_repo_fails_only_a_consumer_outside_its_languages() {
        let lazy = lazy_repos(
            "# header\nrules_kotlin+ kotlin android  # kotlin\nrules_rust+ *  # part D\nrules_rust_wasm_bindgen+ rust  # wasm\n",
        )
        .expect("parses");
        let fetched = BTreeSet::from([
            "rules_go+".to_owned(),
            "rules_kotlin+".to_owned(),
            "rules_rust+".to_owned(),
        ]);
        assert_eq!(
            eager_repos(&fetched, &lazy, &["go", "lua"]),
            [
                "fetches @@rules_kotlin+, which lazy_repos.txt lets only android or kotlin consumers fetch"
            ]
        );
        assert_eq!(
            eager_repos(&fetched, &lazy, &["kotlin"]),
            Vec::<String>::new()
        );
        assert_eq!(
            eager_repos(&fetched, &lazy, &["go", "android"]),
            Vec::<String>::new()
        );
    }

    #[test]
    fn a_rules_dx_binary_behind_a_command_root_fails_the_guards() {
        let list = allowlist(include_str!("prebuilt_guard_allowlist.txt")).unwrap();

        assert!(
            command_roots("@@rules_dx+", &["go/private/tools:go".to_owned()])
                .contains(&"@@rules_dx+//go/private/tools:go".to_owned())
        );
        let nested = compiled_binaries(
            "alias rule @@rules_dx+//go/private/tools:go (abc)\n\
             go_binary rule @@rules_dx+//go/private/tools:go_source (exec)\n",
        );
        assert_eq!(
            unlisted(&nested, &list.labels_for(&["go"], "linux_x86_64")),
            ["compiles go_binary rule @@rules_dx+//go/private/tools:go_source (exec)"]
        );
    }

    #[test]
    fn allowlist_lines_need_a_kind_and_a_reason() {
        let list = allowlist(
            "# header\nlabel @@rules_dx+//a:b  # why\nlabel @@rules_dx+//l:c lua  # lua only\n\n",
        )
        .expect("parses");
        assert_eq!(
            list,
            Allowlist {
                labels: BTreeMap::from([
                    ("@@rules_dx+//a:b".to_owned(), BTreeSet::new()),
                    (
                        "@@rules_dx+//l:c".to_owned(),
                        BTreeSet::from(["lua".to_owned()])
                    ),
                ]),
                repos: BTreeMap::new(),
            }
        );
        assert_eq!(
            list.labels_for(&["go"], "linux_x86_64"),
            BTreeSet::from(["@@rules_dx+//a:b".to_owned()])
        );
        assert_eq!(
            list.labels_for(&["lua"], "linux_x86_64"),
            BTreeSet::from(["@@rules_dx+//a:b".to_owned(), "@@rules_dx+//l:c".to_owned()])
        );
        assert_eq!(
            list.labels_for(&["go", "lua"], "linux_x86_64"),
            BTreeSet::from(["@@rules_dx+//a:b".to_owned(), "@@rules_dx+//l:c".to_owned()])
        );
        let hosts = allowlist(
            "label @@rules_dx+//a:b !macos_x86_64  # why\nlabel @@rules_dx+//q:t cc !macos_x86_64  # why\n",
        )
        .expect("parses");
        assert!(hosts.labels_for(&["cc"], "macos_x86_64").is_empty());
        assert_eq!(
            hosts.labels_for(&["cc"], "linux_x86_64"),
            BTreeSet::from(["@@rules_dx+//a:b".to_owned(), "@@rules_dx+//q:t".to_owned()])
        );
        assert_eq!(
            hosts.labels_for(&["go"], "linux_x86_64"),
            BTreeSet::from(["@@rules_dx+//a:b".to_owned()])
        );
        drop(allowlist("label @@rules_dx+//a:b\n").unwrap_err());
        drop(allowlist("tool x # why\n").unwrap_err());
        drop(allowlist("untagged python_tools # why\n").unwrap_err());
        let repos =
            allowlist("repo rules_dx++dx_pins+rules_scala scala  # upstream\n").expect("parses");
        assert_eq!(
            repos.repos_for(&["scala"]),
            BTreeSet::from(["rules_dx++dx_pins+rules_scala".to_owned()])
        );
        assert!(repos.repos_for(&["java"]).is_empty());
        assert!(repos.labels_for(&["scala"], "linux_x86_64").is_empty());
        drop(allowlist("repo rules_dx++dx_pins+rules_scala  # no language\n").unwrap_err());
        drop(allowlist("repo rules_dx++dx_pins+dx_selene_src lua  # tool\n").unwrap_err());
        drop(allowlist("repo rules_dx+ scala  # main repo\n").unwrap_err());
        drop(allowlist("repo rules_dx++dx_pins+rules_ scala  # no name\n").unwrap_err());
    }

    #[test]
    fn an_unused_repo_line_is_stale() {
        let repos = BTreeSet::from([
            "rules_dx++dx_pins+rules_scala".to_owned(),
            "rules_dx++dx_pins+rules_ruby".to_owned(),
        ]);
        let matched = BTreeSet::from(["rules_dx++dx_pins+rules_scala".to_owned()]);
        assert_eq!(
            stale_repos(&repos, &matched),
            ["no longer compiled, remove it from the allowlist: repo rules_dx++dx_pins+rules_ruby"]
        );
    }

    #[test]
    fn bundle_tools_read_the_name_and_launcher() {
        let tools =
            bundle_tools("ansible_lint_tool ansible_lint\nyamllint yamllint\n\n").expect("parses");
        assert_eq!(
            tools,
            [
                BundleTool {
                    launcher: "ansible_lint".to_owned(),
                    name: "ansible_lint_tool".to_owned(),
                },
                BundleTool {
                    launcher: "yamllint".to_owned(),
                    name: "yamllint".to_owned(),
                },
            ]
        );
        assert_eq!(
            tools[1].hub_target(),
            "@@rules_dx++dx_prebuilt+dx_prebuilt//:python_tool_yamllint"
        );
        drop(bundle_tools("yamllint\n").unwrap_err());
        drop(bundle_tools("ansible_lint_tool ansible_lint windows_arm64\n").unwrap_err());
    }

    #[test]
    fn command_roots_put_the_repo_before_each_label() {
        let labels = ["dx:generate".to_owned(), "go/private/tools:go".to_owned()];
        assert_eq!(
            command_roots("@@rules_dx+", &labels),
            [
                "@@rules_dx+//dx:generate",
                "@@rules_dx+//go/private/tools:go"
            ]
        );
        assert_eq!(command_roots("", &labels[..1]), ["//dx:generate"]);
    }

    #[test]
    fn drop_jar_launchers_keeps_binaries_with_rules_dx_sources() {
        let mut found = launchers();
        let mut asked = Vec::new();
        drop_jar_launchers(&mut found, |labels| {
            asked.extend_from_slice(labels);
            Ok(
                "@@rules_dx+//t:javac_check (abc)\n@@rules_dx+//t:javac_check_lib (abc)\n"
                    .to_owned(),
            )
        })
        .expect("no cquery error");
        assert_eq!(
            found.keys().collect::<Vec<_>>(),
            ["@@rules_dx+//cli/cli:dx", "@@rules_dx+//t:javac_check"]
        );
        assert_eq!(
            asked,
            ["@@rules_dx+//t:detekt", "@@rules_dx+//t:javac_check"]
        );
    }

    #[test]
    fn drop_jar_launchers_skips_the_cquery_without_jar_launchers() {
        let mut found = BTreeMap::from([(
            "@@rules_dx+//cli/cli:dx".to_owned(),
            BTreeSet::from(["rust_binary rule @@rules_dx+//cli/cli:dx (abc)".to_owned()]),
        )]);
        drop_jar_launchers(&mut found, |_| Err("unexpected cquery".to_owned())).expect("no cquery");
        assert_eq!(found.len(), 1);
    }

    #[test]
    fn drop_jar_launchers_passes_up_a_cquery_error() {
        let mut found = launchers();
        assert_eq!(
            drop_jar_launchers(&mut found, |_| Err("cquery failed".to_owned())),
            Err("cquery failed".to_owned())
        );
        assert_eq!(found, launchers());
    }

    #[test]
    fn foreign_docs_labels_keep_only_matching_labels() {
        let cquery = "@@rules_dx++dx_prebuilt+dx_prebuilt//:javadoc_extract (abc)\n\
                      @@rules_dx++dx_prebuilt+dx_prebuilt//:scaladoc_extract (abc)\n\
                      @@rules_scala_config//:scala_version (def)\n\
                      @@rules_dx++dx_prebuilt+dx_prebuilt//:dokka_extract (abc)\n\
                      \n";
        assert_eq!(
            foreign_docs_labels(cquery, &["scala", "dokka", "kotlin"]),
            [
                "@@rules_dx++dx_prebuilt+dx_prebuilt//:scaladoc_extract",
                "@@rules_scala_config//:scala_version",
                "@@rules_dx++dx_prebuilt+dx_prebuilt//:dokka_extract",
            ]
        );
        assert_eq!(foreign_docs_labels(cquery, &["kotlin"]), Vec::<&str>::new());
    }

    #[test]
    fn guard_consumer_reads_the_generated_table() {
        let table = r#"{"commands": ["dx:env"], "consumer": {"files": {}}, "dx_preset": "",
            "langs": ["go"], "resolvers": []}"#;
        let guard = guard_consumer(table).expect("guard consumer table");
        assert_eq!(guard.commands, ["dx:env"]);
        assert_eq!(guard.langs, ["go"]);
        assert_eq!(guard.resolvers, Vec::<String>::new());
        assert!(guard.consumer.get("files").is_some());
        let no_langs = table.replace(r#"["go"]"#, "[]");
        assert_eq!(
            guard_consumer(&no_langs),
            Err("guard consumer: `langs` names no language".to_owned())
        );
        assert_eq!(
            guard_consumer(r#"{"langs": ["go"], "commands": [1]}"#),
            Err("guard consumer: a `commands` entry is not a string".to_owned())
        );
    }

    #[test]
    fn guard_aspects_need_one_mark_of_every_required_set() {
        let table = r#"{"check": [
            {"aspect": "both", "requires": [[".a"], ["tool:b"]]},
            {"aspect": "always", "requires": []},
            {"aspect": "never", "requires": [[]]}
        ], "docs": [{"aspect": "docs", "requires": [["a", "c"]]}]}"#;
        let picked = |given: &[&str], langs: &[&str]| {
            let marks = given.iter().map(|mark| (*mark).to_owned()).collect();
            guard_aspects(table, &marks, langs).expect("guard inputs table")
        };
        assert_eq!(
            picked(&[".a"], &["a"]),
            (vec!["always".to_owned()], vec!["docs".to_owned()])
        );
        assert_eq!(
            picked(&[".a", "tool:b"], &[]).0,
            ["both".to_owned(), "always".to_owned()]
        );
        assert_eq!(picked(&[], &["c"]).1, ["docs".to_owned()]);
        assert_eq!(picked(&[".a"], &["b"]).1, Vec::<String>::new());
        assert_eq!(
            guard_aspects("{}", &BTreeSet::new(), &[]),
            Err("guard inputs: no `check` list".to_owned())
        );
    }

    #[test]
    fn guard_aspects_follow_the_consumer_languages() {
        let key = dx_testing::env_text("DX_GUARD_INPUTS");
        let path = dx_testing::rlocation(key.trim()).expect("guard inputs runfile");
        let table = dx_testing::read(&path);
        let picked = [(".go", "go"), (".java", "java"), (".kt", "kotlin")].map(|(mark, lang)| {
            guard_aspects(&table, &BTreeSet::from([mark.to_owned()]), &[lang])
                .expect("guard inputs table")
        });
        let family = |lang: &str, short: &str| {
            let core =
                |aspect: &str| format!("core/quality:families/core.bzl%real_{aspect}_aspect");
            let own =
                |aspect: &str| format!("{lang}/private/quality:{short}.bzl%real_{aspect}_aspect");
            let check = vec![
                core("format"),
                own(&format!("{short}_format")),
                core("lint"),
                "core/quality:families/text.bzl%real_text_lint_aspect".to_owned(),
                own(&format!("{short}_lint")),
                core("typecheck"),
                own(&format!("{short}_typecheck")),
            ];
            let documented = vec![
                "tools/docs:aspect.bzl%real_docs_aspect".to_owned(),
                format!("tools/docs/{short}:aspect.bzl%real_{short}_docs_aspect"),
            ];
            (check, documented)
        };
        assert_eq!(
            picked,
            [
                family("go", "go"),
                family("java", "jvm"),
                family("kotlin", "kotlin"),
            ]
        );
        let plain = [
            (&[".mod", "tool:modfmt"], "go_module", "format"),
            (&[".ipynb", "tool:ruff"], "jupyter", "lint"),
            (&[".pkl", "tool:pkl_lsp"], "pkl", "lint"),
        ];
        for (marks, member, capability) in plain {
            let present = marks.iter().map(|mark| (*mark).to_owned()).collect();
            let (check, _) = guard_aspects(&table, &present, &[]).expect("guard inputs table");
            let aspect =
                format!("core/quality:families/{member}.bzl%real_{member}_{capability}_aspect");
            assert!(check.contains(&aspect), "{marks:?}: {check:?}");
        }
    }

    #[test]
    fn java_docs_list_scala_and_kotlin_as_foreign() {
        assert_eq!(
            DOCS_FOREIGN
                .iter()
                .find(|(lang, _)| *lang == "java")
                .map(|(_, fragments)| *fragments),
            Some(&["scala", "dokka", "kotlin"][..])
        );
    }

    fn launchers() -> BTreeMap<String, BTreeSet<String>> {
        BTreeMap::from([
            (
                "@@rules_dx+//t:detekt".to_owned(),
                BTreeSet::from(["java_binary rule @@rules_dx+//t:detekt (abc)".to_owned()]),
            ),
            (
                "@@rules_dx+//t:javac_check".to_owned(),
                BTreeSet::from(["java_binary rule @@rules_dx+//t:javac_check (abc)".to_owned()]),
            ),
            (
                "@@rules_dx+//cli/cli:dx".to_owned(),
                BTreeSet::from(["rust_binary rule @@rules_dx+//cli/cli:dx (abc)".to_owned()]),
            ),
        ])
    }

    #[test]
    fn lazy_repo_lines_need_a_language_and_a_reason() {
        drop(lazy_repos("rules_kotlin+ kotlin\n").unwrap_err());
        drop(lazy_repos("rules_kotlin+  # no language\n").unwrap_err());
        drop(lazy_repos("@@rules_kotlin+ kotlin  # apparent\n").unwrap_err());
        drop(lazy_repos("rules_kotlin+ kotlin  # a\nrules_kotlin+ java  # b\n").unwrap_err());
    }

    #[test]
    fn only_rules_dx_compiled_binaries_count() {
        let cquery = "\
    rust_binary rule @@rules_dx+//cli/cli:dx (abc)
    go_binary rule @@rules_dx++dx_gazelle+dx_gazelle//:gazelle (exec)
    native_binary rule @@rules_dx++dx_prebuilt+dx_prebuilt//:selene_linux_x86_64 (abc)
    sh_binary rule @@rules_dx+//tools:stub (abc)
    go_binary rule @@rules_go+//go/tools/builders:builder (exec)
    go_library rule @@rules_dx+//gazelle/go:go (abc)
    rust_binary rule @@rules_rs++crate+dx_crates__anyhow-1.0.104//:_bs_ (abc)
    java_binary rule @@rules_dx++dx_prebuilt+dx_prebuilt//:javac_check (exec)
    java_binary rule @@rules_dx+//java/private/quality/tools/javac_check:javac_check_upstream (exec)
    source file @@rules_dx+//cli/cli:main.rs (null)
    ";
        let found = compiled_binaries(cquery);
        assert_eq!(
            found.keys().cloned().collect::<Vec<_>>(),
            [
                "@@rules_dx++dx_gazelle+dx_gazelle//:gazelle",
                "@@rules_dx+//cli/cli:dx",
                "@@rules_dx+//java/private/quality/tools/javac_check:javac_check_upstream",
            ]
        );
        let allowed = BTreeSet::from([
            "@@rules_dx+//cli/cli:dx".to_owned(),
            "@@rules_dx+//gone:tool".to_owned(),
        ]);
        assert_eq!(
            problems(&found, &allowed),
            [
                "compiles go_binary rule @@rules_dx++dx_gazelle+dx_gazelle//:gazelle (exec)",
                "compiles java_binary rule @@rules_dx+//java/private/quality/tools/javac_check:javac_check_upstream (exec)",
                "no longer compiled, remove it from the allowlist: @@rules_dx+//gone:tool",
            ]
        );
    }

    #[test]
    fn recorded_inputs_keep_rules_dx_files_dirs_and_trees() {
        let marker = "FILE:@@rules_dx+//lang.json 4cb0\n\
                      FILE:@@rules_dx+//go/tests/repo DIR\n\
                      FILE:@@rules_dx+//gone.bzl ENOENT\n\
                      DIRTREE:@@rules_dx+//cc/vendor 5538\n\
                      FILE:@@rules_go+//go/def.bzl 868a\n\
                      ENV:DX_HOME /home\n";
        let lock =
            "\"recordedInputs\": [\"FILE:@@rules_dx+//pins.json 1c59\", \"REPO_MAPPING:,a b\"]";
        assert_eq!(
            recorded_rules_dx_inputs(&format!("{marker}{lock}")),
            BTreeMap::from([
                ("cc/vendor".to_owned(), Recorded::Tree),
                ("go/tests/repo".to_owned(), Recorded::Dir),
                ("lang.json".to_owned(), Recorded::File),
                ("pins.json".to_owned(), Recorded::File),
            ])
        );
    }

    #[test]
    fn release_keys_map_to_platforms_constraints() {
        assert_eq!(release_platform("linux_x86_64"), Some(("linux", "x86_64")));
        assert_eq!(
            release_platform("windows_arm64"),
            Some(("windows", "aarch64"))
        );
        assert_eq!(release_platform("any"), None);
        assert_eq!(
            target_repo("runtime", "macos_arm64").as_deref(),
            Some("rules_dx++dx_prebuilt+dx_runtime_prebuilt_macos_aarch64")
        );
    }

    #[test]
    fn rule_set_repos_drop_their_binaries_only() {
        let mut found = compiled_binaries(
            "\
scala_binary rule @@rules_dx++dx_pins+rules_scala//src/java/io/bazel/rulesscala/exe:exe (exec)
rust_binary rule @@rules_dx++dx_pins+dx_selene_src//:selene (exec)
rust_binary rule @@rules_dx+//cli/cli:dx (abc)
",
        );
        let matched = drop_rule_set_repos(
            &mut found,
            &BTreeSet::from(["rules_dx++dx_pins+rules_scala".to_owned()]),
        );
        assert_eq!(
            matched,
            BTreeSet::from(["rules_dx++dx_pins+rules_scala".to_owned()])
        );
        assert_eq!(
            found.keys().cloned().collect::<Vec<_>>(),
            [
                "@@rules_dx++dx_pins+dx_selene_src//:selene",
                "@@rules_dx+//cli/cli:dx",
            ]
        );
    }

    #[test]
    fn rules_rs_default_toolchain_repos_are_reported() {
        let cquery = "rustfmt_toolchain rule @@rules_rs++toolchains+default_rust_toolchains//rustfmt:rustfmt_linux_x86_64 (abc)\n\
                      rustfmt_toolchain rule @@rules_rs++toolchains+dx_rust_toolchains//rustfmt:rustfmt_linux_x86_64 (abc)\n\
                      rust_toolchain rule @@rules_rs++toolchains+default_rust_toolchains//rustc:default_linux_x86_64_1_92_0_rust_toolchain (abc)\n";
        assert_eq!(
            upstream_rust_repos(cquery),
            [
                "resolves rules_rs's default toolchain instead of the rules_dx hub: @@rules_rs++toolchains+default_rust_toolchains",
            ]
        );
    }

    #[test]
    fn stale_and_unlisted_split_the_problems() {
        let found = BTreeMap::from([(
            "@@rules_dx+//a:b".to_owned(),
            BTreeSet::from(["rust_binary rule @@rules_dx+//a:b (abc)".to_owned()]),
        )]);
        let allowed = BTreeSet::from(["@@rules_dx+//gone:tool".to_owned()]);
        assert_eq!(
            unlisted(&found, &allowed),
            ["compiles rust_binary rule @@rules_dx+//a:b (abc)"]
        );
        assert_eq!(
            stale(&found, &allowed),
            ["no longer compiled, remove it from the allowlist: @@rules_dx+//gone:tool"]
        );
    }

    #[test]
    fn stub_url_has_three_slashes_before_a_drive() {
        assert_eq!(
            stub_url(Path::new(r"C:\t\stubs\go")),
            "file:///C:/t/stubs/go"
        );
        assert_eq!(
            stub_url(Path::new(r"C:/t/_tmp\stubs\go")),
            "file:///C:/t/_tmp/stubs/go"
        );
        assert_eq!(stub_url(Path::new("/opt/stubs/go")), "file:///opt/stubs/go");
    }

    #[test]
    fn the_lazy_repos_file_parses() {
        let lazy = lazy_repos(include_str!("lazy_repos.txt")).expect("parses");
        assert!(lazy.contains_key("rules_flutter+"));
    }

    fn some_linters() -> BTreeMap<String, String> {
        linters(
            r#"{"capnp": "@dx_prebuilt//:capnp", "clippy": "", "gofumpt": "@dx_prebuilt//:dx_gofumpt",
                "ty": "@dx_tools//:ty", "typos": "@dx_tools//:typos"}"#,
        )
        .expect("parses")
    }

    fn repo_set(repos: &[&str]) -> BTreeSet<String> {
        repos.iter().map(|&repo| repo.to_owned()).collect()
    }

    #[test]
    fn linter_repos_hold_the_name_of_a_linter_as_whole_words() {
        let found = linter_repos(
            &repo_set(&[
                "rules_clippy+",
                "rules_dx++dx_prebuilt+dx_go_prebuilt_linux_x86_64",
                "rules_dx++dx_tools+dx_tools",
                "rules_dx++dx_tools+dx_typos_linux_x86_64",
                "rules_dx++dx_tools+jvm_type_linux",
                "rules_rs++crate+dx_crates__typos-1.0.0",
                "rules_rs++toolchains+clippy_linux_x86_64_1_99_1",
                "typos",
            ]),
            &some_linters(),
            &["dx_gofumpt"],
        );
        assert_eq!(
            found,
            BTreeMap::from([
                (
                    "clippy".to_owned(),
                    repo_set(&["rules_rs++toolchains+clippy_linux_x86_64_1_99_1"])
                ),
                (
                    "gofumpt".to_owned(),
                    repo_set(&["rules_dx++dx_prebuilt+dx_go_prebuilt_linux_x86_64"])
                ),
                (
                    "typos".to_owned(),
                    repo_set(&["rules_dx++dx_tools+dx_typos_linux_x86_64"])
                ),
            ])
        );
    }

    #[test]
    fn an_npm_scope_is_a_linter_only_by_its_whole_name() {
        let registry =
            linters(r#"{"eslint": "", "graphql_eslint": "", "redocly": ""}"#).expect("parses");
        let repos = [
            "aspect_rules_js++npm+dx_npm_tools__at_graphql-eslint_eslint-plugin__4.4.0",
            "aspect_rules_js++npm+dx_npm_tools__at_redocly_cli__2.0.0",
            "aspect_rules_js++npm+dx_npm_tools__eslint__10.0.0",
        ];
        let mut fetched = repo_set(&repos);
        let _new = fetched.insert(
            "aspect_rules_js++npm+dx_npm_tools__at_typescript-eslint_types__8.75.0".to_owned(),
        );
        let found = linter_repos(&fetched, &registry, &[]);
        assert_eq!(
            found,
            BTreeMap::from([
                ("eslint".to_owned(), repo_set(&[repos[0], repos[2]])),
                ("graphql_eslint".to_owned(), repo_set(&repos[..1])),
                ("redocly".to_owned(), repo_set(&repos[1..2])),
            ])
        );
    }

    #[test]
    fn linters_need_an_entry() {
        assert_eq!(
            linters("{}"),
            Err("linters.json names no linter".to_owned())
        );
    }

    #[test]
    fn a_plain_build_names_each_linter_repository_it_fetches() {
        let found = BTreeMap::from([(
            "typos".to_owned(),
            repo_set(&["rules_dx++dx_tools+dx_typos_linux_x86_64"]),
        )]);
        assert_eq!(
            fetched_linter_problems("bazel build //...", &found),
            [
                "`bazel build //...` fetches @@rules_dx++dx_tools+dx_typos_linux_x86_64 of the linter typos"
            ]
        );
    }

    #[test]
    fn a_repository_of_a_check_needs_a_linter_of_the_language() {
        let classes = LinterClasses::parse(
            r#"{"languages": {"go": ["go"]},
                "linters": {"actionlint": {"lint": ["github_workflow"]}, "gofumpt": {"format": ["go"]}, "modfmt": {"format": ["go_module"]}}}"#,
        )
        .expect("parses");
        let go = "rules_dx++dx_prebuilt+dx_go_prebuilt_linux_x86_64";
        let foreign = "rules_dx++dx_tools+dx_actionlint_linux_x86_64";
        let found = BTreeMap::from([
            ("actionlint".to_owned(), repo_set(&[foreign])),
            ("gofumpt".to_owned(), repo_set(&[go])),
            ("modfmt".to_owned(), repo_set(&[go])),
        ]);
        assert_eq!(
            classes.foreign_linter_problems("go", &found),
            Ok(vec![format!(
                "the go checks fetch @@{foreign}, but actionlint checks no go file"
            )])
        );
        let _unknown = classes
            .foreign_linter_problems("cobol", &found)
            .expect_err("no such language");
        assert_eq!(classes.serves("go", "format", &found), Ok(true));
        assert_eq!(classes.serves("go", "lint", &found), Ok(false));
        assert_eq!(classes.serves("go", "format", &BTreeMap::new()), Ok(false));
        let _unserved = classes
            .serves("cobol", "format", &found)
            .expect_err("no such language");
        let _incomplete = LinterClasses::parse("{}").expect_err("no table");
    }

    #[test]
    fn a_reached_hub_linter_needs_a_repository_with_its_name() {
        let reached = "alias rule @@rules_dx++dx_tools+dx_tools//:typos (abc)\n";
        let found = BTreeMap::from([(
            "typos".to_owned(),
            repo_set(&["rules_dx++dx_tools+dx_typos_linux_x86_64"]),
        )]);
        assert_eq!(
            unrecognized_linters(reached, &some_linters(), &found),
            Vec::<String>::new()
        );
        assert_eq!(
            unrecognized_linters(reached, &some_linters(), &BTreeMap::new()),
            ["the check aspects reach typos, but no fetched repository has its name"]
        );
        assert_eq!(
            unrecognized_linters("", &some_linters(), &found),
            ["the check aspects reach no linter of @dx_tools//:"]
        );
    }

    #[test]
    fn the_stub_bundle_holds_the_main_script_of_the_tool() {
        let tools = bundle_tools("ansible_lint_tool ansible_lint\n").expect("parses");
        let archive = stub_bundle(&tools[0]).expect("writes");
        let mut names = Vec::new();
        dx_archive::visit(
            Cursor::new(archive),
            dx_archive::Format::TarGz,
            dx_archive::Limits::default(),
            |name, _, _| {
                names.push(name.to_owned());
                Ok(())
            },
        )
        .expect("reads");
        assert_eq!(names, ["site-packages/ansible_lint_main.py"]);
    }

    #[test]
    fn the_target_guard_splits_each_tool_over_its_keys() {
        let bzl = target_guard_bzl("@rules_dx");
        assert_eq!(
            bzl,
            "_PLATFORMS = Label(\"@rules_dx//tools/platforms:BUILD.bazel\")\n\
             \n\
             def _platforms_impl(_settings, attr):\n    return {key: {\"//command_line_option:platforms\": [str(_PLATFORMS.same_package_label(key))]} for key in attr.keys}\n\
             \n\
             _platforms = transition(\n    implementation = _platforms_impl,\n    inputs = [],\n    outputs = [\"//command_line_option:platforms\"],\n)\n\
             \n\
             def _root_impl(_ctx):\n    return []\n\
             \n\
             target_root = rule(\n    implementation = _root_impl,\n    attrs = {\n        \"keys\": attr.string_list(),\n        \"deps\": attr.label_list(cfg = _platforms, allow_files = True),\n    },\n)\n"
        );
        let roots = [TargetRoot {
            keys: vec!["linux_x86_64".to_owned(), "windows_arm64".to_owned()],
            targets: vec!["@@rules_dx++dx_prebuilt+dx_prebuilt//:runtime".to_owned()],
            tool: "runtime".to_owned(),
        }];
        assert_eq!(
            target_guard_build(&roots),
            "load(\":defs.bzl\", \"target_root\")\n\
             \n\
             target_root(\n    name = \"runtime\",\n    testonly = True,\n    keys = [\n        \"linux_x86_64\",\n        \"windows_arm64\",\n    ],\n    deps = [\n        \"@@rules_dx++dx_prebuilt+dx_prebuilt//:runtime\",\n    ],\n)\n\
             \n\
             filegroup(\n    name = \"targets\",\n    testonly = True,\n    srcs = [\n        \":runtime\",\n    ],\n)\n"
        );
        let cquery = "native_binary rule @@rules_dx++dx_prebuilt+dx_prebuilt//:runtime_linux_x86_64 (abc)\n\
                      source file @@rules_dx++dx_prebuilt+dx_runtime_prebuilt_linux_x86_64//file:runtime (null)\n";
        assert_eq!(
            missing_target_repos(cquery, &roots),
            [
                "runtime on windows_arm64 does not select @@rules_dx++dx_prebuilt+dx_runtime_prebuilt_windows_aarch64"
            ]
        );
    }

    #[test]
    fn the_wrapper_carries_each_aspect_on_its_deps() {
        let bzl = wrapper_bzl(
            &[
                "java/private/quality:jvm.bzl%real_jvm_lint_aspect".to_owned(),
                "go/private/quality:go.bzl%real_go_lint_aspect".to_owned(),
                "java/private/quality:jvm.bzl%real_jvm_typecheck_aspect".to_owned(),
            ],
            &[
                "tools/docs/go:aspect.bzl%real_go_docs_aspect".to_owned(),
                "tools/docs:aspect.bzl%real_docs_aspect".to_owned(),
            ],
        );
        assert_eq!(
            bzl,
            format!(
                "{WRAPPER_DOC}\n\n\
                 load(\"//go/private/quality:go.bzl\", _real_go_lint_aspect = \"real_go_lint_aspect\")\n\
                 load(\"//java/private/quality:jvm.bzl\", _real_jvm_lint_aspect = \"real_jvm_lint_aspect\", _real_jvm_typecheck_aspect = \"real_jvm_typecheck_aspect\")\n\
                 load(\"//tools/docs:aspect.bzl\", _real_docs_aspect = \"real_docs_aspect\")\n\
                 load(\"//tools/docs/go:aspect.bzl\", _real_go_docs_aspect = \"real_go_docs_aspect\")\n\
                 \n\
                 visibility(\"public\")\n\
                 \n\
                 def _root_impl(_ctx):\n    return []\n\
                 \n\
                 check_root = rule(\n    implementation = _root_impl,\n    doc = \"Runs the check aspects of the guard's languages on `deps`.\",\n    attrs = {{\"deps\": attr.label_list(doc = \"Targets the aspects visit.\", aspects = [_real_jvm_lint_aspect, _real_go_lint_aspect, _real_jvm_typecheck_aspect])}},\n)\n\
                 \n\
                 docs_root = rule(\n    implementation = _root_impl,\n    doc = \"Runs the docs aspects of the guard's languages on `deps`.\",\n    attrs = {{\"deps\": attr.label_list(doc = \"Targets the aspects visit.\", aspects = [_real_go_docs_aspect, _real_docs_aspect])}},\n)\n"
            )
        );
        assert_eq!(
            wrapper_build(&["//a:b"]),
            "load(\"@rules_dx//core/quality/testdata:prebuilt_guard.bzl\", \"check_root\", \"docs_root\")\n\
             \n\
             check_root(\n    name = \"check\",\n    testonly = True,\n    deps = [\n        \"//a:b\",\n    ],\n)\n\
             \n\
             docs_root(\n    name = \"docs\",\n    testonly = True,\n    deps = [\n        \"//a:b\",\n    ],\n)\n"
        );
    }
}
