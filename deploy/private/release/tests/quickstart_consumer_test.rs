//! Runs the README quickstart (its `dx init` without generate) as written, against this checkout.

use dx_nested::{self as nested, Case, compose, footprint, plain_fixture};
use dx_testing::{read_text, resolve_runfiles, rules_dx_source, write_text};
use std::path::{Path, PathBuf};
use release_consumer::{external_repos, init_consumer, run_in};

const TEST: &str = "quickstart_consumer_test";

/// The fenced code blocks under `## Quickstart`, each as its lines.
fn quickstart_blocks(readme: &str) -> Vec<Vec<String>> {
    let mut blocks = Vec::new();
    let mut in_section = false;
    let mut block: Option<Vec<String>> = None;
    for line in readme.lines() {
        if let Some(lines) = block.as_mut() {
            if line.starts_with("```") {
                blocks.extend(block.take());
            } else {
                lines.push(line.to_owned());
            }
        } else if line.starts_with("## ") {
            in_section = line == "## Quickstart";
        } else if in_section && line.starts_with("```") {
            block = Some(Vec::new());
        }
    }
    blocks
}

/// The README `dx init` command for this platform, split into arguments after `dx`.
fn init_args(blocks: &[Vec<String>]) -> Vec<String> {
    let command = if cfg!(windows) {
        blocks[1][0].as_str()
    } else {
        blocks[0][0].as_str()
    };
    let mut words = command.split_whitespace().map(str::to_owned);
    assert_eq!(words.next().as_deref(), Some("dx"), "{command}");
    words.collect()
}

