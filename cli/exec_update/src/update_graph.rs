use alloc::collections::{BTreeMap, BTreeSet};
use core::cell::{OnceCell, RefCell};
use dx_error::{DxError, EXIT_INFRA, ErrorKind};
use dx_exec_core::failure::Failure;
use dx_plan::resolve::{QueryRunner, ResolveError, direct_inputs, run_label_query_file};
use dx_process::SettinglessVerb;
use std::path::Path;

const WORKSPACE_RULES: &str = "//...";
const TOOL_CONFIGS: &str = "dx_workspace";
const LINKS: &str = "node_modules";
const STORE: &str = ".aspect_rules_js/";

type Inputs = BTreeMap<String, Vec<String>>;

pub(super) struct Graph<'q> {
    inputs: OnceCell<Result<Inputs, DxError>>,
    query: &'q dyn QueryRunner,
    seen: RefCell<BTreeMap<String, Result<Vec<String>, DxError>>>,
    startup: &'q [String],
    tool_configs: bool,
    workspace: &'q Path,
}

pub(super) struct Links<'graph> {
    bundled: BTreeSet<&'graph str>,
    known: BTreeSet<&'graph str>,
    reached: BTreeSet<&'graph str>,
    used: BTreeSet<&'graph str>,
}

impl Links<'_> {
    pub(super) fn any_in(&self, dir: &str) -> bool {
        let prefix = format!("//{dir}:");
        self.known.iter().any(|label| label.starts_with(&prefix))
    }

    pub(super) fn knows(&self, label: &str) -> bool {
        self.known.contains(label)
    }

    pub(super) fn uses(&self, label: &str) -> bool {
        self.used.contains(label)
    }

    // Why: a package the lock lacks has no link rule, so only the labels around it show its use.
    pub(super) fn may_use(&self, dir: &str, name: &str) -> bool {
        let label = package_link(dir, name);
        if self.knows(&label) {
            return self.uses(&label);
        }
        self.bundled.contains(dir)
            || self
                .reached
                .iter()
                .any(|found| is_at_or_below(found, &label) || is_at_or_below(&label, found))
    }
}

impl<'q> Graph<'q> {
    pub(super) fn new(
        workspace: &'q Path,
        query: &'q dyn QueryRunner,
        startup: &'q [String],
    ) -> Self {
        Self {
            inputs: OnceCell::new(),
            query,
            seen: RefCell::default(),
            startup,
            tool_configs: false,
            workspace,
        }
    }

