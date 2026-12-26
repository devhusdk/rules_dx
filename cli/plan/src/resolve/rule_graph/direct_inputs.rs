use super::offline::OFFLINE_FLAG;
use super::probe::Probe;
use super::records::{Edges, Graph, parse_graph, parse_inputs};
use super::scope::{is_pattern, matches_scope};
use super::unloaded::LoadErrors;
use crate::resolve::exclude::{covered, query_set};
use crate::resolve::{QueryFailure, QueryRunner, ResolveError, ResolvedScope};
use alloc::collections::{BTreeMap, BTreeSet, VecDeque};
use dx_path::label::{Label, Repo};
use dx_path::pattern::pattern_covers;
use dx_process::SettinglessVerb;
use std::collections::{HashMap, HashSet};
use std::path::Path;

const FLAGS: [&str; 6] = [
    "--output=streamed_jsonproto",
    "--proto:output_rule_attrs=tags",
    "--noproto:default_values",
    "--noproto:locations",
    "--noproto:instantiation_stack",
    "--",
];

const LOCAL_FLAGS: [&str; 3] = ["--keep_going", OFFLINE_FLAG, "--aspect_deps=precise"];

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum UsedRepositoriesError {
    #[error(
        "Bazel cannot load what the scope needs without a download of {}",
        repositories.join(" ")
    )]
    DownloadNeeded {
        excluded: Vec<String>,
        repositories: Vec<String>,
    },
    #[error("{} did not load: {failure}", packages.join(" "))]
    NotLoaded {
        failure: Box<ResolveError>,
        packages: Vec<String>,
    },
    #[error(transparent)]
    Query(#[from] ResolveError),
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct UsedRepositories {
    pub empty_scopes: Vec<String>,
    pub found: BTreeMap<String, String>,
    pub locked_scopes: Vec<String>,
    pub unread: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Visit {
    Inside,
    Locked,
    LockedRecord,
    Pass,
    Record,
    Stop,
}

impl Visit {
    const fn is_found(self) -> bool {
        matches!(
            self,
            Self::Locked | Self::LockedRecord | Self::Record | Self::Stop
        )
    }

    const fn is_locked(self) -> bool {
        matches!(self, Self::Locked | Self::LockedRecord)
    }

    const fn needs_download(self) -> bool {
        matches!(self, Self::LockedRecord | Self::Pass | Self::Record)
    }
}

#[inline]
pub fn used_repositories(
    workspace: &Path,
    runner: &dyn QueryRunner,
    startup_options: &[String],
    scope: &ResolvedScope,
    visit: &dyn Fn(&str, &str) -> Visit,
) -> Result<UsedRepositories, UsedRepositoriesError> {
    let expression = format!("deps({})", query_set(scope));
    let mut argv = dx_process::settingless_argv(SettinglessVerb::Query, startup_options);
    argv.extend(
        LOCAL_FLAGS
            .iter()
            .chain(&FLAGS)
            .map(|flag| (*flag).to_owned()),
    );
    argv.push(expression.clone());
    let result = ResolveError::run_partial(runner, &argv, workspace, &expression)?;
    let failure = ResolveError::query(&expression, QueryFailure::exited(&result, workspace));
    let errors = (result.code != Some(0i32)).then(|| LoadErrors::read(workspace, &result.stderr));
    let probe = Probe {
        runner,
        startup_options,
        workspace,
    };
    let load = Load::of_scope(errors, failure, scope, &probe)?;
    let graph = parse_graph(&result.stdout, &expression)?;
    let walk = Walk::over(&graph);
    let mut empty_scopes = Vec::new();
    let mut starts = BTreeMap::new();
    for target in &scope.targets {
        let mut found = walk.matching(&whole_label(target));
        if !scope.kept.contains(target) {
            found.retain(|name| !covered(&scope.excluded, name));
        }
        if found.is_empty() {
            empty_scopes.push(target.clone());
        } else {
            let _same = starts.insert(target, found);
        }
    }
    let reached = walk.from(starts.values().flatten().copied().collect(), visit);
    load.check_packages(|package| reached.packages.contains(package))?;
    let unread = match load.errors {
        Some(ref load_errors) => {
            load.check_missing(load_errors, &reached.missing)?;
            reached.unread
        }
        None => BTreeMap::new(),
    };
    Ok(UsedRepositories {
        empty_scopes,
        locked_scopes: starts
            .into_iter()
            .filter(|(_, names)| names.iter().any(|name| reached.locked.contains(name)))
            .map(|(target, _)| target.clone())
            .collect(),
        found: reached.found,
        unread,
    })
}

pub(super) struct Load<'scope> {
    errors: Option<LoadErrors>,
    failure: ResolveError,
    scope: &'scope ResolvedScope,
}

impl<'scope> Load<'scope> {
    pub(super) fn of_scope(
        mut errors: Option<LoadErrors>,
        failure: ResolveError,
        scope: &'scope ResolvedScope,
        probe: &Probe<'_>,
    ) -> Result<Self, UsedRepositoriesError> {
        if errors.as_ref().is_some_and(|found| found.is_unexplained) {
            return Err(UsedRepositoriesError::Query(failure));
        }
        if let Some(found) = errors.as_mut() {
            probe.attribute(found, scope)?;
        }
        let load = Self {
            errors,
            failure,
            scope,
        };
        load.check_scopes()?;
        Ok(load)
    }

    pub(super) fn is_broken(&self, package: &str) -> bool {
        self.errors
            .as_ref()
            .is_some_and(|errors| errors.broken.contains_key(package))
    }

    pub(super) fn excluded_folders(&self) -> Vec<String> {
        self.folders_with(self.errors.iter().flat_map(|errors| errors.broken.keys()))
    }

    fn folders_with<'package>(
        &self,
        packages: impl Iterator<Item = &'package String>,
    ) -> Vec<String> {
        let labels: Vec<String> = packages.map(|package| build_label(package)).collect();
        self.scope
            .excluded
            .iter()
            .filter(|folder| labels.iter().any(|label| pattern_covers(folder, label)))
            .cloned()
            .collect()
    }

    fn folders_to_fetch<'entry>(
        &self,
        broken: impl Iterator<Item = (&'entry String, &'entry BTreeSet<String>)>,
    ) -> Vec<String> {
        self.folders_with(
            broken
                .filter(|entry| !entry.1.is_empty())
                .map(|entry| entry.0),
        )
    }

    fn check_scopes(&self) -> Result<(), UsedRepositoriesError> {
        let scope = self.scope;
        if let Some(errors) = &self.errors
            && !errors.scope_downloads.is_empty()
        {
            return Err(download_needed(
                &errors.scope_downloads,
                self.folders_to_fetch(errors.broken.iter()),
            ));
        }
        self.check_packages(|package| {
            let is_excluded = covered(&scope.excluded, &build_label(package));
            scope.targets.iter().any(|target| {
                (!is_excluded || scope.kept.contains(target))
                    && scope_covers(&whole_label(target), package)
            })
        })
    }

    pub(super) fn check_packages(
        &self,
        is_needed: impl Fn(&str) -> bool,
    ) -> Result<(), UsedRepositoriesError> {
        let broken: Vec<(&String, &BTreeSet<String>)> = self
            .errors
            .iter()
            .flat_map(|errors| &errors.broken)
            .filter(|entry| is_needed(entry.0))
            .collect();
        let downloads: BTreeSet<String> = broken
            .iter()
            .flat_map(|entry| entry.1.iter().cloned())
            .collect();
        if !downloads.is_empty() {
            return Err(download_needed(
                &downloads,
                self.folders_to_fetch(broken.iter().copied()),
            ));
        }
        if broken.is_empty() {
            return Ok(());
        }
        Err(self.not_loaded(broken.iter().map(|entry| entry.0.as_str())))
    }

    fn check_missing(
        &self,
        errors: &LoadErrors,
        missing: &BTreeMap<&str, &str>,
    ) -> Result<(), UsedRepositoriesError> {
        for (input, user) in missing {
            let Some(label) = Label::parse(input) else {
                continue;
            };
            if errors.proves_absent(&label, input) {
                continue;
            }
            return Err(match errors.user_downloads.get(*user) {
                Some(downloads) if !downloads.is_empty() => download_needed(downloads, Vec::new()),
                Some(_) | None => self.not_loaded(core::iter::once(label.package)),
            });
        }
        Ok(())
    }

    fn not_loaded<'package>(
        &self,
        packages: impl Iterator<Item = &'package str>,
    ) -> UsedRepositoriesError {
        UsedRepositoriesError::NotLoaded {
            failure: Box::new(self.failure.clone()),
            packages: packages.map(|package| format!("//{package}")).collect(),
        }
    }
}

