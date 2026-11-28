//! Runs the README quickstart (its `dx init` without generate) as written, against this checkout.

use dx_nested::{self as nested, Case, footprint, plain_fixture};
use dx_testing::{read_text, resolve_runfiles, rules_dx_source, write_text};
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
    run_in(
        TEST,
        &case,
        &["run", "@rules_dx//dx/launch:dx", "--", "test", "//..."],
        "dx test //...",
    );
    let core = load_budget("DX_CORE_BUDGET");
    let python = load_budget("DX_PYTHON_CONSUMER_BUDGET");
    let mut failures = Vec::new();
    let mut within_budget = |name: &str, budget: &serde_json::Value, stage: &str| {
        release_consumer::stage(TEST, &format!("measure {name} {stage}"));
        let measured = plain_fixture::measure_case(&case).unwrap_or_else(|error| panic!("{error}"));
        eprintln!("footprint {name} {stage}: {}", measured.to_json());
        if cfg!(target_os = "linux")
            && let Err(error) = footprint::check_budget(&measured, &budget[stage])
        {
            failures.push(format!(
                "{name} {stage}:\n{error}\nrepos: {}",
                external_repos(&case)
            ));
        }
    };
    // `after_test` also counts the repos the `dx check //app/...` step fetched.
    within_budget("core", &core, "after_test");
    run_in(
        TEST,
        &case,
        &["run", "@rules_dx//dx/launch:dx", "--", "check", "//..."],
        "dx check //...",
    );
    within_budget("core", &core, "after_check");
    write_python_package(&case);
    let started = std::time::Instant::now();
    run_in(
        TEST,
        &case,
        &["run", "@rules_dx//dx/launch:dx", "--", "test", "//..."],
        "dx test //... with a Python package",
    );
    eprintln!("fetch python after_test: {}s", started.elapsed().as_secs());
    within_budget("python", &python, "after_test");
    let started = std::time::Instant::now();
    run_in(
        TEST,
        &case,
        &["run", "@rules_dx//dx/launch:dx", "--", "check", "//..."],
        "dx check //... with a Python package",
    );
    eprintln!("fetch python after_check: {}s", started.elapsed().as_secs());
    within_budget("python", &python, "after_check");
    let repos = external_repos(&case);
    let built: Vec<&str> = repos
        .split(' ')
        .filter(|name| name.contains("+project__dx_"))
        .collect();
    assert!(
        built.is_empty(),
        "the Python tools come from their archives, not a source build: {built:?}"
    );
    assert!(failures.is_empty(), "{}", failures.join("\n"));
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
