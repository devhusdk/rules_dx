use super::packages_argv;
use super::records::json_records;
use crate::resolve::graph_cache::loads_query;
use crate::resolve::{QueryResult, QueryRunner};
use alloc::collections::{BTreeMap, BTreeSet};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::io::{self, Write as _};
use std::path::Path;
use std::time::Duration;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GraphTiming {
    pub closure: Duration,
    pub query: Duration,
    pub rounds: usize,
    pub unfetched: usize,
}

pub(crate) struct Completed {
    pub(crate) described: bool,
    pub(crate) result: QueryResult,
    pub(crate) rounds: usize,
    pub(crate) unfetched: usize,
}

struct Definitions {
    apparent: HashMap<String, Vec<String>>,
    canonical: HashMap<String, String>,
    labels: HashMap<String, Vec<String>>,
}

impl Definitions {
    fn repo_of<'a>(&'a self, label: &'a str) -> Option<&'a str> {
        let (repo, _) = label.split_once("//")?;
        match repo.strip_prefix("@@") {
            Some(canonical) => Some(canonical),
            None if repo.is_empty() => Some(""),
            None => self
                .canonical
                .get(repo.strip_prefix('@')?)
                .map(String::as_str),
        }
    }

    fn forms(&self, label: &str) -> Vec<String> {
        if let Some(main) = label.strip_prefix("@@//") {
            return vec![format!("//{main}")];
        }
        let Some((repo, rest)) = label
            .strip_prefix("@@")
            .and_then(|tail| tail.split_once("//"))
        else {
            return vec![label.to_owned()];
        };
        core::iter::once(label.to_owned())
            .chain(
                self.apparent
                    .get(repo)
                    .into_iter()
                    .flatten()
                    .map(|name| format!("@{name}//{rest}")),
            )
            .collect()
    }
}

pub(crate) fn unfetched_repos(stderr: &str) -> BTreeSet<String> {
    let mut repos = BTreeSet::new();
    for line in stderr.lines().filter(|line| line.starts_with("ERROR: ")) {
        for (marker, end) in [
            ("no such package '@@", "//"),
            ("fetch of repository '", "'"),
        ] {
            if let Some(repo) = line
                .split_once(marker)
                .and_then(|(_, tail)| tail.split_once(end))
                .map(|(repo, _)| repo)
                .filter(|repo| !repo.is_empty())
            {
                let _inserted = repos.insert(repo.to_owned());
            }
        }
    }
    repos
}

fn launcher_head(argv: &[String]) -> Option<&[String]> {
    let verb = argv.iter().position(|arg| arg == "query")?;
    argv.get(..verb)
}

fn mod_output(
    runner: &dyn QueryRunner,
    head: &[String],
    command: &[&str],
    cwd: &Path,
) -> io::Result<Option<String>> {
    let mut argv = head.to_vec();
    argv.push("mod".to_owned());
    argv.extend(command.iter().map(|arg| (*arg).to_owned()));
    let result = runner.run_query(&argv, cwd)?;
    Ok(String::from_utf8(result.stdout)
        .ok()
        .filter(|_| result.code == Some(0i32)))
}

fn labels_in(value: &Value, out: &mut Vec<String>) {
    match value {
        Value::String(text) if text.starts_with("//") || text.starts_with('@') => {
            out.push(text.clone());
        }
        Value::Array(items) => items.iter().for_each(|item| labels_in(item, out)),
        Value::Object(fields) => fields
            .iter()
            .filter(|(key, _)| !matches!(key.as_str(), "name" | "type"))
            .for_each(|(_, item)| labels_in(item, out)),
        _ => {}
    }
}

fn definitions(
    runner: &dyn QueryRunner,
    head: &[String],
    cwd: &Path,
) -> io::Result<Option<Definitions>> {
    let Some(mapping) = mod_output(runner, head, &["dump_repo_mapping", ""], cwd)? else {
        return Ok(None);
    };
    let Some(repos) = mod_output(
        runner,
        head,
        &["show_repo", "--all_repos", "--output=streamed_jsonproto"],
        cwd,
    )?
    else {
        return Ok(None);
    };
    let Ok(Value::Object(mapping)) = serde_json::from_str::<Value>(&mapping) else {
        return Ok(None);
    };
    let mut canonical: HashMap<String, String> = HashMap::new();
    let mut apparent: HashMap<String, Vec<String>> = HashMap::new();
    for (name, repo) in mapping {
        if let Some(repo) = repo.as_str() {
            apparent
                .entry(repo.to_owned())
                .or_default()
                .push(name.clone());
            let _previous = canonical.insert(name, repo.to_owned());
        }
    }
    let mut labels = HashMap::new();
    for line in repos.lines().filter(|line| !line.trim().is_empty()) {
        let Ok(repo) = serde_json::from_str::<Value>(line) else {
            return Ok(None);
        };
        let Some(name) = repo.get("canonicalName").and_then(Value::as_str) else {
            continue;
        };
        let mut found = Vec::new();
        for attribute in repo
            .get("attribute")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter(|attribute| {
                attribute
                    .get("type")
                    .and_then(Value::as_str)
                    .is_some_and(|kind| kind.starts_with("LABEL"))
            })
        {
            labels_in(attribute, &mut found);
        }
        found.extend(
            repo.get("repoRuleBzlLabel")
                .and_then(Value::as_str)
                .map(str::to_owned),
        );
        let _previous = labels.insert(name.to_owned(), found);
    }
    Ok(Some(Definitions {
        apparent,
        canonical,
        labels,
    }))
}