fn build_label(package: &str) -> String {
    format!("//{package}:BUILD")
}

fn download_needed(
    repositories: &BTreeSet<String>,
    excluded: Vec<String>,
) -> UsedRepositoriesError {
    UsedRepositoriesError::DownloadNeeded {
        excluded,
        repositories: repositories
            .iter()
            .map(|repo| format!("@@{repo}"))
            .collect(),
    }
}

fn whole_label(scope: &str) -> String {
    match Label::parse(scope) {
        Some(label) if !is_pattern(scope) => {
            format!("{}//{}:{}", label.repo, label.package, label.name)
        }
        Some(_) | None => scope.to_owned(),
    }
}

fn scope_covers(scope: &str, package: &str) -> bool {
    if is_pattern(scope) {
        matches_scope(scope, &build_label(package))
    } else {
        Label::parse(scope).is_some_and(|label| label.package == package)
    }
}

#[derive(Default)]
struct Reached<'graph> {
    found: BTreeMap<String, String>,
    locked: BTreeSet<&'graph str>,
    missing: BTreeMap<&'graph str, &'graph str>,
    packages: BTreeSet<&'graph str>,
    unread: BTreeMap<String, String>,
}

struct Walk<'graph> {
    others: HashSet<&'graph str>,
    producers: HashMap<&'graph str, &'graph str>,
    rules: BTreeMap<&'graph str, &'graph Edges>,
}

