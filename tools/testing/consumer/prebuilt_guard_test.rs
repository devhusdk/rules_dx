use alloc::collections::{BTreeMap, BTreeSet};
use core::any::Any;
use core::panic::AssertUnwindSafe;
use dx_nested_core::Case;
use dx_nested_core::compose::Composed;
use header_versions::HeaderVersions;
use prebuilt_guard::{
    BundleTool, DOCS_FOREIGN, GuardConsumer, LinterClasses, TargetRoot, allowlist, bundle_tools,
    command_roots, compiled_binaries, drop_jar_launchers, drop_rule_set_repos, eager_repos,
    fetched_linter_problems, foreign_docs_labels, guard_consumer, jvm_sources_query, lazy_repos,
    linter_repos, linters, missing_target_repos, problems, real_input, recorded_rules_dx_inputs,
    release_platform, repos_outside_exceptions, stale_exceptions, stale_repos, stub_bundle,
    stub_url, target_guard_build, target_guard_bzl, unrecognized_linters, wrapper_build,
};
use repo_owners::RepoOwners;
use serde_json::Value;
use std::env::consts::ARCH;
use std::env::consts::OS;
use std::fs;
use std::io::{self, Write as _};
use std::panic;
use std::path::Path;
use std::path::PathBuf;

const CC_TOOLCHAIN_REPOS: &str = "llvm++";

const CGO_BUILD: &str = r#"load("@rules_dx//go:defs.bzl", "go_library")

go_library(
    name = "cgo",
    srcs = ["cgo.go"],
    cgo = True,
    importpath = "example.com/cgo",
)
"#;

const FIRST_CC_BUILD: &str = r#"load("@rules_dx//cc:defs.bzl", "cc_library")

cc_library(
    name = "first",
    srcs = ["first.c"],
)
"#;

const FOREIGN_EXTENSION: &str = r#"def _planted_repo_impl(ctx):
    ctx.file("BUILD.bazel", "")
    ctx.file("defs.bzl", "PLANTED = True\n")

_planted_repo = repository_rule(implementation = _planted_repo_impl)

def _buildozer_binary_impl(ctx):
    ctx.path(Label("@@rules_go+//go:def.bzl"))
    _planted_repo(name = "buildozer_binary")
    return ctx.extension_metadata(reproducible = True)

buildozer_binary = module_extension(implementation = _buildozer_binary_impl)
"#;

// Why: `bazel_tools` uses this extension, so no workspace is without it and Bazel never drops its result as unused.
const FOREIGN_EXTENSION_USE: &str = r#"
bazel_dep(name = "buildozer")
local_path_override(
    module_name = "buildozer",
    path = "buildozer",
)

buildozer_binary = use_extension("@buildozer//:buildozer_binary.bzl", "buildozer_binary")
use_repo(buildozer_binary, "buildozer_binary")
"#;

const GENERATED_DEPS: &[&str] = &[
    "@protobuf//:timestamp_proto",
    "@rules_dx//haskell/lib:base",
    "@rules_dx//ocaml:unix",
];

const GO_BENCH_BUILD: &str = r#"load("@rules_dx//go:defs.bzl", "go_bench")

go_bench(
    name = "bench",
    srcs = ["parse_test.go"],
)
"#;

const GO_FUZZ_BUILD: &str = r#"load("@rules_dx//go:defs.bzl", "go_fuzz_test")

go_fuzz_test(
    name = "fuzz",
    srcs = ["parse_test.go"],
)
"#;

const GO_RUNNERS_TEST: &str = r#"package runners

import "testing"

func BenchmarkParse(b *testing.B) {}

func FuzzParse(f *testing.F) { f.Fuzz(func(t *testing.T, data []byte) {}) }
"#;

const GEMS_BUILD: &str = r#"load("@@rules_dx++dx_pins+rules_ruby//ruby:defs.bzl", "rb_bundle_install")

rb_bundle_install(
    name = "gems",
    gemfile = "Gemfile",
    gemfile_lock = "Gemfile.lock",
    gems = [],
)
"#;

const GAZELLE_TOOLS: &[&str] = &["gazelle"];

const RELEASED_TOOLS: &[&str] = &["dx", "gazelle", "launcher", "runtime"];

const JVM_LANGS: &[&str] = &["java", "kotlin", "scala"];

const QUERY: &[&str] = &["query", "--color=no", "--curses=no", "--output=label"];

const SETTINGS_LANGS: &[&str] = &["go", "python", "rust", "scala"];

const TIMESTAMP_BUILD: &str = r#"load("@rules_dx//protobuf:defs.bzl", "protobuf_library")

protobuf_library(
    name = "api_proto",
    srcs = ["api.proto"],
    deps = ["@protobuf//:timestamp_proto"],
)
"#;

const CHECKS_IN_TURN: &[(&str, &[&str])] = &[
    (
        "//:all except kind(\"^_(markdown|yaml)_(format|lint|typecheck)_check rule$\", //:all)",
        &[],
    ),
    (
        "//:all except kind(\"^_yaml_(format|lint|typecheck)_check rule$\", //:all)",
        &["javascript"],
    ),
    ("//:all", &["javascript", "python"]),
];

const OTHER_LANGUAGES: [(&str, &str); 7] = [
    (
        "BUILD.bazel",
        r#"load("@rules_dx//ansible:defs.bzl", "ansible_library")
load("@rules_dx//cloudformation:defs.bzl", "cloudformation_library")
load("@rules_dx//core:defs.bzl", "jupyter_library", "text_library", "toml_library")
load("@rules_dx//qt:defs.bzl", "qt_cc_binary")

ansible_library(
    name = "ansible",
    srcs = ["site.yml"],
)

cloudformation_library(
    name = "cloudformation",
    srcs = ["template.yaml"],
)

jupyter_library(
    name = "jupyter",
    srcs = ["notes.ipynb"],
)

qt_cc_binary(
    name = "qt",
    srcs = ["main.cc"],
)

text_library(
    name = "text",
    srcs = ["notes.txt"],
)

toml_library(
    name = "toml",
    srcs = ["settings.toml"],
)
"#,
    ),
    ("main.cc", "int main() { return 0; }\n"),
    ("notes.ipynb", "{}\n"),
    ("notes.txt", "a\n"),
    ("settings.toml", "a = 1\n"),
    ("site.yml", "- hosts: all\n"),
    ("template.yaml", "Resources: {}\n"),
];

const NO_LANGUAGE_BUILD: &str = r#"load(":defs.bzl", "no_language")

toolchain_type(
    name = "toolchain_type",
    tags = ["manual"],
)

no_language(
    name = "no_language",
    tags = ["manual"],
)
"#;

const NO_LANGUAGE_BZL: &str = r#"def _no_language_impl(_ctx):
    return []

no_language = rule(
    implementation = _no_language_impl,
    toolchains = [config_common.toolchain_type("//dx_no_language:toolchain_type", mandatory = False)],
)
"#;

struct HubNames {
    dx: String,
    go: String,
    libraries: String,
}

fn asset_tag(tool: &str, os: &str, cpu: &str, url: &str, sha256: &str) -> String {
    let hub = hub(tool);
    format!(
        "{hub}.asset(name = \"{tool}\", os = \"{os}\", cpu = \"{cpu}\", url = \"{url}\", sha256 = \"{sha256}\")\n"
    )
}

struct Guarded {
    bundle: Vec<BundleTool>,
    case: Case,
    guard: GuardConsumer,
    key: String,
    rules: PathBuf,
    targeted: BTreeMap<String, Vec<String>>,
    tools: BTreeMap<String, String>,
}