    pub(super) const fn workspace(&self) -> &'q Path {
        self.workspace
    }

    pub(super) const fn with_tool_configs(mut self, wanted: bool) -> Self {
        self.tool_configs = wanted;
        self
    }

    fn inputs(&self) -> Result<&Inputs, DxError> {
        self.inputs
            .get_or_init(|| {
                let expression = match self.tool_config_repo()? {
                    Some(repo) => format!("{WORKSPACE_RULES} + @@{repo}//..."),
                    None => WORKSPACE_RULES.to_owned(),
                };
                direct_inputs(self.workspace, self.query, self.startup, &expression)
                    .map_err(|error| unreadable(&error))
            })
            .as_ref()
            .map_err(Clone::clone)
    }

    fn tool_config_repo(&self) -> Result<Option<String>, DxError> {
        if !self.tool_configs {
            return Ok(None);
        }
        let mut root = self.repo_mapping("")?;
        if let Some(repo) = root.remove(TOOL_CONFIGS) {
            return Ok(Some(repo));
        }
        match root.get(&dx_module_bazel::rules_dx_repo(self.workspace)?) {
            Some(rules_dx) => Ok(self.repo_mapping(rules_dx)?.remove(TOOL_CONFIGS)),
            None => Ok(None),
        }
    }

    fn repo_mapping(&self, repo: &str) -> Result<BTreeMap<String, String>, DxError> {
        let mut argv = dx_process::settingless_argv(SettinglessVerb::Mod, self.startup);
        argv.extend(["dump_repo_mapping", repo].map(str::to_owned));
        let label = format!("dump_repo_mapping {repo:?}");
        let result = ResolveError::run(self.query, &argv, self.workspace, &label)
            .map_err(|error| unreadable(&error))?;
        serde_json::from_slice(&result.stdout)
            .map_err(|error| graph_error(ErrorKind::Failure, &format!("{label}: {error}")))
    }

    pub(super) fn direct_deps(&self) -> Result<BTreeSet<&str>, DxError> {
        Ok(self
            .inputs()?
            .values()
            .flatten()
            .map(String::as_str)
            .collect())
    }

    pub(super) fn first_user(&self, label: &str) -> Result<Option<&str>, DxError> {
        Ok(self
            .inputs()?
            .iter()
            .find(|(rule, inputs)| *rule != label && inputs.iter().any(|input| input == label))
            .map(|(rule, _)| rule.as_str()))
    }

    pub(super) fn has_targets(&self, dir: &str) -> Result<bool, DxError> {
        Ok(self.inputs()?.keys().any(|rule| {
            main_package(rule).is_some_and(|package| {
                dir.is_empty()
                    || package
                        .strip_prefix(dir)
                        .is_some_and(|below| below.is_empty() || below.starts_with('/'))
            }) && !is_link(rule)
                && !is_store(rule)
        }))
    }

    pub(super) fn links(&self) -> Result<Links<'_>, DxError> {
        let inputs = self.inputs()?;
        let mut queue: Vec<&str> = inputs
            .iter()
            .filter(|(rule, _)| !is_link(rule) && !is_store(rule))
            .flat_map(|(_, labels)| labels)
            .map(String::as_str)
            .collect();
        let mut reached = BTreeSet::new();
        let mut stores = Vec::new();
        while let Some(label) = queue.pop() {
            if !(is_link(label) || is_store(label)) || !reached.insert(label) {
                continue;
            }
            let labels = inputs.get(label).into_iter().flatten().map(String::as_str);
            if is_store(label) {
                stores.push(label);
            } else if is_package_link(label) {
                stores.extend(labels.filter(|input| is_store(input)));
            } else {
                queue.extend(labels);
            }
        }
        let mut bundled = BTreeSet::new();
        let mut walked = BTreeSet::new();
        while let Some(store) = stores.pop() {
            let labels = inputs.get(store).map_or(&[][..], Vec::as_slice);
            let sources = || labels.iter().filter(|label| is_workspace_source(label));
            if walked.insert(store) && sources().next().is_some() {
                bundled.extend(sources().filter_map(|label| main_package(label)));
                for label in labels.iter().filter(|label| is_store(label)) {
                    let _new = reached.insert(label);
                    stores.push(label);
                }
            }
        }
        let links = inputs.iter().filter(|(rule, _)| is_package_link(rule));
        let known = links.clone().map(|(rule, _)| rule.as_str()).collect();
        let used = links
            .filter(|(rule, labels)| {
                reached.contains(rule.as_str())
                    || labels
                        .iter()
                        .any(|label| is_store(label) && reached.contains(label.as_str()))
            })
            .map(|(rule, _)| rule.as_str())
            .collect();
        Ok(Links {
            bundled,
            known,
            reached,
            used,
        })
    }

    pub(super) fn labels(&self, expression: &str) -> Result<Vec<String>, DxError> {
        if let Some(known) = self.seen.borrow().get(expression) {
            return known.clone();
        }
        let labels = run_label_query_file(
            expression,
            expression,
            self.workspace,
            self.query,
            self.startup,
        )
        .map_err(|error| unreadable(&error));
        let _previous = self
            .seen
            .borrow_mut()
            .insert(expression.to_owned(), labels.clone());
        labels
    }
}

pub(super) fn package_link(dir: &str, name: &str) -> String {
    format!("//{dir}:{LINKS}/{name}")
}

fn is_at_or_below(label: &str, top: &str) -> bool {
    label
        .strip_prefix(top)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

fn main_package(label: &str) -> Option<&str> {
    Some(label.strip_prefix("//")?.split_once(':')?.0)
}

fn target_name(label: &str) -> &str {
    label.split_once(':').map_or(label, |(_, name)| name)
}

fn link_path(label: &str) -> Option<&str> {
    let path = target_name(label).strip_prefix(LINKS)?;
    (path.is_empty() || path.starts_with('/')).then_some(path)
}

fn is_link(label: &str) -> bool {
    link_path(label).is_some()
}

fn is_package_link(label: &str) -> bool {
    link_path(label).is_some_and(|path| {
        let parts = path.split('/').skip(1).count();
        parts == if path.starts_with("/@") { 2 } else { 1 }
    })
}

fn is_store(label: &str) -> bool {
    target_name(label).starts_with(STORE)
}

fn is_workspace_source(label: &str) -> bool {
    main_package(label).is_some() && !is_link(label) && !is_store(label)
}

fn unreadable(error: &ResolveError) -> DxError {
    let kind = if Failure::resolve(error).exit >= EXIT_INFRA {
        ErrorKind::Infra
    } else {
        ErrorKind::Failure
    };
    graph_error(kind, &error.to_string()).with_location(error.location().cloned())
}

fn graph_error(kind: ErrorKind, detail: &str) -> DxError {
    DxError::new(
        kind,
        format!(
            "cannot read the build graph, so unused and missing packages are unknown: {detail}"
        ),
    )
}
