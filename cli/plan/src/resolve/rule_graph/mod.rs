use crate::resolve::QueryFailure;
use alloc::collections::{BTreeMap, BTreeSet};
use alloc::sync::Arc;
use dx_process::SettinglessVerb;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::Path;

mod load;
mod ownership;
mod package_groups;
mod reach;
mod records;
mod rule_selection;
mod scope;
mod splice;
mod test_selection;
#[cfg(test)]
mod tests;
mod unfetched;
mod unloaded;

pub use package_groups::package_group_digests;
pub use reach::Chain;
pub(crate) use records::compact;
pub use scope::Scopes;
pub(crate) use scope::{apparent_repo_matches, is_pattern};
pub(crate) use splice::{reached_packages, record_names, splice};
pub use unfetched::GraphTiming;
pub(crate) use unfetched::{
    Completed, DanglingRepos, ModuleReads, ON_DISK, complete, fetch_stale, host_fetch_argv,
    mapping_command,
};
pub(crate) use unloaded::package_errors;

const OPT_IN_TAG: &str = "dx-clippy-all-hosts";

const UNCACHED_TEST_TAGS: [&str; 2] = ["external", "no-cache"];

pub const CLIENT_ENV: &str = "*";

const EXPRESSION: &str = "kind('rule', deps(//...))";

const ROOT_EXPRESSION: &str = "kind('rule', deps(//... + @dx_prebuilt//...))";

const MAIN_EXPRESSION: &str = "kind('rule', //...)";

const MAIN_ROOT_EXPRESSION: &str = "kind('rule', //... + @dx_prebuilt//...)";

const SOURCE_EDGES: [&str; 5] = [
    "aspect_hints",
    "beam",
    "crate",
    "dx_tfm_variants",
    "upstream",
];

const FORWARDING_KINDS: [&str; 2] = ["filegroup", "genrule"];

const UNCHECKED_KINDS: [&str; 5] = [
    "filegroup",
    "genquery",
    "genrule",
    "starlark_doc_extract",
    "test_suite",
];

pub const QUERY_FLAGS: [&str; 10] = [
    "--keep_going",
    "--repository_disable_download",
    "--output=streamed_jsonproto",
    "--proto:output_rule_attrs=aspect_hints,beam,crate,dx_tfm_variants,env_inherit,generator_name,size,tags,upstream,$default_tsconfig,$driver,$erlang_driver,$error_prone_config,$lua_filter,$perl_driver,$php_driver,$pwsh_script,$ruby_driver,$selene_std,$taplo_lint_schema,$warts,$warts_scala2,$warts_scala3",
    "--noproto:default_values",
    "--noproto:locations",
    "--noproto:instantiation_stack",
    "--proto:rule_classes",
    "--proto:include_synthetic_attribute_hash",
    "--",
];

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuleDigests {
    pub digests: BTreeMap<String, String>,
    pub toolchains: BTreeSet<String>,
    pub package_groups: Option<BTreeMap<String, String>>,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub uncached: BTreeSet<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub env_inherit: BTreeMap<String, BTreeSet<String>>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub env: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub manual: BTreeSet<String>,
}

#[derive(Debug)]
pub struct RuleGraph {
    aspect_only: HashMap<String, Vec<Arc<str>>>,
    digests: HashMap<String, String>,
    env_inherit: HashMap<String, Vec<String>>,
    filter_tags: HashMap<String, Vec<String>>,
    generators: HashMap<String, String>,
    inputs: BTreeMap<String, Vec<Arc<str>>>,
    kinds: HashMap<String, String>,
    manual: HashSet<String>,
    opt_in: HashSet<String>,
    release: HashSet<String>,
    source_readers: HashMap<String, Vec<String>>,
    test_tags: HashMap<String, Vec<String>>,
    unloaded: Option<Unloaded>,
    upstreams: HashMap<String, Vec<String>>,
    users: HashMap<String, Vec<Arc<str>>>,
}

#[derive(Debug)]
struct Unloaded {
    expression: &'static str,
    failure: QueryFailure,
    packages: BTreeSet<String>,
}

struct Reached<'a> {
    reached: HashSet<&'a str>,
    seeds: Scopes<'a>,
}

struct Kind {
    class: String,
    size: Option<String>,
    suite: bool,
    tags: Vec<String>,
}

struct Record {
    aspect_only: Vec<Arc<str>>,
    digest: Option<String>,
    generator: Option<String>,
    inherits: Vec<String>,
    inputs: Vec<Arc<str>>,
    kind: Option<Kind>,
    manual: bool,
    name: String,
    opt_in: bool,
    produced: Vec<String>,
    reads: Vec<String>,
    release: bool,
    upstream: Vec<String>,
}

fn expression(workspace: &Path) -> &'static str {
    if dx_adopt::is_rules_dx_root(workspace) {
        ROOT_EXPRESSION
    } else {
        EXPRESSION
    }
}

fn main_expression(workspace: &Path) -> &'static str {
    if dx_adopt::is_rules_dx_root(workspace) {
        MAIN_ROOT_EXPRESSION
    } else {
        MAIN_EXPRESSION
    }
}

pub(crate) fn query_argv(workspace: &Path, startup_options: &[String]) -> Vec<String> {
    expression_argv(expression(workspace), startup_options)
}

fn expression_argv(expression: &str, startup_options: &[String]) -> Vec<String> {
    let mut argv = dx_process::settingless_argv(SettinglessVerb::Query, startup_options);
    argv.extend(QUERY_FLAGS.iter().map(|flag| (*flag).to_owned()));
    argv.push(expression.to_owned());
    argv
}

pub(crate) fn packages_argv(argv: &[String], query_file: &Path) -> Vec<String> {
    let flags = argv.len().saturating_sub(2);
    let mut packages: Vec<String> = argv.iter().take(flags).cloned().collect();
    packages.push(format!("--query_file={}", query_file.display()));
    packages
}

pub(crate) fn is_graph_query(argv: &[String]) -> bool {
    graph_expression(argv).is_some_and(|last| [EXPRESSION, ROOT_EXPRESSION].contains(&last))
}

pub(crate) fn full_graph_argv(argv: &[String]) -> Option<Vec<String>> {
    let full = match graph_expression(argv)? {
        MAIN_EXPRESSION => EXPRESSION,
        MAIN_ROOT_EXPRESSION => ROOT_EXPRESSION,
        _ => return None,
    };
    let mut argv = argv.to_vec();
    full.clone_into(argv.last_mut()?);
    Some(argv)
}

fn graph_expression(argv: &[String]) -> Option<&str> {
    let (last, flags) = argv.split_last()?;
    let head_len = flags.len().checked_sub(QUERY_FLAGS.len())?;
    let (head, have) = flags.split_at(head_len);
    let query = have
        .iter()
        .zip(QUERY_FLAGS)
        .all(|(have, want)| have == want)
        && head
            .iter()
            .skip(1)
            .find(|arg| !arg.starts_with('-'))
            .is_some_and(|verb| verb == SettinglessVerb::Query.name());
    query.then_some(last.as_str())
}