fn guarded(var: &str) -> Guarded {
    guarded_consumer(guard_consumer(&runfile(var)).unwrap_or_else(|error| panic!("{var}: {error}")))
}

fn guarded_consumer(guard: GuardConsumer) -> Guarded {
    let composed = Composed::from_value(&guard.consumer)
        .unwrap_or_else(|error| panic!("{} consumer: {error}", guard.langs.join(" ")));
    let key = host().unwrap_or_else(|error| panic!("{error}"));
    let platform = release_platform(&key).unwrap_or_else(|| panic!("host key {key}"));
    let registry = runfile("DX_PREBUILT_REGISTRY");
    let tools = host_tools(&registry, &key);
    let targeted = target_keys(&registry, &runfile("DX_PREBUILT_TARGET_TOOLS"));
    let bundle = bundle_tools(&runfile("DX_PREBUILT_PYTHON_HUB_TARGETS"))
        .unwrap_or_else(|error| panic!("python_hub_targets.txt: {error}"));
    let mut other_hosts = targeted.clone();
    other_hosts.extend(released_elsewhere(&registry, &bundle, &tools));
    let extra = stub_pins(&tools, &other_hosts, &bundle, platform);
    let (case, rules) = consumer_case(&guard.langs[0], &composed, &extra);
    Guarded {
        bundle,
        case,
        guard,
        key,
        rules,
        targeted,
        tools,
    }
}

const TURN_GROUPS: usize = 4;
const QUERY_GROUPS: usize = 2;
const RULE_PACKS: &str = "deps(@rules_dx//core/quality/configs/ast_grep:all)";

#[inline]
pub fn checks_fetch_no_foreign_linter(var: &str, group: usize) {
    let Guarded { case, guard, .. } = guarded(var);
    let langs: Vec<&str> = guard.langs.iter().map(String::as_str).collect();
    let turns: Vec<&str> = langs
        .iter()
        .copied()
        .skip(group)
        .step_by(TURN_GROUPS)
        .collect();
    assert_none(&langs, &foreign_linters_in_turn(&case, langs[0], &turns));
}

#[inline]
pub fn checks_fetch_only_what_they_need(var: &str) {
    let Guarded {
        case, guard, rules, ..
    } = guarded(var);
    let langs: Vec<&str> = guard.langs.iter().map(String::as_str).collect();
    let lazy = lazy_repos(&runfile("DX_LAZY_REPOS"))
        .unwrap_or_else(|error| panic!("lazy_repos.txt: {error}"));
    let mut problems = eager_checks_in_turn(&case, &lazy, &repo_owners(&rules), langs[0]);
    problems.extend(loads_of_the_quality_pins(&case, langs[0]));
    assert!(
        !found_linters(&case).1.is_empty(),
        "the checks of //:all fetched no linter"
    );
    assert_none(&langs, &problems);
}

#[inline]
pub fn a_query_of_the_checks_fetches_nothing_of_theirs(var: &str, group: usize) {
    let Guarded {
        case, guard, rules, ..
    } = guarded(var);
    let langs: Vec<&str> = guard.langs.iter().map(String::as_str).collect();
    let headers = limit_header_versions(&case, &rules);
    let external = external_dir(&case);
    let packages = query_group(&langs, group);
    let mut problems = repos_only_the_checks_load(&case, &external, &packages);
    problems.extend(unlisted_header_repos(
        &headers,
        &fetched_repos(&external),
        group,
    ));
    problems.extend(fetched_linter_problems(
        &format!("bazel query 'deps({packages})'"),
        &found_linters(&case).1,
    ));
    assert_none(&langs, &problems);
}

fn limit_header_versions(case: &Case, rules: &Path) -> HeaderVersions {
    let headers = HeaderVersions::new(&dx_testing::read(&rules.join("MODULE.bazel")))
        .unwrap_or_else(|error| panic!("{error}"));
    let module = dx_testing::read(&case.root().join("MODULE.bazel"));
    case.write("MODULE.bazel", &format!("{module}{}", headers.tags()));
    headers
}

fn unlisted_header_repos(
    headers: &HeaderVersions,
    fetched: &BTreeSet<String>,
    group: usize,
) -> Vec<String> {
    let found = headers.fetched(fetched);
    assert!(
        group > 0 || !found.listed.is_empty(),
        "the query of the first group fetched no glibc or Linux headers, so their versions go unchecked"
    );
    found
        .unlisted
        .into_iter()
        .map(|repo| format!("a query fetches @@{repo}, a version that MODULE.bazel does not list"))
        .collect()
}

fn assert_none(langs: &[&str], problems: &[String]) {
    assert!(
        problems.is_empty(),
        "{} consumer:\n{}",
        langs.join(" "),
        problems.join("\n")
    );
}

#[inline]
pub fn plain_commands_fetch_no_linter(var: &str) {
    let Guarded { case, guard, .. } = guarded(var);
    let langs: Vec<&str> = guard.langs.iter().map(String::as_str).collect();
    let lazy = lazy_repos(&runfile("DX_LAZY_REPOS"))
        .unwrap_or_else(|error| panic!("lazy_repos.txt: {error}"));
    let registry_linters =
        linters(&runfile("DX_LINTERS")).unwrap_or_else(|error| panic!("{error}"));
    let go = runfile("DX_PREBUILT_GO_HUB_TARGETS");
    let go_targets: Vec<&str> = go.split_whitespace().collect();
    let external = external_dir(&case);
    let mut problems = eager_repos_in_turn(&case, &lazy, langs[0]);
    for command in ["build", "test", "coverage"] {
        plan(&case, command, None, &["//..."]);
        problems.extend(fetched_linter_problems(
            &format!("bazel {command} //..."),
            &linter_repos(&fetched_repos(&external), &registry_linters, &go_targets),
        ));
    }
    let with_coverage = [langs.as_slice(), &["coverage"]].concat();
    problems.extend(eager_repos(
        &fetched_repos(&external),
        &lazy,
        &with_coverage,
        OS,
    ));
    assert_none(&langs, &problems);
}