#[derive(Default)]
struct Known {
    nodes: HashSet<String>,
    referenced: BTreeMap<String, BTreeSet<String>>,
    repos: HashSet<String>,
}

impl Known {
    fn add(&mut self, text: &str, defs: &Definitions) -> Option<()> {
        for record in json_records(text)? {
            if let Some(repo) = defs.repo_of(&record.name) {
                let _inserted = self.repos.insert(repo.to_owned());
            }
            for input in record.inputs.iter().filter(|input| input.starts_with('@')) {
                if let Some(repo) = defs.repo_of(input) {
                    let _inserted = self
                        .referenced
                        .entry(repo.to_owned())
                        .or_default()
                        .insert(input.to_string());
                }
            }
            self.nodes.extend(record.produced);
            let _inserted = self.nodes.insert(record.name);
        }
        Some(())
    }
}

fn quoted_set(labels: &BTreeSet<String>) -> String {
    let quoted: Vec<String> = labels
        .iter()
        .map(|label| dx_codegen::quote_label(label))
        .collect();
    format!("set({})", quoted.join(" "))
}

pub(crate) fn complete(
    runner: &dyn QueryRunner,
    argv: &[String],
    cwd: &Path,
    mut result: QueryResult,
    asked: &[String],
) -> io::Result<Completed> {
    let mut unfetched = unfetched_repos(&String::from_utf8_lossy(&result.stderr));
    let unchanged = |kept| Completed {
        described: true,
        result: kept,
        rounds: 0,
        unfetched: 0,
    };
    if unfetched.is_empty() {
        return Ok(unchanged(result));
    }
    let defs = match launcher_head(argv) {
        Some(head) => definitions(runner, head, cwd)?,
        None => None,
    };
    let Some(defs) = defs else {
        return Ok(Completed {
            described: false,
            ..unchanged(result)
        });
    };
    let mut known = Known::default();
    let parsed = core::str::from_utf8(&result.stdout)
        .ok()
        .and_then(|text| known.add(text, &defs));
    if parsed.is_none() {
        return Ok(unchanged(result));
    }
    for label in asked {
        if let Some(repo) = defs.repo_of(label) {
            let _inserted = known
                .referenced
                .entry(repo.to_owned())
                .or_default()
                .insert(label.clone());
        }
    }
    let mut queried: HashSet<String> = HashSet::new();
    let mut rounds = 0usize;
    loop {
        let missing: Vec<&String> = unfetched
            .iter()
            .filter(|repo| !known.repos.contains(*repo))
            .collect();
        let wanted: BTreeSet<String> = missing
            .iter()
            .filter(|repo| known.referenced.contains_key(**repo))
            .filter_map(|repo| defs.labels.get(*repo))
            .flatten()
            .flat_map(|label| defs.forms(label))
            .filter(|label| {
                label.starts_with('@')
                    && !known.nodes.contains(label)
                    && !queried.contains(label)
                    && defs
                        .repo_of(label)
                        .is_some_and(|repo| !unfetched.contains(repo))
            })
            .collect();
        if wanted.is_empty() {
            break;
        }
        queried.extend(wanted.iter().cloned());
        let mut file = tempfile::NamedTempFile::new()?;
        file.write_all(loads_query(&format!("deps({})", quoted_set(&wanted))).as_bytes())?;
        let round = runner.run_query(&packages_argv(argv, file.path()), cwd)?;
        rounds = rounds.saturating_add(1);
        let Some(text) = core::str::from_utf8(&round.stdout)
            .ok()
            .filter(|text| known.add(text, &defs).is_some())
        else {
            return Ok(Completed {
                described: false,
                ..unchanged(result)
            });
        };
        unfetched.extend(unfetched_repos(&String::from_utf8_lossy(&round.stderr)));
        result.stdout.extend_from_slice(text.as_bytes());
        result.stderr.extend_from_slice(&round.stderr);
    }
    let missing: BTreeSet<&String> = unfetched
        .iter()
        .filter(|repo| !known.repos.contains(*repo))
        .collect();
    for repo in &missing {
        let inputs: Vec<String> = defs
            .labels
            .get(*repo)
            .into_iter()
            .flatten()
            .flat_map(|label| defs.forms(label))
            .collect();
        for label in known.referenced.get(*repo).into_iter().flatten() {
            let line = json!({"type": "RULE", "rule": {"name": label, "ruleInput": inputs}});
            if !result.stdout.ends_with(b"\n") && !result.stdout.is_empty() {
                result.stdout.push(b'\n');
            }
            result.stdout.extend_from_slice(line.to_string().as_bytes());
            result.stdout.push(b'\n');
        }
    }
    Ok(Completed {
        described: true,
        result,
        rounds,
        unfetched: missing.len(),
    })
}
