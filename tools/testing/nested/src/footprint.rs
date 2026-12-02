use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::path::Path;

use serde_json::{Value, json};

const COUNTS: [&str; 3] = ["modules", "lock_extensions", "external_repos"];
const LOCK_HEADROOM_PERCENT: u64 = 5;
const HEAP_HEADROOM_PERCENT: u64 = 10;
const WARM_COUNTS: [&str; 2] = ["registered_toolchains", "configurations"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BudgetProblem {
    Unset {
        name: String,
    },
    Above {
        name: String,
        value: u64,
        limit: u64,
        headroom_percent: u64,
    },
    NotAnObject,
}

impl fmt::Display for BudgetProblem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unset { name } => write!(f, "{name}: no budget is set"),
            Self::Above {
                name,
                value,
                limit,
                headroom_percent: 0,
            } => write!(f, "{name}: {value} is above the budget {limit}"),
            Self::Above {
                name,
                value,
                limit,
                headroom_percent,
            } => write!(
                f,
                "{name}: {value} is above the budget {limit} plus {headroom_percent}%"
            ),
            Self::NotAnObject => write!(f, "footprint budget is not a JSON object"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BudgetError {
    pub problems: Vec<BudgetProblem>,
    pub measured: Value,
}

impl fmt::Display for BudgetError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for problem in &self.problems {
            writeln!(f, "{problem}")?;
        }
        write!(f, "measured: {}", self.measured)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Footprint {
    pub modules: u64,
    pub lock_bytes: u64,
    pub lock_extensions: u64,
    pub external_repos: u64,
}

impl Footprint {
    #[must_use]
    pub fn to_json(&self) -> Value {
        json!({
            "modules": self.modules,
            "lock_bytes": self.lock_bytes,
            "lock_extensions": self.lock_extensions,
            "external_repos": self.external_repos,
        })
    }

    fn count(&self, name: &str) -> u64 {
        match name {
            "modules" => self.modules,
            "lock_extensions" => self.lock_extensions,
            _ => self.external_repos,
        }
    }
}

pub fn measure(
    mod_graph_json: &str,
    lock_text: &str,
    external_dir: &Path,
) -> Result<Footprint, String> {
    Ok(Footprint {
        modules: count_modules(mod_graph_json)?,
        lock_bytes: lock_text.len() as u64,
        lock_extensions: count_extensions(lock_text)?,
        external_repos: count_repos(external_dir)?,
    })
}

pub fn measure_lock(lock_text: &str) -> Result<Footprint, String> {
    Ok(Footprint {
        modules: 0,
        lock_bytes: lock_text.len() as u64,
        lock_extensions: count_extensions(lock_text)?,
        external_repos: 0,
    })
}

pub fn check_lock_budget(measured: &Footprint, budget: &Value) -> Result<(), BudgetError> {
    let mut lock_only = budget.clone();
    let fields = lock_only.as_object_mut().ok_or_else(|| BudgetError {
        problems: vec![BudgetProblem::NotAnObject],
        measured: measured.to_json(),
    })?;
    for name in ["modules", "external_repos"] {
        fields.insert(name.to_owned(), json!(0));
    }
    check_budget(measured, &lock_only)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Warm {
    pub registered_toolchains: u64,
    pub configurations: u64,
    pub heap_bytes: u64,
    pub toolchains_by_source: BTreeMap<String, u64>,
}

impl Warm {
    #[must_use]
    pub fn to_json(&self) -> Value {
        json!({
            "registered_toolchains": self.registered_toolchains,
            "configurations": self.configurations,
            "heap_bytes": self.heap_bytes,
            "toolchains_by_source": self.toolchains_by_source,
        })
    }

    fn count(&self, name: &str) -> u64 {
        match name {
            "registered_toolchains" => self.registered_toolchains,
            _ => self.configurations,
        }
    }
}

const REGISTERED_TOOLCHAINS_KEY: &str = "REGISTERED_TOOLCHAINS:";

pub fn measure_warm(
    toolchain_dump: &str,
    config_json: &str,
    heap_text: &str,
) -> Result<Warm, String> {
    let toolchains = registered_toolchains(toolchain_dump);
    if toolchains.is_empty() && toolchain_dump.contains(REGISTERED_TOOLCHAINS_KEY) {
        return Err(format!(
            "the skyframe dump has a registered toolchains value with no toolchain in it:\n{toolchain_dump}"
        ));
    }
    let mut toolchains_by_source = BTreeMap::new();
    for label in &toolchains {
        *toolchains_by_source
            .entry(toolchain_source(label))
            .or_insert(0) += 1;
    }
    Ok(Warm {
        registered_toolchains: toolchains.len() as u64,
        configurations: count_configurations(config_json)?,
        heap_bytes: heap_bytes(heap_text)?,
        toolchains_by_source,
    })
}

fn registered_toolchains(dump: &str) -> BTreeSet<&str> {
    dump.split("targetLabel=")
        .skip(1)
        .filter_map(|rest| {
            rest.split([',', ']', ')', ' ', '\n'])
                .next()
                .filter(|label| !label.is_empty())
        })
        .collect()
}

fn toolchain_source(label: &str) -> String {
    let repo = label
        .trim_start_matches('@')
        .split("//")
        .next()
        .unwrap_or_default();
    if repo.is_empty() {
        return "_main".to_owned();
    }
    match repo.rsplit_once('+') {
        Some((source, name)) if !name.is_empty() => source.to_owned(),
        _ => repo.to_owned(),
    }
}

fn count_configurations(config_json: &str) -> Result<u64, String> {
    let config: Value = serde_json::from_str(config_json)
        .map_err(|error| format!("bazel config output is not JSON: {error}"))?;
    config
        .get("configuration-IDs")
        .and_then(Value::as_array)
        .map(|ids| ids.len() as u64)
        .ok_or_else(|| format!("bazel config output has no configuration-IDs: {config_json}"))
}

fn heap_bytes(text: &str) -> Result<u64, String> {
    let text = text.trim();
    let digits = text.trim_end_matches(char::is_alphabetic);
    let scale = match text.get(digits.len()..).unwrap_or_default() {
        "B" => 1,
        "KB" => 1_000,
        "MB" => 1_000_000,
        "GB" => 1_000_000_000,
        _ => return Err(format!("used-heap-size-after-gc is not a size: {text}")),
    };
    digits
        .parse::<u64>()
        .map(|value| value * scale)
        .map_err(|error| format!("used-heap-size-after-gc {text}: {error}"))
}

pub fn check_warm_budget(measured: &Warm, budget: &Value) -> Result<(), BudgetError> {
    let mut problems = Vec::new();
    for name in WARM_COUNTS {
        problems.extend(count_problem(name, measured.count(name), budget.get(name)));
    }
    problems.extend(headroom_problem(
        "heap_bytes",
        measured.heap_bytes,
        budget.get("heap_bytes"),
        HEAP_HEADROOM_PERCENT,
    ));
    match budget
        .get("toolchains_by_source")
        .and_then(Value::as_object)
    {
        None => problems.push(BudgetProblem::Unset {
            name: "toolchains_by_source".to_owned(),
        }),
        Some(limits) => {
            let sources: BTreeSet<&str> = limits
                .keys()
                .map(String::as_str)
                .chain(measured.toolchains_by_source.keys().map(String::as_str))
                .collect();
            for source in sources {
                let value = measured
                    .toolchains_by_source
                    .get(source)
                    .copied()
                    .unwrap_or(0);
                let limit = limits.get(source).and_then(Value::as_u64).unwrap_or(0);
                problems.extend(compare(
                    &format!("toolchains_by_source {source}"),
                    value,
                    limit,
                ));
            }
        }
    }
    if problems.is_empty() {
        Ok(())
    } else {
        Err(BudgetError {
            problems,
            measured: measured.to_json(),
        })
    }
}

fn count_problem(name: &str, value: u64, limit: Option<&Value>) -> Option<BudgetProblem> {
    match limit.and_then(Value::as_u64) {
        None => Some(BudgetProblem::Unset {
            name: name.to_owned(),
        }),
        Some(limit) => compare(name, value, limit),
    }
}

fn headroom_problem(
    name: &str,
    value: u64,
    limit: Option<&Value>,
    percent: u64,
) -> Option<BudgetProblem> {
    let Some(limit) = limit.and_then(Value::as_u64) else {
        return Some(BudgetProblem::Unset {
            name: name.to_owned(),
        });
    };
    (value > limit + limit * percent / 100).then(|| BudgetProblem::Above {
        name: name.to_owned(),
        value,
        limit,
        headroom_percent: percent,
    })
}

fn compare(name: &str, value: u64, limit: u64) -> Option<BudgetProblem> {
    (value > limit).then(|| BudgetProblem::Above {
        name: name.to_owned(),
        value,
        limit,
        headroom_percent: 0,
    })
}

fn count_modules(graph: &str) -> Result<u64, String> {
    fn walk(node: &Value, found: &mut BTreeSet<String>) {
        let name = node.get("name").and_then(Value::as_str).unwrap_or_default();
        let version = node
            .get("version")
            .and_then(Value::as_str)
            .unwrap_or_default();
        if !version.is_empty() && name != "consumer" && name != "rules_dx" {
            found.insert(name.to_owned());
        }
        for child in node
            .get("dependencies")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            walk(child, found);
        }
    }
    let root: Value = serde_json::from_str(graph)
        .map_err(|error| format!("mod graph output is not JSON: {error}"))?;
    let mut found = BTreeSet::new();
    walk(&root, &mut found);
    Ok(found.len() as u64)
}

fn count_extensions(lock_text: &str) -> Result<u64, String> {
    let lock: Value = serde_json::from_str(lock_text)
        .map_err(|error| format!("MODULE.bazel.lock is not JSON: {error}"))?;
    let extensions = lock.get("moduleExtensions").and_then(Value::as_object);
    Ok(extensions.map_or(0, |extensions| extensions.len() as u64))
}

fn count_repos(external_dir: &Path) -> Result<u64, String> {
    let entries = std::fs::read_dir(external_dir)
        .map_err(|error| format!("read {}: {error}", external_dir.display()))?;
    let mut repos = 0;
    for entry in entries {
        let entry = entry.map_err(|error| format!("read {}: {error}", external_dir.display()))?;
        let name = entry.file_name().to_string_lossy().into_owned();
        let marker = name.starts_with('@') || name.ends_with('@');
        if !marker && entry.path().is_dir() {
            repos += 1;
        }
    }
    Ok(repos)
}

pub fn check_budget(measured: &Footprint, budget: &Value) -> Result<(), BudgetError> {
    let mut problems = Vec::new();
    for name in COUNTS {
        problems.extend(count_problem(name, measured.count(name), budget.get(name)));
    }
    problems.extend(headroom_problem(
        "lock_bytes",
        measured.lock_bytes,
        budget.get("lock_bytes"),
        LOCK_HEADROOM_PERCENT,
    ));
    if problems.is_empty() {
        Ok(())
    } else {
        Err(BudgetError {
            problems,
            measured: measured.to_json(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn above(name: &str, value: u64, limit: u64) -> BudgetProblem {
        BudgetProblem::Above {
            name: name.to_owned(),
            value,
            limit,
            headroom_percent: 0,
        }
    }

    fn footprint() -> Footprint {
        Footprint {
            modules: 10,
            lock_bytes: 1000,
            lock_extensions: 4,
            external_repos: 20,
        }
    }

    fn budget() -> Value {
        json!({"modules": 10, "lock_bytes": 1000, "lock_extensions": 4, "external_repos": 20})
    }

    #[test]
    fn counts_modules_once_and_skips_the_roots() {
        let graph = r#"{"name":"consumer","version":"","dependencies":[
            {"name":"rules_dx","version":"0.0.0","dependencies":[
                {"name":"a","version":"1","dependencies":[{"name":"b","version":"2"}]}]},
            {"name":"b","version":"2"},{"name":"bazel_tools","version":""}]}"#;
        assert_eq!(count_modules(graph), Ok(2));
    }

    #[test]
    fn counts_extensions_in_the_lock() {
        let lock =
            r#"{"lockFileVersion":1,"moduleExtensions":{"//a:b.bzl%x":{},"//c:d.bzl%y":{}}}"#;
        assert_eq!(count_extensions(lock), Ok(2));
        assert_eq!(count_extensions("{}"), Ok(0));
    }

    #[test]
    fn measures_the_lock_alone() {
        let lock = r#"{"moduleExtensions":{"//a:b.bzl%x":{}}}"#;
        let measured = measure_lock(lock).expect("lock");
        assert_eq!(measured.lock_bytes, lock.len() as u64);
        assert_eq!(measured.lock_extensions, 1);
        let budget = json!({"lock_bytes": lock.len(), "lock_extensions": 1});
        assert_eq!(check_lock_budget(&measured, &budget), Ok(()));
        let low = json!({"lock_bytes": lock.len(), "lock_extensions": 0});
        let error = check_lock_budget(&measured, &low).expect_err("above");
        assert_eq!(error.problems, [above("lock_extensions", 1, 0)]);
    }

    #[test]
    fn counts_repo_directories_and_skips_markers() {
        let dir = tempfile::tempdir().expect("tempdir");
        for repo in ["a+", "b+", "@foo@"] {
            std::fs::create_dir_all(dir.path().join(repo)).expect("mkdir");
        }
        std::fs::write(dir.path().join("a+.marker"), "").expect("write");
        std::fs::write(dir.path().join("@b+"), "").expect("write");
        assert_eq!(count_repos(dir.path()), Ok(2));
    }

    #[test]
    fn the_budget_passes_when_it_matches() {
        assert_eq!(check_budget(&footprint(), &budget()), Ok(()));
    }

    #[test]
    fn a_count_above_the_budget_fails_with_the_measurement() {
        let mut measured = footprint();
        measured.modules = 11;
        let error = check_budget(&measured, &budget()).expect_err("above");
        assert_eq!(error.problems, [above("modules", 11, 10)]);
        assert_eq!(error.measured, measured.to_json());
    }

    #[test]
    fn a_count_below_the_budget_passes() {
        let mut measured = footprint();
        measured.external_repos = 18;
        assert_eq!(check_budget(&measured, &budget()), Ok(()));
    }

    #[test]
    fn lock_bytes_has_headroom_and_no_floor() {
        let mut measured = footprint();
        measured.lock_bytes = 1050;
        assert_eq!(check_budget(&measured, &budget()), Ok(()));
        measured.lock_bytes = 10;
        assert_eq!(check_budget(&measured, &budget()), Ok(()));
        measured.lock_bytes = 1051;
        assert!(check_budget(&measured, &budget()).is_err());
    }

    #[test]
    fn an_unset_budget_never_passes() {
        let unset = json!({"modules": null, "lock_bytes": null,
            "lock_extensions": null, "external_repos": null});
        let error = check_budget(&footprint(), &unset).expect_err("unset");
        let unset_names: BTreeSet<&str> = error
            .problems
            .iter()
            .filter_map(|problem| match problem {
                BudgetProblem::Unset { name } => Some(name.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(
            unset_names,
            BTreeSet::from(["modules", "lock_bytes", "lock_extensions", "external_repos"])
        );
        assert_eq!(error.measured, footprint().to_json());
    }

    #[test]
    fn a_budget_file_with_the_documented_keys_is_accepted() {
        let text =
            r#"{"modules": 10, "lock_bytes": 1000, "lock_extensions": 4, "external_repos": 20}"#;
        let parsed: Value = serde_json::from_str(text).expect("json");
        assert_eq!(check_budget(&footprint(), &parsed), Ok(()));
    }

    const DUMP: &str = "REGISTERED_TOOLCHAINS:RegisteredToolchainsValue.Key{configurationKey: a, debug: false}
RegisteredToolchainsValue[registeredToolchains=[DeclaredToolchainInfo[toolchainType=ToolchainTypeInfo[typeLabel=@@bazel_tools//tools/cpp:toolchain_type], targetSettings=[], targetLabel=@@rules_java++toolchains+remotejdk21_linux_toolchain_config_repo//:toolchain, resolvedToolchainLabel=@@rules_java++toolchains+remotejdk21_linux//:jdk], DeclaredToolchainInfo[targetLabel=@@rules_java++toolchains+local_jdk//:runtime_toolchain_definition, resolvedToolchainLabel=@@x//:y], DeclaredToolchainInfo[targetLabel=@@rules_dx+//tools:launcher, resolvedToolchainLabel=@@x//:y]], rejectedToolchains=null]

REGISTERED_TOOLCHAINS:RegisteredToolchainsValue.Key{configurationKey: b, debug: false}
RegisteredToolchainsValue[registeredToolchains=[DeclaredToolchainInfo[targetLabel=@@rules_dx+//tools:launcher], DeclaredToolchainInfo[targetLabel=@@platforms//host:cc], DeclaredToolchainInfo[targetLabel=//toolchains:mine]], rejectedToolchains=null]
";

    const CONFIG: &str = r#"{"configuration-IDs":["a1","b2","c3"]}"#;

    fn warm() -> Warm {
        measure_warm(DUMP, CONFIG, "412MB\n").expect("warm")
    }

    fn warm_budget() -> Value {
        json!({"registered_toolchains": 5, "configurations": 3, "heap_bytes": 412_000_000,
            "toolchains_by_source": {"_main": 1, "platforms": 1, "rules_dx+": 1,
                "rules_java++toolchains": 2}})
    }

    #[test]
    fn counts_each_registered_toolchain_once_across_configurations() {
        let measured = warm();
        assert_eq!(measured.registered_toolchains, 5);
        assert_eq!(measured.configurations, 3);
        assert_eq!(measured.heap_bytes, 412_000_000);
        assert_eq!(
            measured
                .toolchains_by_source
                .into_iter()
                .collect::<Vec<_>>(),
            [
                ("_main".to_owned(), 1),
                ("platforms".to_owned(), 1),
                ("rules_dx+".to_owned(), 1),
                ("rules_java++toolchains".to_owned(), 2),
            ]
        );
    }

    #[test]
    fn a_server_that_resolved_no_toolchain_registers_none() {
        let measured = measure_warm("", CONFIG, "1MB").expect("warm");
        assert_eq!(measured.registered_toolchains, 0);
        assert!(measured.toolchains_by_source.is_empty());
    }

    #[test]
    fn an_unreadable_dump_or_odd_outputs_are_errors() {
        let unreadable = "REGISTERED_TOOLCHAINS:RegisteredToolchainsValue.Key{configurationKey: a, debug: false}\nRegisteredToolchainsValue[registeredToolchains=[], rejectedToolchains=null]\n";
        assert!(measure_warm(unreadable, CONFIG, "1MB").is_err());
        assert!(measure_warm(DUMP, "{}", "1MB").is_err());
        assert!(measure_warm(DUMP, CONFIG, "lots").is_err());
    }

    #[test]
    fn reads_the_decimal_heap_units() {
        assert_eq!(heap_bytes("9999B"), Ok(9999));
        assert_eq!(heap_bytes("12KB"), Ok(12_000));
        assert_eq!(heap_bytes("2GB"), Ok(2_000_000_000));
    }

    #[test]
    fn the_warm_budget_passes_when_it_matches() {
        assert_eq!(check_warm_budget(&warm(), &warm_budget()), Ok(()));
    }

    #[test]
    fn heap_has_headroom_and_no_floor() {
        let mut budget = warm_budget();
        budget["heap_bytes"] = json!(380_000_000);
        assert_eq!(check_warm_budget(&warm(), &budget), Ok(()));
        budget["heap_bytes"] = json!(900_000_000);
        assert_eq!(check_warm_budget(&warm(), &budget), Ok(()));
        budget["heap_bytes"] = json!(370_000_000);
        let error = check_warm_budget(&warm(), &budget).expect_err("heap");
        assert_eq!(
            error.problems,
            [BudgetProblem::Above {
                name: "heap_bytes".to_owned(),
                value: 412_000_000,
                limit: 370_000_000,
                headroom_percent: HEAP_HEADROOM_PERCENT,
            }]
        );
    }

    #[test]
    fn a_new_or_grown_toolchain_source_is_reported() {
        let mut budget = warm_budget();
        budget["registered_toolchains"] = json!(6);
        budget["toolchains_by_source"] =
            json!({"_main": 1, "platforms": 1, "rules_java++toolchains": 1, "rules_go+": 1});
        let error = check_warm_budget(&warm(), &budget).expect_err("sources");
        assert_eq!(
            error.problems,
            [
                above("toolchains_by_source rules_dx+", 1, 0),
                above("toolchains_by_source rules_java++toolchains", 2, 1),
            ]
        );
        assert_eq!(error.measured, warm().to_json());
    }

    #[test]
    fn an_unset_warm_budget_never_passes() {
        let error = check_warm_budget(&warm(), &json!({})).expect_err("unset");
        let unset: Vec<BudgetProblem> = [
            "registered_toolchains",
            "configurations",
            "heap_bytes",
            "toolchains_by_source",
        ]
        .map(|name| BudgetProblem::Unset {
            name: name.to_owned(),
        })
        .into();
        assert_eq!(error.problems, unset);
    }
}