#[inline]
pub fn compiles_no_rules_dx_tool(var: &str) {
    let Guarded {
        bundle,
        case,
        guard,
        key,
        rules,
        targeted,
        tools,
    } = guarded(var);
    let langs: Vec<&str> = guard.langs.iter().map(String::as_str).collect();
    let joined = langs.join(" ");
    let list = allowlist(&runfile("DX_PREBUILT_GUARD_ALLOWLIST")).unwrap_or_else(|error| {
        panic!("prebuilt_guard_allowlist.txt: {error}");
    });
    let lazy = lazy_repos(&runfile("DX_LAZY_REPOS"))
        .unwrap_or_else(|error| panic!("lazy_repos.txt: {error}"));
    let names = HubNames {
        dx: runfile("DX_PREBUILT_DX_HUB_TARGETS"),
        go: runfile("DX_PREBUILT_GO_HUB_TARGETS"),
        libraries: runfile("DX_PREBUILT_LIBRARY_HUB_TARGETS"),
    };
    let mut roots = vec!["//...".to_owned()];
    roots.extend(command_roots("@rules_dx", &guard.commands));
    roots.extend(guard.resolvers.iter().cloned());
    let target_roots = guard_roots(&tools, &targeted, &names, &bundle, &key, &langs, &mut roots);
    let external = external_dir(&case);
    let registry_linters =
        linters(&runfile("DX_LINTERS")).unwrap_or_else(|error| panic!("{error}"));
    let go_targets: Vec<&str> = names.go.split_whitespace().collect();
    let linters_in = |repos: &BTreeSet<String>| linter_repos(repos, &registry_linters, &go_targets);
    let mut list_args = QUERY.to_vec();
    list_args.push("kind(rule, //...) except attr(tags, \"\\bmanual\\b\", //...)");
    let listed = case.bazel(&list_args);
    assert!(
        listed.status.success(),
        "bazel query: {}",
        listed.combined()
    );
    let targets: Vec<&str> = listed
        .stdout
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect();
    assert!(
        !targets.is_empty(),
        "bazel query found no rule in the {joined} consumer"
    );
    for lang in &langs[1..] {
        let package = format!("//{lang}:");
        assert!(
            targets.iter().any(|target| target.starts_with(&package)),
            "bazel query found no {package} rule in the {joined} consumer"
        );
    }
    write_guard_packages(&case, &targets, &target_roots);
    let query = format!("deps({})", roots.join(" + "));
    let run = cquery(&case, "--output=label_kind", &query);
    assert!(run.status.success(), "bazel cquery: {}", run.combined());
    let mut reached: Vec<String> = command_roots("@@rules_dx+", &guard.commands);
    reached.extend(
        check_targets(&case, None, "//...")
            .iter()
            .map(|check| format!("@@{check}")),
    );
    assert_cquery_reaches(&run.stdout, &reached);
    let mut found = compiled_binaries(&run.stdout);
    let rule_set_repos = list.repos_for(&langs);
    let matched_repos = drop_rule_set_repos(&mut found, &rule_set_repos);
    drop_jar_launchers(&mut found, |labels| {
        let sources = cquery(&case, "--output=label", &jvm_sources_query(labels));
        if sources.status.success() {
            Ok(sources.stdout)
        } else {
            Err(format!("bazel cquery: {}", sources.combined()))
        }
    })
    .unwrap_or_else(|error| panic!("{error}"));
    let mut problems = problems(&found, &list.labels_for(&langs, &key));
    problems.extend(stale_repos(&rule_set_repos, &matched_repos));
    problems.extend(missing_target_repos(&run.stdout, &target_roots));
    let fetched = fetched_repos(&external);
    problems.extend(unrecognized_linters(
        &run.stdout,
        &registry_linters,
        &linters_in(&fetched),
    ));
    let with_coverage = [langs.as_slice(), &["coverage"]].concat();
    problems.extend(eager_repos(&fetched, &lazy, &with_coverage, OS));
    problems.extend(placeholder_inputs(
        &case.root().join("MODULE.bazel.lock"),
        &external,
        &rules,
    ));
    for lang in &langs {
        if let Some((_, fragments)) = DOCS_FOREIGN.iter().find(|(name, _)| name == lang) {
            problems.extend(foreign_docs_problems(&case, lang, fragments, &targets));
        }
    }
    assert!(
        problems.is_empty(),
        "{joined} consumer with host pins for {} and target pins for {}:\n{}",
        tools.keys().cloned().collect::<Vec<_>>().join(", "),
        targeted.keys().cloned().collect::<Vec<_>>().join(", "),
        problems.join("\n")
    );
}

#[inline]
pub fn builds_fetch_no_on_demand_repo(var: &str) {
    let Guarded { case, guard, .. } = guarded(var);
    let langs: Vec<&str> = guard.langs.iter().map(String::as_str).collect();
    let lazy = lazy_repos(&runfile("DX_LAZY_REPOS"))
        .unwrap_or_else(|error| panic!("lazy_repos.txt: {error}"));
    let external = external_dir(&case);
    plan(&case, "build", None, &["//..."]);
    assert_none(
        &langs,
        &eager_repos(&fetched_repos(&external), &lazy, &langs, OS),
    );
    plan(&case, "coverage", None, &["//..."]);
    assert!(
        !eager_repos(&fetched_repos(&external), &lazy, &langs, OS).is_empty(),
        "coverage fetched nothing that a build leaves out, so lazy_repos.txt names a stale repository"
    );
}

#[inline]
pub fn consumers_fetch_no_foreign_repo(var: &str) {
    let Checked { failed, .. } = foreign_fetches(var, |_| {});
    let langs: Vec<&str> = failed.keys().map(String::as_str).collect();
    assert!(
        langs.is_empty(),
        "these consumers failed, with their reports above: {}",
        langs.join(", ")
    );
}

#[inline]
pub fn a_fetch_of_an_earlier_consumer_is_still_foreign(var: &str) {
    let Checked { failed, servers } = foreign_fetches(var, |case| {
        let module = dx_testing::read(&case.root().join("MODULE.bazel"));
        case.write("MODULE.bazel", &format!("{module}{FOREIGN_EXTENSION_USE}"));
        case.write("buildozer/MODULE.bazel", "module(name = \"buildozer\")\n");
        case.write("buildozer/BUILD.bazel", "");
        case.write("buildozer/buildozer_binary.bzl", FOREIGN_EXTENSION);
        case.write(
            "planted/BUILD.bazel",
            "load(\"@buildozer_binary//:defs.bzl\", \"PLANTED\")\n",
        );
    });
    assert_eq!(servers.len(), 1, "one server checks every consumer");
    assert_eq!(
        failed.keys().collect::<Vec<_>>(),
        ["capnproto"],
        "only the capnproto consumer fetches a foreign repo"
    );
    assert!(
        failed["capnproto"]
            .iter()
            .any(|problem| problem == "fetches @@rules_go+, which go owns"),
        "{}",
        failed["capnproto"].join("\n")
    );
}

#[derive(Default)]
struct Checked {
    failed: BTreeMap<String, Vec<String>>,
    servers: BTreeSet<u32>,
}

fn foreign_fetches(var: &str, prepare: impl Fn(&Case)) -> Checked {
    let mut done = Checked::default();
    for key in dx_testing::env_text(var).split_whitespace() {
        let guard = guard_consumer(&dx_testing::read_runfiles(key))
            .unwrap_or_else(|error| panic!("{key}: {error}"));
        let langs = guard.langs.join(" ");
        let checked = panic::catch_unwind(AssertUnwindSafe(|| {
            let guarded = guarded_consumer(guard);
            guarded.case.empty_output_base();
            prepare(&guarded.case);
            (foreign_repos(&guarded), guarded.case.servers())
        }));
        let (problems, servers) =
            checked.unwrap_or_else(|payload| (vec![panic_text(payload.as_ref())], Vec::new()));
        done.servers.extend(servers);
        let outcome = if problems.is_empty() {
            "ok".to_owned()
        } else {
            format!("failed\n{}", problems.join("\n"))
        };
        // Why: libtest drops the output it captures when the test times out, and it does not capture this handle.
        drop(writeln!(io::stderr().lock(), "{langs} consumer: {outcome}"));
        if !problems.is_empty() {
            let _previous = done.failed.insert(langs, problems);
        }
    }
    done
}

fn panic_text(payload: &(dyn Any + Send)) -> String {
    payload
        .downcast_ref::<&str>()
        .map(|text| (*text).to_owned())
        .or_else(|| payload.downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "panicked without a message".to_owned())
}

