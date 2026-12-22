extern crate alloc;

use alloc::collections::BTreeSet;
use dx_nested::compose::compose_consumer;
use prebuilt_guard::{guard_aspects, wrapper_bzl};
use serde_json::{Value, json};
use std::env;
use std::fs;
use std::io::{self, Write as _};
use std::path::Path;
use std::process::ExitCode;

fn commands(langs: &[&str]) -> Vec<&'static str> {
    dx_families::COMMAND_TARGETS
        .iter()
        .copied()
        .chain(
            langs
                .iter()
                .flat_map(|lang| dx_families::language_commands(lang)),
        )
        .map(dx_families::repo_relative)
        .collect()
}

fn resolvers(langs: &[&str]) -> Vec<String> {
    let roots: BTreeSet<String> = langs
        .iter()
        .copied()
        .flat_map(dx_families::resolvers)
        .collect();
    roots.into_iter().collect()
}

fn guard_consumer(
    snapshot: &str,
    langs: &[&str],
    scratch: &Path,
) -> Result<(Value, BTreeSet<String>), String> {
    let composed = compose_consumer(snapshot, langs, scratch)?;
    for (rel, text) in &composed.files {
        let path = scratch.join(rel);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|error| format!("{}: {error}", parent.display()))?;
        }
        fs::write(&path, text).map_err(|error| format!("{}: {error}", path.display()))?;
    }
    let tree = dx_adopt::SourceTree::settled(scratch);
    let mut marks = dx_adopt::file_extensions(&tree).map_err(|error| error.to_string())?;
    let content = dx_adopt::content_marks(&tree).map_err(|error| error.to_string())?;
    marks.extend(content.found);
    let table = json!({
        "commands": commands(langs),
        "consumer": composed.to_value(),
        "langs": langs,
        "resolvers": resolvers(langs),
    });
    Ok((table, marks))
}

fn read(path: &str) -> Result<String, String> {
    fs::read_to_string(path).map_err(|error| format!("{path}: {error}"))
}

fn run(
    out: &str,
    wrapper: &str,
    snapshot: &str,
    inputs: &str,
    langs: &[&str],
) -> Result<(), String> {
    let scratch = Path::new(out).with_extension("tree");
    if scratch.exists() {
        fs::remove_dir_all(&scratch).map_err(|error| format!("{}: {error}", scratch.display()))?;
    }
    fs::create_dir_all(&scratch).map_err(|error| format!("{}: {error}", scratch.display()))?;
    let (table, marks) = guard_consumer(&read(snapshot)?, langs, &scratch)?;
    fs::remove_dir_all(&scratch).map_err(|error| format!("{}: {error}", scratch.display()))?;
    fs::write(out, format!("{table:#}\n")).map_err(|error| format!("{out}: {error}"))?;
    let (check, docs) = guard_aspects(&read(inputs)?, &marks)?;
    fs::write(wrapper, wrapper_bzl(&check, &docs)).map_err(|error| format!("{wrapper}: {error}"))
}

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    let [out, wrapper, snapshot, inputs, langs @ ..] = args.as_slice() else {
        writeln!(
            io::stderr().lock(),
            "usage: guard_consumer <out.json> <wrapper.bzl> <consumer.json> <guard_inputs.json> <lang>..."
        )
        .unwrap_or_default();
        return ExitCode::FAILURE;
    };
    let names: Vec<&str> = langs.iter().map(String::as_str).collect();
    match run(out, wrapper, snapshot, inputs, &names) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            writeln!(io::stderr().lock(), "guard_consumer: {error}").unwrap_or_default();
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commands_name_the_shared_and_language_targets() {
        assert_eq!(
            commands(&["go", "rust"]),
            [
                "dx:generate",
                "dx:generate_check",
                "deploy/private/release/cosign:cosign",
                "core/quality/artifacts:gitleaks",
                "core/quality/artifacts:trivy",
                "dx/launch:dx",
                "dx:env",
                "dx:codegen",
                "tools/docs/site/mdbook:scope_tools",
                "go/private/tools:go",
                "go/private/ide:gopackagesdriver",
                "rust/private/ide:discover",
                "rust/private/ide:flycheck",
            ]
        );
        assert!(commands(&[]).contains(&"dx/launch:dx"));
    }

    #[test]
    fn resolvers_name_the_hub_resolvers_of_the_languages() {
        assert_eq!(
            resolvers(&["go", "zig", "perl", "d", "zig", "dart", "csharp"]),
            [
                "@rules_dx//csharp/private/tools/lock",
                "@rules_dx//d/private/tools/lock",
                "@rules_dx//dart/private/tools/lock",
                "@rules_dx//perl/private/tools/lock",
                "@rules_dx//zig/private/tools/lock",
            ]
        );
        assert_eq!(resolvers(&["go", "kotlin"]), Vec::<String>::new());
    }

    #[test]
    fn guard_consumer_marks_the_composed_tree() {
        let snapshot = r#"{
            "go/tests/consumer/BUILD.bazel": "go_library()",
            "go/tests/consumer/main.go": "package main",
            "go/tests/consumer/consumer.MODULE.bazel": "module(name = \"m\")\n"
        }"#;
        let dir = dx_test_scratch::tempdir("dx-guard-consumer-");
        let (table, marks) = guard_consumer(snapshot, &["go"], dir.path()).unwrap();
        for mark in [".go", ".bazel", ".patch"] {
            assert!(marks.contains(mark), "{mark} in {marks:?}");
        }
        assert_eq!(table["langs"], json!(["go"]));
        assert_eq!(
            table["consumer"]["files"]["main.go"].as_str(),
            Some("package main")
        );
    }
}