impl<'graph> Walk<'graph> {
    fn over(graph: &'graph Graph) -> Self {
        Self {
            others: graph.others.iter().map(String::as_str).collect(),
            producers: graph
                .rules
                .iter()
                .flat_map(|rule| {
                    let name = rule.name.as_str();
                    rule.outputs
                        .iter()
                        .map(move |output| (output.as_str(), name))
                })
                .collect(),
            rules: graph
                .rules
                .iter()
                .map(|rule| (rule.name.as_str(), rule))
                .collect(),
        }
    }

    fn rule_of(&self, label: &str) -> Option<&'graph Edges> {
        self.rules
            .get(label)
            .or_else(|| self.rules.get(self.producers.get(label)?))
            .copied()
    }

    fn matching(&self, scope: &str) -> Vec<&'graph str> {
        if is_pattern(scope) {
            return self
                .rules
                .keys()
                .copied()
                .filter(|name| matches_scope(scope, name))
                .collect();
        }
        self.rule_of(scope)
            .map(|rule| rule.name.as_str())
            .into_iter()
            .collect()
    }

    fn from(
        &self,
        starts: BTreeSet<&'graph str>,
        visit: &dyn Fn(&str, &str) -> Visit,
    ) -> Reached<'graph> {
        let mut reached = Reached::default();
        let mut visits: HashMap<(Option<Repo<'graph>>, Repo<'graph>), Visit> = HashMap::new();
        let mut queue: VecDeque<&str> = starts.iter().copied().collect();
        let mut seen = starts;
        let mut users: HashMap<&str, Vec<&str>> = HashMap::new();
        while let Some(name) = queue.pop_front() {
            let Some(rule) = self.rules.get(name) else {
                continue;
            };
            let user = Label::parse(name).map(|label| label.repo);
            for input in &rule.inputs {
                let Some(label) = Label::parse(input) else {
                    continue;
                };
                let is_local = label.repo == Repo::Local;
                let visited = if is_local {
                    let _new = reached.packages.insert(label.package);
                    Visit::Pass
                } else {
                    *visits.entry((user, label.repo)).or_insert_with(|| {
                        let from = user.map(|repo| repo.to_string()).unwrap_or_default();
                        visit(&from, &label.repo.to_string())
                    })
                };
                if visited.is_found() {
                    let _proof = reached
                        .found
                        .entry(label.repo.to_string())
                        .or_insert_with(|| name.to_owned());
                }
                if visited.is_locked() {
                    let _new = reached.locked.insert(name);
                }
                if visited == Visit::Stop {
                    continue;
                }
                if let Some(next) = self.rule_of(input) {
                    users.entry(&next.name).or_default().push(name);
                    if seen.insert(&next.name) {
                        queue.push_back(&next.name);
                    }
                } else if !self.others.contains(input.as_str()) {
                    if is_local {
                        let _user = reached.missing.entry(input).or_insert(name);
                    } else if visited.needs_download() {
                        let _user = reached
                            .unread
                            .entry(label.repo.to_string())
                            .or_insert_with(|| name.to_owned());
                    }
                }
            }
        }
        let mut locked: Vec<&str> = reached.locked.iter().copied().collect();
        while let Some(name) = locked.pop() {
            for user in users.get(name).into_iter().flatten().copied() {
                if reached.locked.insert(user) {
                    locked.push(user);
                }
            }
        }
        reached
    }
}