fn foreign_repos(guarded: &Guarded) -> Vec<String> {
    let Guarded {
        case,
        guard,
        key,
        rules,
        ..
    } = guarded;
    let langs: Vec<&str> = guard.langs.iter().map(String::as_str).collect();
    let lazy = lazy_repos(&runfile("DX_LAZY_REPOS"))
        .unwrap_or_else(|error| panic!("lazy_repos.txt: {error}"));
    let off = settings_off(&langs);
    plan(case, "build", off.as_deref(), &["//..."]);
    plan_checks(case, &langs, "//...");
    let all = fetched_repos(&external_dir(case));
    let exceptions = lazy_repos(&runfile("DX_FETCH_EXCEPTIONS"))
        .unwrap_or_else(|error| panic!("fetch_exceptions.txt: {error}"));
    let lang = guard.langs.first().map(String::as_str).unwrap_or_default();
    let fetched = repos_outside_exceptions(&all, &exceptions, lang, OS);
    let owners = repo_owners(rules);
    let mut problems = if builds_on(rules, lang, key) {
        stale_exceptions(&all, &exceptions, lang, OS)
    } else {
        Vec::new()
    };
    problems.extend(eager_repos(&fetched, &lazy, &langs, OS));
    problems.extend(over_ceiling(&fetch_ceilings(), lang, &all));
    problems.extend(
        manifest_langs(rules)
            .iter()
            .filter(|other| !langs.contains(&other.as_str()))
            .flat_map(|other| {
                owners
                    .owned_by(other, &fetched)
                    .into_iter()
                    .map(move |repo| format!("fetches @@{repo}, which {other} owns"))
            }),
    );
    problems
}

#[inline]
pub fn commands_analyse_without_cc(var: &str) {
    let guard = guard_consumer(&runfile(var)).unwrap_or_else(|error| panic!("{var}: {error}"));
    let mut composed =
        Composed::from_value(&guard.consumer).unwrap_or_else(|error| panic!("{var}: {error}"));
    composed.preset.clear();
    let _absent = composed
        .files
        .insert(dx_preset::PRESET_FILE.to_owned(), guard.dx_preset);
    let rules = dx_testing::rules_dx_runfiles().unwrap_or_else(|error| panic!("{error}"));
    let key = host().unwrap_or_else(|error| panic!("{error}"));
    let platform = release_platform(&key).unwrap_or_else(|| panic!("host key {key}"));
    let consumer = |name: &str, tools: &[&str]| -> Case {
        let host: BTreeMap<String, String> = tools
            .iter()
            .map(|tool| ((*tool).to_owned(), key.clone()))
            .collect();
        let pins = stub_pins(&host, &BTreeMap::new(), &[], platform);
        Case::composed_consumer_at(name, &rules, &composed, &pins)
    };
    let cc_repos = |external: &Path| -> Vec<String> {
        fetched_repos(external)
            .into_iter()
            .filter(|repo| repo.starts_with(CC_TOOLCHAIN_REPOS))
            .collect()
    };
    let released = consumer("without_cc_released", RELEASED_TOOLS);
    let released_external = external_dir(&released);
    released.write("fuzz/parse_test.go", GO_RUNNERS_TEST);
    released.write("fuzz/BUILD.bazel", GO_FUZZ_BUILD);
    released.write("gems/Gemfile", "");
    released.write("gems/Gemfile.lock", "");
    released.write("gems/BUILD.bazel", GEMS_BUILD);
    plan(
        &released,
        "build",
        None,
        &["//...", "//fuzz:fuzz", "//fuzz:fuzz_run"],
    );
    assert_eq!(
        cc_repos(&released_external),
        Vec::<String>::new(),
        "a build without C fetches a C++ toolchain"
    );
    let resolved = released.bazel(&["mod", "deps"]);
    assert!(
        resolved.status.success(),
        "an extension does not declare what it exports: {}",
        resolved.combined()
    );
    let case = consumer("without_cc", GAZELLE_TOOLS);
    let external = external_dir(&case);
    let commands = command_roots("@rules_dx", &guard.commands);
    let patterns: Vec<&str> = commands.iter().map(String::as_str).collect();
    plan(&case, "build", None, &patterns);
    assert_ne!(
        cc_repos(&external),
        Vec::<String>::new(),
        "the dx commands resolved no C++ toolchain"
    );
    case.write("bench/parse_test.go", GO_RUNNERS_TEST);
    case.write("bench/BUILD.bazel", GO_BENCH_BUILD);
    plan(&case, "build", None, &["//bench:bench"]);
    case.write("cgo/cgo.go", "package cgo\n\nimport \"C\"\n");
    case.write("cgo/BUILD.bazel", CGO_BUILD);
    case.write(
        "first/first.c",
        "int first(void);\nint first(void) { return 1; }\n",
    );
    case.write("first/BUILD.bazel", FIRST_CC_BUILD);
    for target in ["//cgo:cgo", "//first:first"] {
        let stale = case.bazel(&["build", "--nobuild", target]);
        let text = stale.combined();
        assert!(!stale.status.success(), "{target}: {text}");
        for step in ["dx init --apply", "dx.tools(language = \"cc\")"] {
            assert!(text.contains(step), "{target} names no `{step}`: {text}");
        }
    }
    let families = format!("--repo_env=DX_FAMILIES=cc,{}", guard.langs.join(","));
    plan(&case, "build", Some(&families), &["//first:first"]);
    plan(&case, "build", Some(&families), &["//cgo:cgo"]);
}

#[inline]
pub fn generated_deps_resolve(var: &str) {
    let guard = guard_consumer(&runfile(var)).unwrap_or_else(|error| panic!("{var}: {error}"));
    let composed =
        Composed::from_value(&guard.consumer).unwrap_or_else(|error| panic!("{var}: {error}"));
    let rules = dx_testing::rules_dx_runfiles().unwrap_or_else(|error| panic!("{error}"));
    let module = dx_testing::read(&rules.join("MODULE.bazel"));
    let protobuf = module
        .lines()
        .find(|line| line.starts_with("bazel_dep(name = \"protobuf\","))
        .expect("rules_dx depends on protobuf");
    let case = Case::composed_consumer_at(
        "generated_deps",
        &rules,
        &composed,
        &format!("{protobuf}\n"),
    );
    case.write("api/BUILD.bazel", TIMESTAMP_BUILD);
    let mut args = QUERY.to_vec();
    args.push("deps(labels(deps, //api:all + //ocaml/src:all + //src:all), 1)");
    let resolved = case.bazel(&args);
    assert!(resolved.status.success(), "{}", resolved.combined());
    for dep in GENERATED_DEPS {
        assert!(
            resolved.stdout.lines().any(|line| line == *dep),
            "no target of the consumer depends on {dep}: {}",
            resolved.combined()
        );
    }
}

fn cquery(case: &Case, output: &str, query: &str) -> dx_testing::Run {
    case.bazel(&cquery_args(&[output], query))
}

fn cquery_args<'arg>(flags: &[&'arg str], query: &'arg str) -> Vec<&'arg str> {
    let mut args = vec![
        "cquery",
        "--color=no",
        "--curses=no",
        "--consistent_labels",
        "--nocheck_visibility",
    ];
    args.extend(flags);
    args.push(query);
    args
}

fn settings_off(langs: &[&str]) -> Option<String> {
    let off: Vec<&str> = SETTINGS_LANGS
        .iter()
        .copied()
        .filter(|lang| !langs.contains(lang))
        .collect();
    (!langs.is_empty()).then(|| format!("--repo_env=DX_LANG_SETTINGS_OFF={}", off.join(",")))
}

fn consumer_case(first: &str, composed: &Composed, extra: &str) -> (Case, PathBuf) {
    let rules = dx_testing::rules_dx_runfiles().unwrap_or_else(|error| panic!("{error}"));
    let name = format!("{first}_prebuilt_guard");
    let case = Case::composed_consumer_at(&name, &rules, composed, extra);
    (case, rules)
}