#[test]
fn the_readme_quickstart_runs_as_written() {
    let source = rules_dx_source().unwrap_or_else(|error| panic!("{error}"));
    let readme = read_text(&source.join("README.md"));
    let blocks = quickstart_blocks(&readme);
    assert_eq!(
        blocks[0],
        ["dx init --apply", "tools/dx test //..."],
        "the first quickstart block sets the project up and tests it"
    );
    assert_eq!(
        blocks[1],
        ["dx init --apply --accept-license visual-studio-build-tools"],
        "the second quickstart block is the Windows setup"
    );

    let case = nested::case("quickstart_readme");
    let dx = resolve_runfiles(&std::env::var("DX_BIN").expect("DX_BIN must name dx"));
    // The unreleased rules_dx resolves only after the overrides; adopt-polyglot's
    // consumer_test covers generate.
    let mut args = init_args(&blocks);
    args.push("--no-generate".to_owned());
    init_consumer(&case, &source, &dx, &args, TEST);
    case.use_lock("release_quickstart");

    let root_build_path = case.root().join("BUILD.bazel");
    let root_build = read_text(&root_build_path);
    std::fs::remove_file(&root_build_path)
        .unwrap_or_else(|error| panic!("remove root BUILD.bazel: {error}"));
    assert!(
        !case.root().join("BUILD.bazel").exists() && !case.root().join("BUILD").exists(),
        "the quickstart consumer has no root package"
    );
    write_text(
        &case.root().join("app/BUILD.bazel"),
        "load(\"@rules_dx//rust:defs.bzl\", \"rust_library\")\n\nrust_library(\n    name = \"app\",\n    srcs = [\"lib.rs\"],\n    crate_root = \"lib.rs\",\n)\n",
    );
    write_text(
        &case.root().join("app/lib.rs"),
        "//! A Rust target in a consumer with no root package.\n\n/// Returns the answer.\n#[must_use]\npub fn answer() -> u32 {\n    42\n}\n",
    );
    run_in(
        TEST,
        &case,
        &["build", "//app"],
        "build a rust target with no root package",
    );
    run_in(
        TEST,
        &case,
        &["run", "@rules_dx//dx/launch:dx", "--", "check", "//app/..."],
        "dx check //app/... on a Rust-only package",
    );
    let repos = external_repos(&case);
    let fetched: Vec<&str> = repos
        .split(' ')
        .filter(|name| name.contains("+dx_biome_") || name.contains("+dx_vale_"))
        .collect();
    assert!(
        fetched.is_empty(),
        "a check scoped to a Rust-only package fetches no biome or vale repo: {fetched:?}"
    );
    std::fs::remove_dir_all(case.root().join("app"))
        .unwrap_or_else(|error| panic!("remove app: {error}"));
    write_text(&root_build_path, &root_build);
    let core = load_budget("DX_CORE_BUDGET");
    let python = load_budget("DX_PYTHON_CONSUMER_BUDGET");
    let mut failures = Vec::new();
    test_on_a_fresh_server(&case, "dx test //...");
    failures.extend(warm_failure(&case, "core", &core));
    // `after_test` also counts the repos the `dx check //app/...` step fetched.
    failures.extend(footprint_failure(&case, "core", &core, "after_test"));
    run_in(
        TEST,
        &case,
        &["run", "@rules_dx//dx/launch:dx", "--", "check", "//..."],
        "dx check //...",
    );
    failures.extend(footprint_failure(&case, "core", &core, "after_check"));
    write_python_package(&case);
    let started = std::time::Instant::now();
    test_on_a_fresh_server(&case, "dx test //... with a Python package");
    eprintln!("fetch python after_test: {}s", started.elapsed().as_secs());
    failures.extend(warm_failure(&case, "python", &python));
    failures.extend(footprint_failure(&case, "python", &python, "after_test"));
    let started = std::time::Instant::now();
    run_in(
        TEST,
        &case,
        &["run", "@rules_dx//dx/launch:dx", "--", "check", "//..."],
        "dx check //... with a Python package",
    );
    eprintln!("fetch python after_check: {}s", started.elapsed().as_secs());
    failures.extend(footprint_failure(&case, "python", &python, "after_check"));
    let repos = external_repos(&case);
    let built: Vec<&str> = repos
        .split(' ')
        .filter(|name| name.contains("+project__dx_"))
        .collect();
    assert!(
        built.is_empty(),
        "the Python tools come from their archives, not a source build: {built:?}"
    );
    // A workspace of its own keeps the languages' extensions out of the quickstart lock budget.
    if cfg!(target_os = "linux") {
        let languages = nested::case("quickstart_languages");
        init_consumer(&languages, &source, &dx, &args, TEST);
        languages.use_lock("release_quickstart_languages");
        for lang in ["java", "rust"] {
            failures.extend(language_failure(&languages, lang));
        }
        failures.extend(go_failures(&languages, &source, &dx, &args));
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

fn test_on_a_fresh_server(case: &Case, what: &str) {
    let shutdown = case.bazel(&["shutdown"]);
    assert!(
        shutdown.status.success(),
        "bazel shutdown: {}",
        shutdown.combined()
    );
    run_in(
        TEST,
        case,
        &["run", "@rules_dx//dx/launch:dx", "--", "test", "//..."],
        what,
    );
}

fn footprint_failure(
    case: &Case,
    name: &str,
    budget: &serde_json::Value,
    stage: &str,
) -> Option<String> {
    release_consumer::stage(TEST, &format!("measure {name} {stage}"));
    let measured = plain_fixture::measure_case(case).unwrap_or_else(|error| panic!("{error}"));
    eprintln!("footprint {name} {stage}: {}", measured.to_json());
    if !cfg!(target_os = "linux") {
        return None;
    }
    footprint::check_budget(&measured, &budget[stage])
        .err()
        .map(|error| format!("{name} {stage}:\n{error}\nrepos: {}", external_repos(case)))
}

fn warm_failure(case: &Case, name: &str, budget: &serde_json::Value) -> Option<String> {
    release_consumer::stage(TEST, &format!("measure {name} warm after_test"));
    let measured = plain_fixture::measure_warm(case).unwrap_or_else(|error| panic!("{error}"));
    eprintln!("warm {name} after_test: {}", measured.to_json());
    if !cfg!(target_os = "linux") {
        return None;
    }
    footprint::check_warm_budget(&measured, &budget["after_test"])
        .err()
        .map(|error| format!("{name} warm after_test:\n{error}"))
}

fn write_language(case: &Case, lang: &str) -> PathBuf {
    let snapshot = dx_testing::rlocation(dx_testing::env_text("DX_CONSUMER_JSON").trim())
        .unwrap_or_else(|error| panic!("DX_CONSUMER_JSON: {error}"));
    let snapshot = read_text(&snapshot);
    let files = compose::consumer_fixtures(&snapshot, &[lang])
        .unwrap_or_else(|error| panic!("{lang} consumer fixture: {error}"));
    let package = case.root().join(lang);
    for (rel, text) in files
        .iter()
        .filter(|(rel, _)| rel.as_str() != "consumer.MODULE.bazel")
    {
        write_text(&package.join(rel), text);
    }
    package
}

fn remove_package(package: &Path) {
    std::fs::remove_dir_all(package)
        .unwrap_or_else(|error| panic!("remove {}: {error}", package.display()));
}

fn language_failure(case: &Case, lang: &str) -> Option<String> {
    let budget = load_budget(&format!("DX_{}_CONSUMER_BUDGET", lang.to_uppercase()));
    let package = write_language(case, lang);
    test_on_a_fresh_server(case, &format!("dx test //... with a {lang} package"));
    let failure = warm_failure(case, lang, &budget);
    remove_package(&package);
    failure
}

struct GoCost {
    go_toolchains: u64,
    footprint: footprint::Footprint,
}

fn go_cost(case: &Case, name: &str) -> GoCost {
    let warm = plain_fixture::measure_warm(case).unwrap_or_else(|error| panic!("{error}"));
    let footprint = plain_fixture::measure_case(case).unwrap_or_else(|error| panic!("{error}"));
    eprintln!(
        "{name}: {} {}",
        warm.to_json(),
        footprint.to_json()
    );
    GoCost {
        go_toolchains: warm
            .toolchains_by_source
            .iter()
            .filter(|(source, _)| source.contains("go_sdk"))
            .map(|(_, count)| count)
            .sum(),
        footprint,
    }
}

fn go_failures(plain: &Case, source: &Path, dx: &Path, init: &[String]) -> Vec<String> {
    let budget = load_budget("DX_GO_CONSUMER_BUDGET");
    let package = write_language(plain, "go");
    test_on_a_fresh_server(plain, "dx test //... with a go package");
    let mut failures: Vec<String> = warm_failure(plain, "go", &budget).into_iter().collect();
    let before = go_cost(plain, "go");
    let plain_fetches = fetches_in_a_copy(plain, "quickstart_go_again");
    remove_package(&package);

    let patched = nested::case("quickstart_go_patched");
    init_consumer(&patched, source, dx, init, TEST);
    patched.use_lock("release_quickstart_go_patched");
    write_language(&patched, "go");
    let plan = dx_adopt::plan_user_patches(patched.root())
        .unwrap_or_else(|error| panic!("plan the rules_dx patches: {error}"));
    assert!(plan.notes.is_empty(), "{:?}", plan.notes);
    dx_adopt::user_patches::apply(patched.root(), &plan)
        .unwrap_or_else(|error| panic!("write the rules_dx patches: {error}"));
    test_on_a_fresh_server(&patched, "dx test //... with a go package and the rules_dx patches");
    let after = go_cost(&patched, "go patched");
    if after.go_toolchains >= before.go_toolchains {
        failures.push(format!(
            "the rules_dx patches register {} Go SDK toolchains, and the consumer without them {}",
            after.go_toolchains, before.go_toolchains
        ));
    }
    if after.footprint.lock_extensions != before.footprint.lock_extensions {
        failures.push(format!(
            "the rules_dx patches evaluate {} module extensions, and the consumer without them {}",
            after.footprint.lock_extensions, before.footprint.lock_extensions
        ));
    }
    if after.footprint.external_repos > before.footprint.external_repos {
        failures.push(format!(
            "the rules_dx patches fetch {} repositories, and the consumer without them {}",
            after.footprint.external_repos, before.footprint.external_repos
        ));
    }

    let fetches = fetches_in_a_copy(&patched, "quickstart_go_patched_again");
    if fetches.archives.len() > plain_fetches.archives.len() {
        failures.push(format!(
            "the rules_dx patches download {} archives, and the consumer without them {}: {:?} against {:?}",
            fetches.archives.len(),
            plain_fetches.archives.len(),
            fetches.archives.values().collect::<Vec<_>>(),
            plain_fetches.archives.values().collect::<Vec<_>>()
        ));
    }
    let include = read_text(&patched.root().join("third_party/rules_dx/rules_dx.MODULE.bazel"));
    let refetched: Vec<&String> = fetches
        .ran
        .iter()
        .filter(|repo| {
            include.split("module_name = \"").skip(1).any(|rest| {
                let module = rest.split('"').next().unwrap_or_default();
                repo.trim_start_matches('@') == format!("{module}+")
            })
        })
        .collect();
    if !refetched.is_empty() {
        failures.push(format!(
            "a second workspace fetched patched modules again instead of reading the repository contents cache: {refetched:?}"
        ));
    }
    failures
}

fn fetches_in_a_copy(case: &Case, name: &str) -> nested::record::Fetches {
    let copy = nested::case(name);
    copy_workspace(case.root(), copy.root());
    let mut fetches = nested::record::Fetches::default();
    let run = copy.bazel_logged(&["build", "--nobuild", "//go/..."], &mut fetches);
    assert!(run.status.success(), "{name}: {}", run.combined());
    eprintln!("{name}: ran {:?}, archives {:?}", fetches.ran, fetches.archives);
    fetches
}

fn copy_workspace(from: &Path, to: &Path) {
    for entry in std::fs::read_dir(from).unwrap_or_else(|error| panic!("read {}: {error}", from.display())) {
        let entry = entry.unwrap_or_else(|error| panic!("read {}: {error}", from.display()));
        let name = entry.file_name();
        let kind = entry
            .file_type()
            .unwrap_or_else(|error| panic!("stat {}: {error}", entry.path().display()));
        if kind.is_symlink() || name.to_string_lossy().starts_with("bazel-") {
            continue;
        }
        let target = to.join(&name);
        if kind.is_dir() {
            std::fs::create_dir_all(&target)
                .unwrap_or_else(|error| panic!("create {}: {error}", target.display()));
            copy_workspace(&entry.path(), &target);
        } else {
            std::fs::copy(entry.path(), &target)
                .unwrap_or_else(|error| panic!("copy {}: {error}", target.display()));
        }
    }
}

fn load_budget(variable: &str) -> serde_json::Value {
    let path =
        std::env::var(variable).unwrap_or_else(|_| panic!("{variable} must name the budget"));
    serde_json::from_str(&read_text(&resolve_runfiles(&path)))
        .unwrap_or_else(|error| panic!("{path}: {error}"))
}

/// Adds a Python-only package to the quickstart consumer: a library and its stdlib test.
fn write_python_package(case: &Case) {
    write_text(
        &case.root().join("greet/BUILD.bazel"),
        "load(\"@rules_dx//python:defs.bzl\", \"python_library\", \"python_test\")\n\npython_library(\n    name = \"greet\",\n    srcs = [\"greet.py\"],\n    imports = [\".\"],\n    visibility = [\"//visibility:public\"],\n)\n\npython_test(\n    name = \"greet_test\",\n    srcs = [\"greet_test.py\"],\n    imports = [\".\"],\n    runner = \"plain\",\n    deps = [\":greet\"],\n)\n",
    );
    write_text(
        &case.root().join("greet/greet.py"),
        "\"\"\"Greeting helper.\"\"\"\n\n\ndef greet(name: str) -> str:\n    \"\"\"Return a greeting for name.\"\"\"\n    return f\"Hello, {name}!\"\n",
    );
    write_text(
        &case.root().join("greet/greet_test.py"),
        "\"\"\"Stdlib test of greet.\"\"\"\n\nimport unittest\n\nfrom greet import greet\n\n\nclass GreetTest(unittest.TestCase):\n    \"\"\"Tests of greet.\"\"\"\n\n    def test_greet(self) -> None:\n        \"\"\"Greet the world by name.\"\"\"\n        assert greet(\"world\") == \"Hello, world!\"\n\n\nif __name__ == \"__main__\":\n    unittest.main()\n",
    );
}
