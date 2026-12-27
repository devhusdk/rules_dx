extern crate alloc;

use alloc::collections::BTreeSet;
use dx_adopt::SourceTree;
use dx_nested::compose::{Composed, compose_consumer};
use dx_shipped_configs::SHIPPED_CONFIGS;
use dx_tool_sys::fs::remove_tree;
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

fn compose_at(snapshot: &str, langs: &[&str], scratch: &Path) -> Result<Composed, String> {
    let composed = compose_consumer(snapshot, langs, scratch)?;
    for (rel, text) in &composed.files {
        let path = scratch.join(rel);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|error| format!("{}: {error}", parent.display()))?;
        }
        fs::write(&path, text).map_err(|error| format!("{}: {error}", path.display()))?;
    }
    Ok(composed)
}

fn guard_consumer(snapshot: &str, langs: &[&str], scratch: &Path) -> Result<Value, String> {
    let composed = compose_at(snapshot, langs, scratch)?;
    Ok(json!({
        "commands": commands(langs),
        "consumer": composed.to_value(),
        "dx_preset": dx_preset_of(scratch)?,
        "langs": langs,
        "resolvers": resolvers(langs),
    }))
}

fn dx_preset_of(root: &Path) -> Result<String, String> {
    let files = SourceTree::settled(root)
        .generated(SHIPPED_CONFIGS)
        .map_err(|error| error.to_string())?;
    let preset = files
        .get(dx_preset::PRESET_FILE)
        .ok_or_else(|| format!("dx writes no {}", dx_preset::PRESET_FILE))?;
    String::from_utf8(preset.clone()).map_err(|error| error.to_string())
}

fn quality_marks(
    snapshot: &str,
    langs: &[&str],
    scratch: &Path,
) -> Result<BTreeSet<String>, String> {
    let _composed = compose_at(snapshot, langs, scratch)?;
    dx_adopt::consumer_quality_marks(&SourceTree::settled(scratch), &["//...".to_owned()])
        .map(|marks| marks.found)
        .map_err(|error| error.to_string())
}

fn read(path: &str) -> Result<String, String> {
    fs::read_to_string(path).map_err(|error| format!("{path}: {error}"))
}

fn in_scratch<T>(out: &str, compose: impl FnOnce(&Path) -> Result<T, String>) -> Result<T, String> {
    let scratch = Path::new(out).with_extension("tree");
    remove_tree(&scratch).map_err(|error| error.to_string())?;
    fs::create_dir_all(&scratch).map_err(|error| format!("{}: {error}", scratch.display()))?;
    let composed = compose(&scratch)?;
    remove_tree(&scratch).map_err(|error| error.to_string())?;
    Ok(composed)
}

fn run(args: &[&str]) -> Result<(), String> {
    let (out, text) = match args {
        ["consumer", out, snapshot, langs @ ..] => {
            let text = read(snapshot)?;
            let table = in_scratch(out, |scratch| guard_consumer(&text, langs, scratch))?;
            (out, format!("{table:#}\n"))
        }
        ["wrapper", out, snapshot, inputs, langs @ ..] => {
            let text = read(snapshot)?;
            let marks = in_scratch(out, |scratch| quality_marks(&text, langs, scratch))?;
            let (check, docs) = guard_aspects(&read(inputs)?, &marks, langs)?;
            (out, wrapper_bzl(&check, &docs))
        }
        _ => {
            return Err(
                "usage: guard_consumer consumer <out.json> <consumer.json> <lang>... | wrapper <out.bzl> <consumer.json> <guard_inputs.json> <lang>..."
                    .to_owned(),
            );
        }
    };
    fs::write(out, text).map_err(|error| format!("{out}: {error}"))
}

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    let words: Vec<&str> = args.iter().map(String::as_str).collect();
    match run(&words) {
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
                "core/quality/artifacts:uv",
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
        let table = guard_consumer(snapshot, &["go"], dir.path()).unwrap();
        let marks = quality_marks(snapshot, &["go"], dir.path()).unwrap();
        for mark in [".go", ".bazel", ".patch", "tool:modfmt"] {
            assert!(marks.contains(mark), "{mark} in {marks:?}");
        }
        assert_eq!(table["langs"], json!(["go"]));
        assert_eq!(
            table["consumer"]["files"]["main.go"].as_str(),
            Some("package main")
        );
    }
}