fn guard_roots(
    tools: &BTreeMap<String, String>,
    targeted: &BTreeMap<String, Vec<String>>,
    names: &HubNames,
    bundle: &[BundleTool],
    key: &str,
    langs: &[&str],
    roots: &mut Vec<String>,
) -> Vec<TargetRoot> {
    for (tool, platform) in tools {
        if !targeted.contains_key(tool) && rooted(platform, langs) {
            roots.extend(hub_targets(tool, names, bundle));
        }
    }
    let mut target_roots = Vec::new();
    for (tool, keys) in targeted {
        if keys.iter().any(|target_key| target_key == key) {
            roots.extend(hub_targets(tool, names, bundle));
        }
        target_roots.push(TargetRoot {
            keys: keys.clone(),
            targets: hub_targets(tool, names, bundle),
            tool: tool.clone(),
        });
    }
    target_roots
}

fn write_guard_packages(case: &Case, targets: &[&str], target_roots: &[TargetRoot]) {
    case.write("dx_prebuilt_guard/BUILD.bazel", &wrapper_build(targets));
    for (file, text) in OTHER_LANGUAGES {
        case.write(format!("dx_other_languages/{file}"), text);
    }
    let target_guard = case.root().join("dx_target_guard");
    dx_testing::write(
        &target_guard.join("defs.bzl"),
        target_guard_bzl("@rules_dx"),
    );
    dx_testing::write(
        &target_guard.join("BUILD.bazel"),
        target_guard_build(target_roots),
    );
}

fn assert_cquery_reaches(stdout: &str, labels: &[String]) {
    for label in ["@@//dx_prebuilt_guard:docs", "@@//dx_target_guard:targets"]
        .into_iter()
        .chain(labels.iter().map(String::as_str))
    {
        assert!(
            stdout
                .lines()
                .any(|line| line.split_whitespace().nth(2) == Some(label)),
            "bazel cquery left out {label}"
        );
    }
}

fn eager_repos_in_turn(
    case: &Case,
    lazy: &BTreeMap<String, BTreeSet<String>>,
    root_lang: &str,
) -> Vec<String> {
    let package = case.root().join("dx_no_language");
    dx_testing::write(&package.join("defs.bzl"), NO_LANGUAGE_BZL);
    dx_testing::write(&package.join("BUILD.bazel"), NO_LANGUAGE_BUILD);
    let external = external_dir(case);
    let turns: [(&str, &[&str]); 3] = [
        ("//dx_no_language:no_language", &[]),
        ("//:all", &[root_lang]),
        ("//java/...", &[root_lang, "java"]),
    ];
    let mut problems = Vec::new();
    for (pattern, langs) in turns {
        plan(case, "build", settings_off(langs).as_deref(), &[pattern]);
        problems.extend(
            eager_repos(&fetched_repos(&external), lazy, langs, OS)
                .into_iter()
                .map(|problem| format!("{pattern} {problem}")),
        );
    }
    problems
}

fn eager_checks_in_turn(
    case: &Case,
    lazy: &BTreeMap<String, BTreeSet<String>>,
    owners: &RepoOwners,
    root_lang: &str,
) -> Vec<String> {
    let external = external_dir(case);
    let mut seen = BTreeSet::new();
    let mut problems = Vec::new();
    expunge(case);
    for &(pattern, linter_langs) in CHECKS_IN_TURN {
        plan_checks(case, &[root_lang], pattern);
        let fetched = fetched_repos(&external);
        let added: BTreeSet<String> = fetched.difference(&seen).cloned().collect();
        let langs = [&[root_lang], linter_langs].concat();
        problems.extend(
            eager_repos(&added, lazy, &langs, OS)
                .into_iter()
                .map(|problem| format!("the checks of {pattern}: {problem}")),
        );
        problems.extend(
            owners
                .owned_by("rust", &added)
                .into_iter()
                .map(|repo| format!("the checks of {pattern} fetch @@{repo}, which Rust owns")),
        );
        seen = fetched;
    }
    problems
}

fn found_linters(case: &Case) -> (LinterClasses, BTreeMap<String, BTreeSet<String>>) {
    let registry = linters(&runfile("DX_LINTERS")).unwrap_or_else(|error| panic!("{error}"));
    let classes = LinterClasses::parse(&runfile("DX_LINTER_CLASSES"))
        .unwrap_or_else(|error| panic!("{error}"));
    let go = runfile("DX_PREBUILT_GO_HUB_TARGETS");
    let go_targets: Vec<&str> = go.split_whitespace().collect();
    let found = linter_repos(&fetched_repos(&external_dir(case)), &registry, &go_targets);
    (classes, found)
}

#[inline]
#[must_use]
pub fn fetched_linter_of(case: &Case, lang: &str, capability: &str) -> bool {
    let (classes, found) = found_linters(case);
    classes
        .serves(lang, capability, &found)
        .unwrap_or_else(|error| panic!("{error}"))
}

#[inline]
#[must_use]
pub fn foreign_linters(case: &Case, lang: &str) -> Vec<String> {
    let (classes, found) = found_linters(case);
    assert!(!found.is_empty(), "the {lang} checks fetched no linter");
    classes
        .foreign_linter_problems(lang, &found)
        .unwrap_or_else(|error| panic!("{error}"))
}

fn foreign_linters_in_turn(case: &Case, root_lang: &str, turns: &[&str]) -> Vec<String> {
    let mut problems = Vec::new();
    for &lang in turns {
        expunge(case);
        let (package, langs) = if lang == root_lang {
            ("//:all".to_owned(), vec![root_lang])
        } else {
            (format!("//{lang}/..."), vec![root_lang, lang])
        };
        plan_checks(
            case,
            &langs,
            &format!("kind(\"^_{lang}_(format|lint|typecheck)_check rule$\", {package})"),
        );
        problems.extend(foreign_linters(case, lang));
    }
    problems
}

fn loads_of_the_quality_pins(case: &Case, lang: &str) -> Option<String> {
    let off = settings_off(&[lang]);
    let mut args = QUERY.to_vec();
    args.extend(off.as_deref());
    args.push("loadfiles(//:all)");
    let run = case.bazel(&args);
    assert!(run.status.success(), "bazel query: {}", run.combined());
    let files: Vec<&str> = run.stdout.split_whitespace().collect();
    assert!(
        files.iter().any(|file| file.ends_with("//core:defs.bzl")),
        "the consumer does not load core:defs.bzl"
    );
    files
        .iter()
        .find(|file| file.ends_with("dx_pins_data//:quality_pins_data.bzl"))
        .map(|file| format!("a consumer package loads {file}, the pins of every quality tool"))
}

fn checks_in(pattern: &str) -> String {
    let tagged = |tag: &str| format!("attr(tags, \"[\\[ ]{tag}[,\\]]\", {pattern})");
    format!("({} except {})", tagged("dx-check"), tagged("dx-output"))
}

fn check_targets(case: &Case, flag: Option<&str>, pattern: &str) -> Vec<String> {
    let query = checks_in(pattern);
    let mut args = QUERY.to_vec();
    args.extend(flag);
    args.push(&query);
    let listed = case.bazel(&args);
    assert!(
        listed.status.success(),
        "bazel query: {}",
        listed.combined()
    );
    let checks: Vec<String> = listed
        .stdout
        .split_whitespace()
        .map(str::to_owned)
        .collect();
    assert!(!checks.is_empty(), "{pattern} has no check target");
    checks
}