#[inline]
pub fn direct_inputs(
    workspace: &Path,
    runner: &dyn QueryRunner,
    startup_options: &[String],
    expression: &str,
) -> Result<BTreeMap<String, Vec<String>>, ResolveError> {
    let mut argv = dx_process::settingless_argv(SettinglessVerb::Query, startup_options);
    argv.extend(FLAGS.map(str::to_owned));
    argv.push(expression.to_owned());
    let result = ResolveError::run(runner, &argv, workspace, expression)?;
    parse_inputs(&result.stdout, expression)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::resolve::FakeQuery;
    use crate::resolve::QueryResult;
    use dx_testing::cli::{graph_rule as rule, graph_stdout, strings};

    fn genrule(name: &str, inputs: &[&str], outputs: &[&str]) -> String {
        serde_json::json!({"type": "RULE", "rule": {
            "name": name, "ruleInput": inputs, "ruleOutput": outputs,
        }})
        .to_string()
    }

    fn source(name: &str) -> String {
        serde_json::json!({"type": "SOURCE_FILE", "sourceFile": {"name": name}}).to_string()
    }

    fn lines() -> Vec<String> {
        vec![
            rule("//app:app", &["//app:main.rs", "//app:alias"], &[]),
            source("//app:main.rs"),
            rule("//app:alias", &["//lib:lib"], &[]),
            rule(
                "//lib:lib",
                &["//lib:linux", "@@npm+react//:pkg", "//gen:out.txt"],
                &[],
            ),
            rule("//lib:linux", &["@crates//:serde"], &[]),
            genrule("//gen:gen", &["@pypi//requests"], &["//gen:out.txt"]),
            rule("//plain:plain", &["//plain:a.txt"], &[]),
            source("//plain:a.txt"),
            rule("//broken:half", &[], &[]),
            rule("//uses_broken:x", &["//broken:gone"], &[]),
            rule("//android:app", &["@rules//tools:desugar"], &[]),
            rule("@rules//tools:desugar", &["@@rules+//tools:config"], &[]),
            rule(
                "@@rules+//tools:config",
                &["@maven//:guava", "@@rules+//tools:a.txt", "@@mac+//:tool"],
                &[],
            ),
            source("@@rules+//tools:a.txt"),
            rule("@maven//:guava", &["@@inner+//:jar"], &[]),
            rule("//tool:tool", &["@@go+errors//:errors"], &[]),
            rule("@@go+errors//:errors", &["@crates//:serde"], &[]),
        ]
    }

    const RECORDED: &str = "@@go+errors";

    const WANTED: [&str; 4] = ["@@npm+react", "@crates", "@maven", "@pypi"];

    fn answer(code: i32, stderr: &str) -> QueryResult {
        QueryResult {
            code: Some(code),
            stderr: stderr.as_bytes().to_vec(),
            stdout: graph_stdout(&lines()).into_bytes(),
        }
    }

    fn scope_of(targets: &[&str]) -> ResolvedScope {
        ResolvedScope {
            excluded: Vec::new(),
            kept: Vec::new(),
            scope: dx_process::Scope::Labels(strings(targets)),
            targets: strings(targets),
        }
    }

    fn used(
        result: QueryResult,
        scopes: &[&str],
    ) -> Result<UsedRepositories, UsedRepositoriesError> {
        used_in(result, &scope_of(scopes))
    }

    fn used_in(
        result: QueryResult,
        scope: &ResolvedScope,
    ) -> Result<UsedRepositories, UsedRepositoriesError> {
        let runner = FakeQuery::new(vec![result]);
        used_repositories(
            Path::new("/w"),
            &runner,
            &[],
            scope,
            &|_, repository| match repository {
                RECORDED => Visit::Record,
                wanted if WANTED.contains(&wanted) => Visit::Stop,
                _ => Visit::Pass,
            },
        )
    }

    fn proofs(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
        pairs
            .iter()
            .map(|pair| (pair.0.to_owned(), pair.1.to_owned()))
            .collect()
    }

    #[test]
    fn a_scope_follows_every_rule_up_to_the_wanted_repositories() {
        let all = &[
            ("@@npm+react", "//lib:lib"),
            ("@crates", "//lib:linux"),
            ("@pypi", "//gen:gen"),
        ][..];
        let generated = &[("@pypi", "//gen:gen")][..];
        for (scopes, expected) in [
            (&["//app"][..], all),
            (&["//app:app"], all),
            (&["//app:all"], all),
            (&["//lib/..."], all),
            (&["//lib:linux"], &[("@crates", "//lib:linux")][..]),
            (&["//gen:out.txt"], generated),
            (&["//gen:gen", "//plain:plain"], generated),
            (&["//plain:*"], &[]),
            (
                &["//android:app"],
                &[("@maven", "@@rules+//tools:config")][..],
            ),
            (
                &["//tool:tool"],
                &[
                    ("@@go+errors", "//tool:tool"),
                    ("@crates", "@@go+errors//:errors"),
                ][..],
            ),
        ] {
            assert_eq!(
                used(answer(0, ""), scopes),
                Ok(UsedRepositories {
                    found: proofs(expected),
                    ..UsedRepositories::default()
                }),
                "{scopes:?}"
            );
        }
    }

    #[test]
    fn the_query_loads_only_what_the_scope_needs() {
        let runner = FakeQuery::new(vec![answer(0, "")]);
        let scopes = scope_of(&["//lib/...", "//app:app"]);
        let _found = used_repositories(Path::new("/w"), &runner, &[], &scopes, &|_, _| Visit::Pass)
            .expect("repositories");
        let calls = runner.calls();
        let (query, _directory) = calls.first().expect("a query");
        assert_eq!(
            query.last().map(String::as_str),
            Some("deps(set(\"//app:app\" \"//lib/...\"))")
        );
        for flag in ["--repository_disable_download", "--aspect_deps=precise"] {
            assert!(query.contains(&flag.to_owned()), "{flag}");
        }
    }

    const DISABLED: &str = "java.io.IOException: Failed to download: download is disabled.";

    fn fetch_failure(repository: &str) -> String {
        format!(
            "ERROR: /w/x.bzl:2:15: An error occurred during the fetch of repository '{repository}':\n   Traceback (most recent call last):\n\tFile \"/w/x.bzl\", line 2, column 15, in _x\nError in download: {DISABLED}\n"
        )
    }

    fn plain_and_coloured(stderr: &str) -> [String; 2] {
        [
            stderr.to_owned(),
            stderr.replace("ERROR: ", "\u{1b}[31m\u{1b}[1mERROR: \u{1b}[0m"),
        ]
    }

    #[test]
    fn a_repository_that_was_never_downloaded_is_named_as_unread() {
        let stderr = format!(
            "{}ERROR: /o/external/rules+/tools/BUILD:1:1: no such package '@@mac+//': {DISABLED} and referenced by '@@rules+//tools:config'\nERROR: Evaluation of query \"deps(x)\" failed: errors were encountered while computing transitive closure\n",
            fetch_failure("mac+")
        );
        for text in plain_and_coloured(&stderr) {
            assert_eq!(
                used(answer(3, &text), &["//android:app"]),
                Ok(UsedRepositories {
                    found: proofs(&[("@maven", "@@rules+//tools:config")]),
                    unread: proofs(&[("@@mac+", "@@rules+//tools:config")]),
                    ..UsedRepositories::default()
                })
            );
            let elsewhere = used(answer(3, &text), &["//lib:linux"]).expect("loaded");
            assert_eq!(elsewhere.unread, BTreeMap::new());
        }
    }

    enum Outcome {
        Download(&'static str),
        Loaded,
        NotLoaded(&'static str),
        Query,
    }

    #[test]
    fn a_load_error_decides_the_answer_by_what_the_scope_needs() {
        let fetch = fetch_failure("rules_x+");
        let edge = "ERROR: /w/uses_broken/BUILD.bazel:1:10: ";
        let by = "referenced by '//uses_broken:x'\n";
        let user = &["//uses_broken:x"][..];
        let cases = [
            (
                user,
                format!("{fetch}{edge}no such package '@@rules_x+//': {DISABLED} and {by}"),
                Outcome::Download("@@rules_x+"),
            ),
            (
                user,
                format!(
                    "ERROR: /w/broken/BUILD.bazel:2:1: syntax error\n{edge}no such target '//broken:gone': target 'gone' not declared in package 'broken' and {by}"
                ),
                Outcome::NotLoaded("//broken"),
            ),
            (
                user,
                format!(
                    "ERROR: /w/broken/bad.bzl:1:5: syntax error\n{edge}error loading package 'broken': compilation of module 'broken/bad.bzl' failed and {by}"
                ),
                Outcome::NotLoaded("//broken"),
            ),
            (
                user,
                format!(
                    "ERROR: Traceback (most recent call last):\n\tFile \"/w/broken/BUILD.bazel\", line 3, column 2, in <toplevel>\n\t\tx()\nError: boo\n{edge}no such target '//broken:gone': target 'gone' not declared in package 'broken' and {by}"
                ),
                Outcome::NotLoaded("//broken"),
            ),
            (
                user,
                format!("{edge}an unknown reason and {by}"),
                Outcome::NotLoaded("//broken"),
            ),
            (
                user,
                format!(
                    "{edge}no such target '//broken:gone': target 'gone' not declared in package 'broken' and {by}"
                ),
                Outcome::Loaded,
            ),
            (
                user,
                format!(
                    "{edge}no such package 'broken': BUILD file not found in any of the following directories.\n - broken and {by}"
                ),
                Outcome::Loaded,
            ),
            (
                &["//broken:half"],
                "ERROR: package contains errors: broken\nERROR: package contains errors: broken: syntax error\n".to_owned(),
                Outcome::NotLoaded("//broken"),
            ),
            (
                &["//..."],
                "ERROR: /w/broken/BUILD.bazel:1:1: error loading package 'broken': at /w/x.bzl:1:1: no such package '@@rules_x+//': download is disabled\n".to_owned(),
                Outcome::Download("@@rules_x+"),
            ),
            (
                &["//lib:linux"],
                "ERROR: package contains errors: broken\n".to_owned(),
                Outcome::Loaded,
            ),
            (
                &["//gone:x"],
                format!("{fetch}ERROR: Skipping '//gone:x': no such package '@@rules_x+//': {DISABLED}\n"),
                Outcome::Download("@@rules_x+"),
            ),
            (
                &["//lib/..."],
                format!("{fetch}ERROR: no such package '@@rules_x+//': {DISABLED}\n"),
                Outcome::Download("@@rules_x+"),
            ),
            (
                &["//lib/..."],
                "ERROR: no such package '@@x+//y': BUILD file not found\n".to_owned(),
                Outcome::Query,
            ),
            (
                &["//lib/..."],
                "ERROR: something else\n".to_owned(),
                Outcome::Query,
            ),
            (&["//lib/..."], String::new(), Outcome::Query),
        ];
        for (scopes, stderr, outcome) in cases {
            for text in plain_and_coloured(&stderr) {
                let found = used(answer(3, &text), scopes);
                let is_expected = match outcome {
                    Outcome::Download(repository) => {
                        found
                            == Err(UsedRepositoriesError::DownloadNeeded {
                                excluded: Vec::new(),
                                repositories: strings(&[repository]),
                            })
                    }
                    Outcome::Loaded => found.is_ok(),
                    Outcome::NotLoaded(package) => matches!(
                        &found,
                        Err(UsedRepositoriesError::NotLoaded { packages, .. }) if *packages == [package]
                    ),
                    Outcome::Query => matches!(found, Err(UsedRepositoriesError::Query(_))),
                };
                assert!(is_expected, "{scopes:?} {text}: {found:?}");
            }
        }
    }

    #[test]
    fn a_scope_without_a_target_is_named_and_hides_no_other_scope() {
        let skipped = "ERROR: Skipping '//gone:x': no such package 'gone': BUILD file not found in any of the following directories.\n - gone\n";
        for (scope, result) in [
            ("//app:gone", answer(0, "")),
            ("//gone/...", answer(0, "")),
            ("//gone:all", answer(0, "")),
            ("//app:main.rs", answer(0, "")),
            ("//gone:x", answer(3, skipped)),
        ] {
            assert_eq!(
                used(result, &["//lib:linux", scope]),
                Ok(UsedRepositories {
                    empty_scopes: strings(&[scope]),
                    found: proofs(&[("@crates", "//lib:linux")]),
                    ..UsedRepositories::default()
                }),
                "{scope}"
            );
        }
    }

    #[test]
    fn an_excluded_folder_counts_only_when_named_or_needed() {
        let broken = "ERROR: package contains errors: lib\n";
        let everything = ResolvedScope {
            excluded: strings(&["//lib/..."]),
            ..scope_of(&["//lib/...", "//plain/..."])
        };
        let named = ResolvedScope {
            kept: strings(&["//lib/..."]),
            ..everything.clone()
        };
        let needed = ResolvedScope {
            targets: strings(&["//app/..."]),
            ..everything.clone()
        };
        assert_eq!(
            used_in(answer(3, broken), &everything),
            Ok(UsedRepositories {
                empty_scopes: strings(&["//lib/..."]),
                ..UsedRepositories::default()
            })
        );
        for scope in [named, needed] {
            let found = used_in(answer(3, broken), &scope);
            assert!(
                matches!(found, Err(UsedRepositoriesError::NotLoaded { .. })),
                "{scope:?}: {found:?}"
            );
        }
    }

    #[test]
    fn a_graph_that_cannot_be_read_is_a_query_error() {
        for result in [
            FakeQuery::failed("ERROR: boom\n"),
            FakeQuery::raw(b"not json\n".to_vec()),
        ] {
            let found = used(result, &["//app:app"]);
            assert!(
                matches!(found, Err(UsedRepositoriesError::Query(_))),
                "{found:?}"
            );
        }
    }
}
