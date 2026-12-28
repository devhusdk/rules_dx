use crate::resolve::query::quote_set;
use crate::resolve::{QueryFailure, ResolveError};
use alloc::collections::{BTreeMap, BTreeSet};
use alloc::sync::Arc;
use core::iter;
use dx_adopt::dependency_sets::DependencySetsError;
use dx_error::DxError;
use dx_process::SettinglessVerb;
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::OnceLock;

mod direct_inputs;
mod kinds;
mod languages;
mod links;
mod load;
mod offline;
mod ownership;
mod platform_rounds;
mod probe;
mod reach;
mod records;
mod rule_selection;
mod scope;
mod test_selection;
#[cfg(test)]
mod tests;
mod unfetched;
mod unloaded;

pub use direct_inputs::{
    UsedRepositories, UsedRepositoriesError, Visit, direct_inputs, used_repositories,
};
pub use languages::languages_in_scope;
pub use links::{LinkedRule, linked_rules};
pub(crate) use offline::OFFLINE_FLAG;
pub use offline::{OfflineScope, resolve_offline};
pub use platform_rounds::{PlatformRound, platform_rounds};
pub use scope::is_pattern;
pub(crate) use unfetched::{fetch_missing, launcher_head, unfetched};
use unloaded::LoadErrors;
pub(crate) use unloaded::broken_packages;

const OPT_IN_TAG: &str = "dx-clippy-all-hosts";

const MAIN_EXPRESSION: &str = "kind('rule', //...)";

const MAIN_ROOT_EXPRESSION: &str = "kind('rule', //... + @dx_prebuilt//...)";

const PACKAGES_HEAD: &str = "kind('rule', set(";

const PACKAGES_TAIL: &str = "))";

const ATTRS_FLAG: &str = "--proto:output_rule_attrs=";

const SOURCES_ATTR: &str = "srcs";

const RULE_ATTRS: &str = "apps,sets_min_os,size,tags,upstream,$default_tsconfig,$driver,$erlang_driver,$error_prone_config,$lua_filter,$perl_driver,$php_driver,$pwsh_script,$ruby_driver,$selene_std,$taplo_lint_schema,$warts,$warts_main,$warts_scala2,$warts_scala3";

#[inline]
pub fn query_flags() -> &'static [String] {
    static FLAGS: OnceLock<Vec<String>> = OnceLock::new();
    FLAGS.get_or_init(|| {
        let attrs = dx_families::source_edges()
            .keys()
            .map(String::as_str)
            .chain([RULE_ATTRS])
            .collect::<Vec<_>>()
            .join(",");
        vec![
            "--keep_going".to_owned(),
            OFFLINE_FLAG.to_owned(),
            "--output=streamed_jsonproto".to_owned(),
            format!("{ATTRS_FLAG}{attrs}"),
            "--noproto:default_values".to_owned(),
            "--noproto:locations".to_owned(),
            "--noproto:instantiation_stack".to_owned(),
            "--proto:rule_classes".to_owned(),
            "--".to_owned(),
        ]
    })
}

#[derive(Debug)]
pub struct RuleGraph {
    app_users: HashMap<String, Vec<Arc<str>>>,
    aspect_only: HashMap<String, Vec<Arc<str>>>,
    filter_tags: HashMap<String, Vec<String>>,
    inputs: BTreeMap<String, Vec<Arc<str>>>,
    kinds: HashMap<String, String>,
    languages: HashMap<String, Vec<&'static str>>,
    manual: HashSet<String>,
    sets_min_os: HashSet<String>,
    source_users: HashMap<String, Vec<Arc<str>>>,
    unloaded: Option<Unloaded>,
    upstream_users: HashMap<String, Vec<Arc<str>>>,
    upstreams: HashMap<String, Vec<String>>,
    users: HashMap<String, Vec<Arc<str>>>,
}

#[derive(Debug)]
struct Unloaded {
    errors: LoadErrors,
    expression: String,
    failure: QueryFailure,
    packages: BTreeSet<String>,
}

struct Kind {
    class: String,
    rule_file: Option<String>,
    size: Option<String>,
    sources: Vec<String>,
    suite: bool,
    tags: Vec<String>,
}

struct Record {
    apps: Vec<String>,
    aspect_only: Vec<Arc<str>>,
    inputs: Vec<Arc<str>>,
    kind: Option<Kind>,
    manual: bool,
    name: String,
    produced: Vec<String>,
    sets_min_os: bool,
    sources_of: Vec<String>,
    upstream: Vec<String>,
}

pub(crate) fn is_rules_dx_root(workspace: &Path) -> Result<bool, ResolveError> {
    dx_adopt::is_rules_dx_root(workspace)
        .map_err(|error| ResolveError::Config(DxError::from(&DependencySetsError::from(error))))
}

fn main_expression(workspace: &Path) -> Result<&'static str, ResolveError> {
    Ok(if is_rules_dx_root(workspace)? {
        MAIN_ROOT_EXPRESSION
    } else {
        MAIN_EXPRESSION
    })
}

pub(crate) fn packages_expression(labels: &[String]) -> String {
    let mut packages: Vec<String> = labels
        .iter()
        .map(|label| {
            let package = label
                .rsplit_once(':')
                .map_or(label.as_str(), |(package, _)| package);
            format!("{package}:all-targets")
        })
        .collect();
    packages.sort();
    packages.dedup();
    format!("{PACKAGES_HEAD}{}{PACKAGES_TAIL}", quote_set(&packages))
}

fn scope_flags() -> &'static [String] {
    static FLAGS: OnceLock<Vec<String>> = OnceLock::new();
    FLAGS.get_or_init(|| {
        query_flags()
            .iter()
            .map(|flag| {
                if flag.starts_with(ATTRS_FLAG) {
                    format!("{ATTRS_FLAG}{SOURCES_ATTR}")
                } else {
                    flag.clone()
                }
            })
            .collect()
    })
}

fn kind_flags() -> &'static [String] {
    static FLAGS: OnceLock<Vec<String>> = OnceLock::new();
    FLAGS.get_or_init(|| {
        iter::once("--noproto:rule_inputs_and_outputs".to_owned())
            .chain(scope_flags().iter().cloned())
            .collect()
    })
}

fn expression_argv(expression: &str, flags: &[String], startup_options: &[String]) -> Vec<String> {
    let mut argv = dx_process::settingless_argv(SettinglessVerb::Query, startup_options);
    argv.extend(flags.iter().cloned());
    argv.push(expression.to_owned());
    argv
}

pub(crate) fn is_main_graph_query(argv: &[String]) -> bool {
    graph_expression(argv).is_some_and(|last| {
        [MAIN_EXPRESSION, MAIN_ROOT_EXPRESSION].contains(&last)
            || (last.starts_with(PACKAGES_HEAD) && last.ends_with(PACKAGES_TAIL))
    })
}

fn graph_expression(argv: &[String]) -> Option<&str> {
    let (last, flags) = argv.split_last()?;
    let head = [scope_flags(), query_flags()]
        .into_iter()
        .find_map(|known| flags.strip_suffix(known))?;
    head.iter()
        .skip(1)
        .find(|arg| !arg.starts_with('-'))
        .is_some_and(|verb| verb == SettinglessVerb::Query.name())
        .then_some(last.as_str())
}