fn fetch_ceilings() -> String {
    match std::env::var("DX_FETCH_CEILINGS") {
        Err(std::env::VarError::NotPresent) => String::new(),
        value => value.expect("DX_FETCH_CEILINGS"),
    }
}

fn over_ceiling(ceilings: &str, lang: &str, fetched: &BTreeSet<String>) -> Option<String> {
    let (_, ceiling) = ceilings
        .split_whitespace()
        .map(|entry| {
            entry
                .split_once('=')
                .expect("DX_FETCH_CEILINGS holds <lang>=<count>")
        })
        .find(|(name, _)| *name == lang)?;
    let ceiling: usize = ceiling
        .parse()
        .expect("a ceiling in DX_FETCH_CEILINGS is a number");
    (fetched.len() > ceiling).then(|| {
        format!(
            "fetches {} repos, over the ceiling of {ceiling} in BUILD.bazel:\n{}",
            fetched.len(),
            fetched.iter().cloned().collect::<Vec<_>>().join("\n")
        )
    })
}

fn plan_checks(case: &Case, langs: &[&str], pattern: &str) {
    let off = settings_off(langs);
    let checks = check_targets(case, off.as_deref(), pattern);
    let mut patterns = vec!["--skip_incompatible_explicit_targets"];
    patterns.extend(checks.iter().map(String::as_str));
    plan(case, "build", off.as_deref(), &patterns);
}

fn expunge(case: &Case) {
    let run = case.bazel(&["clean", "--expunge"]);
    assert!(run.status.success(), "bazel clean: {}", run.combined());
}

fn manifest_langs(rules: &Path) -> Vec<String> {
    dir_entries(rules)
        .into_iter()
        .filter(|dir| dir.join("lang.json").is_file())
        .filter_map(|dir| Some(dir.file_name()?.to_string_lossy().into_owned()))
        .collect()
}

fn builds_on(rules: &Path, lang: &str, key: &str) -> bool {
    let manifest = rules.join(lang).join("lang.json");
    let value: Value = serde_json::from_str(&dx_testing::read(&manifest))
        .unwrap_or_else(|error| panic!("{}: {error}", manifest.display()));
    value
        .get("platforms")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("{} lists no platforms", manifest.display()))
        .iter()
        .any(|platform| platform.as_str() == Some(key))
}

fn repo_owners(rules: &Path) -> RepoOwners {
    let manifests = dir_entries(rules)
        .into_iter()
        .filter_map(|dir| {
            let manifest = dir.join("lang.json");
            let lang = dir.file_name()?.to_string_lossy().into_owned();
            manifest.is_file().then_some((lang, manifest))
        })
        .map(|(lang, manifest)| {
            let value = serde_json::from_str(&dx_testing::read(&manifest))
                .unwrap_or_else(|error| panic!("{}: {error}", manifest.display()));
            (lang, value)
        })
        .collect();
    RepoOwners::new(&dx_testing::read(&rules.join("MODULE.bazel")), &manifests)
        .unwrap_or_else(|error| panic!("{error}"))
}

fn repos_after_query(case: &Case, external: &Path, query: &str) -> BTreeSet<String> {
    let mut args = QUERY.to_vec();
    args.push(query);
    let run = case.bazel(&args);
    assert!(run.status.success(), "bazel query: {}", run.combined());
    fetched_repos(external)
}

fn query_group(langs: &[&str], group: usize) -> String {
    let patterns_of = |first: usize| {
        let patterns: Vec<String> = langs
            .iter()
            .skip(first)
            .step_by(QUERY_GROUPS)
            .map(|lang| format!("//{lang}/..."))
            .collect();
        patterns.join(" + ")
    };
    if group > 0 {
        return format!("({})", patterns_of(group));
    }
    let others: Vec<String> = (1..QUERY_GROUPS).map(patterns_of).collect();
    format!("(//... except ({}))", others.join(" + "))
}

fn repos_only_the_checks_load(case: &Case, external: &Path, packages: &str) -> Vec<String> {
    let unchecked = repos_after_query(
        case,
        external,
        &format!(
            "deps({packages} except {}) + {RULE_PACKS}",
            checks_in(packages)
        ),
    );
    let checked = repos_after_query(case, external, &format!("deps({packages})"));
    checked
        .difference(&unchecked)
        .map(|repo| format!("a plain query of the checks fetches @@{repo}; reach it through a helper or tool of //config"))
        .collect()
}

fn plan(case: &Case, command: &str, flag: Option<&str>, patterns: &[&str]) {
    // Why: analysis fetches every repository of a build, and the stub pins cannot run. A cquery would also analyse the manual targets that a plain build skips.
    let mut args = vec![command, "--nobuild"];
    args.extend(flag);
    args.extend(patterns);
    let run = case.bazel(&args);
    assert!(run.status.success(), "bazel {command}: {}", run.combined());
}

#[inline]
pub fn assert_reads_only_analysis_inputs(case: &Case, rules: &Path) {
    assert_eq!(
        placeholder_inputs(
            &case.root().join("MODULE.bazel.lock"),
            &external_dir(case),
            rules
        ),
        Vec::<String>::new(),
        "the consumer reads a rules_dx file that analysis_srcs drops"
    );
}

fn external_dir(case: &Case) -> PathBuf {
    let info = case.bazel(&["info", "output_base"]);
    assert!(info.status.success(), "bazel info: {}", info.combined());
    Path::new(info.stdout.trim()).join("external")
}

fn dir_entries(dir: &Path) -> Vec<PathBuf> {
    fs::read_dir(dir)
        .unwrap_or_else(|error| panic!("{}: {error}", dir.display()))
        .map(|entry| {
            entry
                .unwrap_or_else(|error| panic!("{}: {error}", dir.display()))
                .path()
        })
        .collect()
}

fn fetched_repos(external: &Path) -> BTreeSet<String> {
    dir_entries(external)
        .into_iter()
        .filter(|path| path.is_dir())
        .filter_map(|path| Some(path.file_name()?.to_string_lossy().into_owned()))
        .collect()
}

fn foreign_docs_problems(
    case: &Case,
    lang: &str,
    fragments: &[&str],
    targets: &[&str],
) -> Vec<String> {
    let docs_only = format!(
        "deps(@@//dx_prebuilt_guard:docs) except deps({})",
        targets.join(" + ")
    );
    let docs = cquery(case, "--output=label", &docs_only);
    assert!(docs.status.success(), "bazel cquery: {}", docs.combined());
    foreign_docs_labels(&docs.stdout, fragments)
        .into_iter()
        .map(|label| format!("{lang} docs reach {label}"))
        .collect()
}

fn host() -> Result<String, String> {
    let os = match OS {
        os @ ("linux" | "macos" | "windows") => os,
        other => return Err(format!("no registry platform for os {other}")),
    };
    let cpu = match ARCH {
        "x86_64" => "x86_64",
        "aarch64" => "arm64",
        other => return Err(format!("no registry platform for cpu {other}")),
    };
    Ok(format!("{os}_{cpu}"))
}

fn host_tools(registry: &str, key: &str) -> BTreeMap<String, String> {
    registry
        .lines()
        .filter_map(|line| {
            let mut fields = line.split_whitespace();
            let (tool, platform) = (fields.next()?, fields.next()?);
            (platform == key || platform == "any").then(|| (tool.to_owned(), platform.to_owned()))
        })
        .collect()
}

