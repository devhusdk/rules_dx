#![deny(clippy::indexing_slicing, clippy::string_slice)]

use quality_parse::action::{ParseInputs, parse_request};
use quality_parse::entry::{RunnerError, read_sources};
use quality_runner::entry;
use quality_runner::split;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};

#[inline]
#[must_use]
pub fn run_cli(args: &[String]) -> i32 {
    dx_output::init_diagnostics(false);
    quality_worker::main_with("quality_runner", run_args, args)
}

fn run_args(args: &[String]) -> Result<(), String> {
    for invocation in entry::invocations(args, &["--output", "--shard"])? {
        entry::run_request(
            &invocation.request,
            invocation.flags.required("--output")?,
            invocation.flags.optional("--shard"),
            quality_spawn::spawn,
        )
        .map_err(|error| error.to_string())?;
    }
    Ok(())
}

#[inline]
pub fn run_request(
    request_path: &str,
    output: &str,
    shard: Option<&str>,
) -> Result<(), RunnerError> {
    let request = entry::read_request(request_path)?;
    let files = read_sources(&request.sources)?;
    let scratch_parent = request
        .scratch_parent
        .as_deref()
        .map_or_else(env::temp_dir, PathBuf::from);
    let exec_root = env::current_dir()
        .map_err(|error| RunnerError::ExecFailed(format!("current dir: {error}")))?;
    let plan_path = format!("{output}.plan.json");
    let parse_plan_path = format!("{output}.parse-plan.json");
    let capture_path = format!("{output}.capture.json");
    let outputs = split::PlanOutputs {
        parse_plan: &parse_plan_path,
        plan: &plan_path,
    };
    let inputs = ParseInputs {
        capture: &capture_path,
        parse_plan: &parse_plan_path,
        scratch_parent: &scratch_parent,
    };
    let ran = split::plan_request(&request, Some(&files), &outputs)
        .and_then(|()| {
            quality_exec::run_files(
                Path::new(&plan_path),
                Path::new(&capture_path),
                &exec_root,
                &scratch_parent,
            )
            .map_err(|error| RunnerError::ExecFailed(error.0))
        })
        .and_then(|()| parse_request(&inputs, output, shard, Some(&files)));
    drop(fs::remove_file(&plan_path));
    drop(fs::remove_file(&parse_plan_path));
    drop(fs::remove_file(&capture_path));
    ran
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn owned(items: &[&str]) -> Vec<String> {
        items.iter().map(|item| (*item).to_owned()).collect()
    }

    #[test]
    fn a_failed_exec_keeps_its_message_and_leaves_no_scratch_or_temp_files() {
        let dir = dx_test_scratch::tempdir("split");
        let root = dir.path().to_path_buf();
        let source = root.join("docs/a.md");
        fs::create_dir_all(source.parent().unwrap()).unwrap();
        fs::write(&source, "[b](b.md)\n").unwrap();
        let request = root.join("request.json");
        let doc = json!({
            "schema_version": 1i32,
            "producer": "//pkg:src",
            "capability": "lint",
            "scratch_parent": root.join("scratch").to_str().unwrap(),
            "stages": [{"tool": "lychee", "classes": ["markdown"], "sources": ["docs/a.md"]}],
            "sources": [{"workspace": "docs/a.md", "exec": source.to_str().unwrap()}],
            "tools": {"lychee": {"binary": "external/lychee/lychee", "files": [], "env": [], "upstream": []}},
        });
        fs::write(&request, serde_json::to_vec(&doc).unwrap()).unwrap();
        fs::create_dir_all(root.join("scratch")).unwrap();
        let output = root.join("out.pb");
        let error = run_request(
            request.to_str().unwrap(),
            output.to_str().unwrap(),
            Some("link-check"),
        )
        .expect_err("missing binary");
        let RunnerError::ExecFailed(detail) = error else {
            panic!("unexpected error: {error:?}")
        };
        assert!(!detail.is_empty() && !detail.contains("exited"), "{detail}");
        let scratch: Vec<_> = fs::read_dir(root.join("scratch")).unwrap().collect();
        assert!(scratch.is_empty(), "{scratch:?}");
        assert!(!root.join("out.pb.plan.json").exists());
        assert!(!root.join("out.pb.parse-plan.json").exists());
        assert!(!root.join("out.pb.capture.json").exists());
    }

    #[test]
    fn cli_writes_one_result_per_request_and_fails_on_an_unreadable_source() {
        let dir = dx_test_scratch::tempdir("live-cli");
        let root = dir.path();
        fs::write(root.join("a.rs"), "fn main() {}\n").unwrap();
        fs::write(root.join("rustc.log"), "").unwrap();
        fs::create_dir_all(root.join("scratch")).unwrap();
        let text = |name: &str| root.join(name).to_str().unwrap().to_owned();
        let group = |output: &str, exec: &str| {
            let doc = json!({
                "schema_version": 1i32,
                "producer": format!("//pkg:{output}"),
                "capability": "typecheck",
                "scratch_parent": text("scratch"),
                "stages": [{"tool": "rustc", "classes": ["rust"], "sources": ["a.rs"]}],
                "sources": [{"workspace": "a.rs", "exec": text(exec)}],
                "tools": {"rustc": {"binary": null, "files": [], "env": [], "upstream": [text("rustc.log")]}},
            });
            ["--output".to_owned(), text(output), format!("--json={doc}")]
        };
        let producer = |output: &str| {
            let bytes = fs::read(root.join(output)).unwrap();
            quality_result::decode_validated(&bytes).unwrap().producer
        };
        assert_eq!(
            run_cli(&[group("one.pb", "a.rs"), group("two.pb", "a.rs")].concat()),
            0i32
        );
        assert_eq!(producer("one.pb"), "//pkg:one.pb");
        assert_eq!(producer("two.pb"), "//pkg:two.pb");
        assert_eq!(
            run_cli(&[group("good.pb", "a.rs"), group("bad.pb", "absent.rs")].concat()),
            1i32
        );
        assert!(!root.join("bad.pb").exists());
    }

    #[test]
    fn a_malformed_param_file_is_refused_with_its_mistake() {
        let grouped = |rest: &[&str]| owned(&[&["--output", "o.pb"], rest].concat());
        for (argv, message) in [
            (owned(&["--nope"]), "unknown argument --nope"),
            (
                owned(&["--request", "r.json"]),
                "unknown argument --request",
            ),
            (owned(&["--output"]), "--output needs a value"),
            (owned(&["--json={}"]), "--json={} comes before --output"),
            (grouped(&["--line=x"]), "--line=x comes before --list"),
            (
                grouped(&["--list=a", "--output", "p.pb", "--line=x"]),
                "--line=x comes before --list",
            ),
            (
                grouped(&["--list=a", "--line=x", "--list=a"]),
                "list a given twice",
            ),
            (
                grouped(&["--shard", "a", "--shard", "b"]),
                "--shard given twice",
            ),
            (grouped(&["--json={not json"]), "invalid request: "),
            (grouped(&["--output", "p.pb"]), "invalid request: "),
        ] {
            let error = run_args(&argv).expect_err("a malformed param file fails");
            assert!(error.starts_with(message), "{argv:?}: {error}");
        }
    }
}