fn hub(tool: &str) -> &'static str {
    if GAZELLE_TOOLS.contains(&tool) {
        "dx_gazelle"
    } else {
        "dx_prebuilt"
    }
}

fn hub_targets(tool: &str, names: &HubNames, bundle: &[BundleTool]) -> Vec<String> {
    if let Some(python) = bundle.iter().find(|python| python.name == tool) {
        return vec![python.hub_target()];
    }
    let hub = hub(tool);
    match tool {
        "dx" => core::iter::once(format!("@@rules_dx++{hub}+{hub}//:dx"))
            .chain(
                names
                    .dx
                    .split_whitespace()
                    .map(|name| format!("@@rules_dx++{hub}+{hub}//dx:{name}")),
            )
            .collect(),
        "go" => names
            .go
            .split_whitespace()
            .map(|name| format!("@@rules_dx++{hub}+{hub}//:{name}"))
            .collect(),
        _ if names.libraries.split_whitespace().any(|name| name == tool) => {
            vec![format!("@@rules_dx++{hub}+{hub}//:{tool}_deploy.jar")]
        }
        _ => vec![format!("@@rules_dx++{hub}+{hub}//:{tool}")],
    }
}

#[inline]
#[must_use]
pub fn placeholder_inputs(lock: &Path, external: &Path, rules: &Path) -> Vec<String> {
    let key = dx_testing::env_text("DX_ANALYSIS_PLACEHOLDER");
    let placeholder = dx_testing::rlocation(key.trim())
        .and_then(fs::canonicalize)
        .unwrap_or_else(|error| panic!("DX_ANALYSIS_PLACEHOLDER: {error}"));
    let mut recorded = if lock.is_file() {
        dx_testing::read(lock)
    } else {
        String::new()
    };
    recorded.push_str(&recorded_inputs(external));
    recorded_rules_dx_inputs(&recorded)
        .into_iter()
        .filter(|entry| !real_input(&rules.join(&entry.0), entry.1, &placeholder))
        .map(|entry| {
            format!(
                "a repository reads {} ({:?}), which analysis_srcs leaves out or replaces with a placeholder",
                entry.0, entry.1
            )
        })
        .chain(unfiltered_tree(rules, &placeholder))
        .collect()
}

fn unfiltered_tree(rules: &Path, placeholder: &Path) -> Option<String> {
    (!holds_placeholder(rules, placeholder)).then(|| {
        format!(
            "{} replaces no file with a placeholder, so no read of a dropped file can show; take //tools/testing/consumer:guard_module_srcs as data",
            rules.display()
        )
    })
}

fn holds_placeholder(dir: &Path, placeholder: &Path) -> bool {
    dir_entries(dir).iter().any(|path| {
        if path.is_dir() {
            holds_placeholder(path, placeholder)
        } else {
            path.file_name() != placeholder.file_name()
                && fs::canonicalize(path).is_ok_and(|real| real == placeholder)
        }
    })
}

fn recorded_inputs(external: &Path) -> String {
    let mut recorded = String::new();
    for path in dir_entries(external) {
        if let Some(file) = marker(&path).filter(|found| found.is_file()) {
            recorded.push_str(&dx_testing::read(&file));
            recorded.push('\n');
        }
    }
    recorded
}

fn marker(entry: &Path) -> Option<PathBuf> {
    // Why: Bazel moves the marker of a repo it caches next to the contents that external/<repo> links to.
    if let Ok(contents) = fs::read_link(entry) {
        let mut name = contents.into_os_string();
        name.push(".recorded_inputs");
        return Some(PathBuf::from(name));
    }
    entry
        .extension()
        .is_some_and(|extension| extension == "marker")
        .then(|| entry.to_owned())
}

fn rooted(platform: &str, langs: &[&str]) -> bool {
    platform != "any" || langs.iter().any(|lang| JVM_LANGS.contains(lang))
}

fn runfile(var: &str) -> String {
    let path = dx_testing::rlocation(dx_testing::env_text(var).trim())
        .unwrap_or_else(|error| panic!("{var}: {error}"));
    dx_testing::read(&path)
}

fn stub_pins(
    tools: &BTreeMap<String, String>,
    targeted: &BTreeMap<String, Vec<String>>,
    bundle: &[BundleTool],
    host: (&str, &str),
) -> String {
    let stubs = PathBuf::from(dx_testing::env_text("TEST_TMPDIR").trim()).join("stubs");
    let mut tags = String::from(
        "dx_prebuilt = use_extension(\"@rules_dx//core:extensions.bzl\", \"dx_prebuilt\")\n\
         dx_gazelle = use_extension(\"@rules_dx//core:extensions.bzl\", \"dx_gazelle\")\n",
    );
    let mut pin = |tool: &str, stub: &Path, os: &str, cpu: &str| {
        let sha256 = dx_testing::sha256_file(stub).unwrap_or_else(|error| panic!("{error}"));
        tags.push_str(&asset_tag(tool, os, cpu, &stub_url(stub), &sha256));
    };
    for (tool, platform) in tools {
        if targeted.contains_key(tool) {
            continue;
        }
        let (os, cpu) = if platform == "any" {
            ("any", "any")
        } else {
            host
        };
        let stub = stubs.join(tool);
        if let Some(python) = bundle.iter().find(|python| &python.name == tool) {
            let archive =
                stub_bundle(python).unwrap_or_else(|error| panic!("stub {tool} archive: {error}"));
            fs::create_dir_all(&stubs)
                .and_then(|()| fs::write(&stub, archive))
                .unwrap_or_else(|error| panic!("write {}: {error}", stub.display()));
        } else {
            dx_testing::write(&stub, format!("stub {tool}\n"));
        }
        pin(tool, &stub, os, cpu);
    }
    for (tool, keys) in targeted {
        let stub = stubs.join(tool);
        dx_testing::write(&stub, format!("stub {tool}\n"));
        for target_key in keys {
            let (os, cpu) = release_platform(target_key)
                .unwrap_or_else(|| panic!("{tool}: registry key {target_key}"));
            pin(tool, &stub, os, cpu);
        }
    }
    tags
}

fn released_elsewhere(
    registry: &str,
    bundle: &[BundleTool],
    host: &BTreeMap<String, String>,
) -> BTreeMap<String, Vec<String>> {
    let names: Vec<&str> = bundle
        .iter()
        .map(|python| python.name.as_str())
        .filter(|name| !host.contains_key(*name))
        .collect();
    target_keys(registry, &names.join(" "))
}

fn target_keys(registry: &str, names: &str) -> BTreeMap<String, Vec<String>> {
    let wanted: Vec<&str> = names.split_whitespace().collect();
    let mut keys: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for line in registry.lines() {
        let mut fields = line.split_whitespace();
        if let (Some(tool), Some(key)) = (fields.next(), fields.next())
            && wanted.contains(&tool)
        {
            keys.entry(tool.to_owned())
                .or_default()
                .push(key.to_owned());
        }
    }
    keys
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_fetch_ceiling_binds_only_its_own_language() {
        let fetched = BTreeSet::from(["first".to_owned(), "second".to_owned()]);
        let ceilings = "java=1 scala=2";
        let problem = over_ceiling(ceilings, "java", &fetched).expect("java is over its ceiling");
        assert!(problem.contains("first\nsecond"), "{problem}");
        assert_eq!(over_ceiling(ceilings, "scala", &fetched), None);
        assert_eq!(over_ceiling(ceilings, "typescript", &fetched), None);
        assert_eq!(over_ceiling("", "java", &fetched), None);
    }

    #[test]
    fn asset_tags_go_to_the_hub_that_serves_the_tool() {
        assert!(
            asset_tag("gazelle", "linux", "x86_64", "file:///g", "ab")
                .starts_with("dx_gazelle.asset(name = \"gazelle\"")
        );
        assert!(
            asset_tag("selene", "linux", "x86_64", "file:///s", "ab")
                .starts_with("dx_prebuilt.asset(name = \"selene\"")
        );
        let names = HubNames {
            dx: "lua_lock\nperl_lock\n".to_owned(),
            go: "dx_golint\ndx_modfmt\n".to_owned(),
            libraries: "pmd_patch\n".to_owned(),
        };
        let bundle =
            bundle_tools("ansible_lint_tool ansible_lint\nyamllint yamllint\n").expect("parses");
        assert_eq!(
            hub_targets("gazelle", &names, &bundle),
            ["@@rules_dx++dx_gazelle+dx_gazelle//:gazelle"]
        );
        assert_eq!(
            hub_targets("pmd_patch", &names, &bundle),
            ["@@rules_dx++dx_prebuilt+dx_prebuilt//:pmd_patch_deploy.jar"]
        );
        assert_eq!(
            hub_targets("dx", &names, &bundle),
            [
                "@@rules_dx++dx_prebuilt+dx_prebuilt//:dx",
                "@@rules_dx++dx_prebuilt+dx_prebuilt//dx:lua_lock",
                "@@rules_dx++dx_prebuilt+dx_prebuilt//dx:perl_lock",
            ]
        );
        assert_eq!(
            hub_targets("yamllint", &names, &bundle),
            ["@@rules_dx++dx_prebuilt+dx_prebuilt//:python_tool_yamllint"]
        );
        assert_eq!(
            hub_targets("ansible_lint_tool", &names, &bundle),
            ["@@rules_dx++dx_prebuilt+dx_prebuilt//:python_tool_ansible_lint_tool"]
        );
        assert_eq!(
            hub_targets("go", &names, &bundle),
            [
                "@@rules_dx++dx_prebuilt+dx_prebuilt//:dx_golint",
                "@@rules_dx++dx_prebuilt+dx_prebuilt//:dx_modfmt",
            ]
        );
    }

    #[test]
    fn host_tools_keep_the_host_key_and_jars() {
        let registry = "dx linux_x86_64 dx-linux-x86_64\ndx macos_arm64 dx-macos-arm64\njmh_generate any dx-jmh-generate-any.jar\nhlint linux_arm64 dx-hlint-linux-arm64\n";
        assert_eq!(
            host_tools(registry, "linux_x86_64"),
            BTreeMap::from([
                ("dx".to_owned(), "linux_x86_64".to_owned()),
                ("jmh_generate".to_owned(), "any".to_owned()),
            ])
        );
    }

    #[test]
    fn a_python_tool_without_an_archive_for_the_host_is_pinned_on_the_others() {
        let registry = "yamllint linux_x86_64 y\nyamllint macos_arm64 y\ndx linux_x86_64 d\n";
        let bundle = bundle_tools("yamllint yamllint\n").expect("parses");
        for (key, elsewhere) in [
            (
                "windows_arm64",
                BTreeMap::from([(
                    "yamllint".to_owned(),
                    vec!["linux_x86_64".to_owned(), "macos_arm64".to_owned()],
                )]),
            ),
            ("linux_x86_64", BTreeMap::new()),
        ] {
            assert_eq!(
                released_elsewhere(registry, &bundle, &host_tools(registry, key)),
                elsewhere,
                "{key}"
            );
        }
    }

    #[test]
    fn only_jvm_consumers_root_the_jar_tools() {
        assert!(rooted("linux_x86_64", &["go"]));
        assert!(rooted("linux_x86_64", &["java"]));
        assert!(!rooted("any", &["go"]));
        assert!(rooted("any", &["java"]));
        assert!(rooted("any", &["kotlin"]));
        assert!(rooted("any", &["scala"]));
        assert!(rooted("any", &["go", "scala"]));
    }

    #[test]
    fn recorded_inputs_cover_fetched_and_cached_repos() {
        let dir = dx_test_scratch::tempdir("dx-guard-external-");
        let external = dir.path().join("external");
        dx_testing::write(
            &external.join("@fetched.marker"),
            "FILE:@@rules_dx+//a.rs 1\n",
        );
        dx_testing::write(
            &external.join("fetched/file.txt"),
            "FILE:@@rules_dx+//b.rs 1\n",
        );
        let cache = dir.path().join("cache");
        dx_testing::write(&cache.join("entry/file.txt"), "");
        dx_testing::write(
            &cache.join("entry.recorded_inputs"),
            "FILE:@@rules_dx+//c.rs 1\n",
        );
        dx_testing::write(&cache.join("local/file.txt"), "");
        for (repo, contents) in [("cached", "entry"), ("overridden", "local")] {
            dx_os_sys_core::fs::link_dir(&cache.join(contents), &external.join(repo))
                .expect("link a repo");
        }
        let paths: Vec<String> = recorded_rules_dx_inputs(&recorded_inputs(&external))
            .into_keys()
            .collect();
        assert_eq!(paths, ["a.rs", "c.rs"]);
    }

    fn module_with_placeholder(dir: &Path) -> (PathBuf, PathBuf) {
        let rules = dir.join("rules");
        dx_testing::write(&rules.join("MODULE.bazel"), "");
        dx_testing::write(&rules.join("cli/src/BUILD.bazel"), "");
        let placeholder = rules.join("tools/srcs.placeholder");
        dx_testing::write(&placeholder, "");
        let placeholder = fs::canonicalize(&placeholder).expect("resolve the placeholder");
        (rules, placeholder)
    }

    #[test]
    fn a_tree_where_the_placeholder_replaces_no_file_is_a_problem() {
        let dir = dx_test_scratch::tempdir("dx-guard-unfiltered-");
        let (rules, placeholder) = module_with_placeholder(dir.path());
        assert!(unfiltered_tree(&rules, &placeholder).is_some());
    }

    #[cfg(unix)]
    #[test]
    fn a_tree_where_the_placeholder_replaces_a_file_is_accepted() {
        for dropped in ["tool.rs", "cli/src/tool.rs"] {
            let dir = dx_test_scratch::tempdir("dx-guard-filtered-");
            let (rules, placeholder) = module_with_placeholder(dir.path());
            dx_os_sys_core::fs::link_file(&placeholder, &rules.join(dropped))
                .expect("link the placeholder");
            assert_eq!(unfiltered_tree(&rules, &placeholder), None, "{dropped}");
        }
    }

    #[test]
    fn target_keys_list_every_registry_key_of_the_named_tools() {
        let registry = "dx linux_x86_64 dx-linux-x86_64\nkcov linux_arm64 dx-kcov-linux-arm64\nkcov linux_x86_64 dx-kcov-linux-x86_64\nruntime windows_arm64 dx-runtime-windows-arm64\n";
        assert_eq!(
            target_keys(registry, "kcov\nruntime\n"),
            BTreeMap::from([
                (
                    "kcov".to_owned(),
                    vec!["linux_arm64".to_owned(), "linux_x86_64".to_owned()]
                ),
                ("runtime".to_owned(), vec!["windows_arm64".to_owned()]),
            ])
        );
    }

    #[test]
    fn the_host_is_a_registry_key() {
        let key = host().unwrap();
        assert!(release_platform(&key).is_some(), "{key}");
    }
}
