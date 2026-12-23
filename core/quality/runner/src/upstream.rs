#![deny(clippy::indexing_slicing, clippy::string_slice)]

use quality_parse::action::parse_upstream;
use quality_plan_types::entry::{RunnerError, read_sources};
use quality_runner::request::RealRequest;
use quality_runner::{entry, split};
use std::env;
use std::path::PathBuf;

#[inline]
#[must_use]
pub fn run_cli(args: &[String]) -> i32 {
    quality_worker::main_with("quality_runner", run_args, args)
}

#[inline]
pub fn run_args(args: &[String]) -> Result<(), String> {
    for invocation in entry::invocations(args, &["--output", "--shard"])? {
        run_request(
            &invocation.request,
            invocation.flags.required("--output")?,
            invocation.flags.optional("--shard"),
        )
        .map_err(|error| error.to_string())?;
    }
    Ok(())
}

fn run_request(
    request: &RealRequest,
    output: &str,
    shard: Option<&str>,
) -> Result<(), RunnerError> {
    let sources = read_sources(&request.sources)?;
    let (plan, parse_plan) = split::plan_shard(request, Some(&sources))?;
    if let Some(stage) = plan
        .stages
        .iter()
        .find(|stage| !stage.checks.is_empty() || stage.fix.is_some())
    {
        return Err(RunnerError::PipelineFailed {
            detail: format!(
                "{} {} needs a tool process, and this action only reads upstream diagnostics",
                stage.tool, request.capability
            ),
        });
    }
    let scratch_parent = request
        .scratch_parent
        .as_deref()
        .map_or_else(env::temp_dir, PathBuf::from);
    parse_upstream(
        &parse_plan,
        &scratch_parent,
        output,
        shard,
        &sources,
        request.unsafe_fixes,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};
    use std::fs;
    use std::path::Path;

    const CLIPPY: &str = r#"{"$message_type":"diagnostic","message":"length comparison to zero","code":{"code":"clippy::len_zero","explanation":null},"level":"warning","spans":[{"file_name":"a.rs","byte_start":8,"byte_end":20,"line_start":1,"line_end":1,"column_start":9,"column_end":21,"is_primary":true,"text":[],"label":null,"suggested_replacement":null,"suggestion_applicability":null,"expansion":null}],"children":[{"message":"use is_empty","code":null,"level":"help","spans":[{"file_name":"a.rs","byte_start":8,"byte_end":20,"line_start":1,"line_end":1,"column_start":9,"column_end":21,"is_primary":true,"text":[],"label":null,"suggested_replacement":"!v.is_empty()","suggestion_applicability":"MachineApplicable","expansion":null}],"children":[],"rendered":null}],"rendered":null}"#;

    fn owned(items: &[&str]) -> Vec<String> {
        items.iter().map(|item| (*item).to_owned()).collect()
    }

    fn group(root: &Path, output: &str, tool: &str, edit: impl FnOnce(&mut Value)) -> [String; 3] {
        let text = |name: &str| root.join(name).to_str().unwrap().to_owned();
        let mut doc = json!({
            "schema_version": 1i32,
            "producer": format!("//pkg:{output}"),
            "capability": "typecheck",
            "scratch_parent": text("scratch"),
            "stages": [{"tool": tool, "classes": ["rust"], "sources": ["a.rs"]}],
            "sources": [{"workspace": "a.rs", "exec": text("a.rs")}],
            "tools": {tool: {"binary": null, "files": [], "env": [], "upstream": [text("up.log")]}},
        });
        edit(&mut doc);
        ["--output".to_owned(), text(output), format!("--json={doc}")]
    }

    fn workspace(source: &str, log: &str) -> dx_test_scratch::TempDir {
        let dir = dx_test_scratch::tempdir("upstream");
        fs::write(dir.path().join("a.rs"), source).unwrap();
        fs::write(dir.path().join("up.log"), log).unwrap();
        fs::create_dir_all(dir.path().join("scratch")).unwrap();
        dir
    }

    fn result(root: &Path, output: &str) -> quality_result::proto::QualityResult {
        quality_result::decode_validated(&fs::read(root.join(output)).unwrap()).unwrap()
    }

    #[test]
    fn cli_writes_one_result_per_request_and_fails_on_an_unreadable_source() {
        let dir = workspace("fn main() {}\n", "");
        let root = dir.path();
        let plain = |output: &str| group(root, output, "rustc", |_doc| ());
        assert_eq!(run_cli(&[plain("one.pb"), plain("two.pb")].concat()), 0i32);
        assert_eq!(result(root, "one.pb").producer, "//pkg:one.pb");
        assert_eq!(result(root, "two.pb").producer, "//pkg:two.pb");
        let absent = group(root, "bad.pb", "rustc", |doc| {
            doc["sources"][0]["exec"] = json!(root.join("absent.rs").to_str().unwrap());
        });
        assert_eq!(run_cli(&[plain("good.pb"), absent].concat()), 1i32);
        assert!(!root.join("bad.pb").exists());
    }

    #[test]
    fn clippy_suggestions_become_edits_and_hide_the_findings_they_fix() {
        let risky = CLIPPY.replace("MachineApplicable", "MaybeIncorrect");
        for (log, unsafe_fixes, fixed) in [
            (CLIPPY, false, true),
            (&risky, false, false),
            (&risky, true, true),
        ] {
            let dir = workspace("let y = v.len() == 0;\n", log);
            let args = group(dir.path(), "out.pb", "clippy", |doc| {
                doc["capability"] = json!("lint");
                doc["unsafe_fixes"] = json!(unsafe_fixes);
            });
            run_args(&args).unwrap();
            let found = result(dir.path(), "out.pb");
            let edits: Vec<&[u8]> = found
                .replacements
                .iter()
                .flat_map(|item| &item.edits)
                .map(|edit| &*edit.replacement)
                .collect();
            assert_eq!(found.initial_diagnostics.len(), 1);
            assert_eq!(found.initial_diagnostics[0].fixable, fixed);
            assert_eq!(found.terminal_diagnostics.is_empty(), fixed);
            assert_eq!(edits.len(), usize::from(fixed));
            assert!(edits.iter().all(|edit| *edit == b"!v.is_empty()"));
        }
    }

    #[test]
    fn a_request_without_readable_upstream_diagnostics_is_refused() {
        let dir = workspace("fn main() {}\n", "");
        let root = dir.path();
        let spawning = group(root, "out.pb", "taplo", |doc| {
            doc["capability"] = json!("format");
            doc["tools"]["taplo"]["binary"] = json!("external/taplo/taplo");
            doc["tools"]["taplo"]["upstream"] = json!([]);
        });
        let missing = group(root, "out.pb", "rustc", |doc| {
            doc["tools"]["rustc"]["upstream"] = json!([root.join("absent").to_str().unwrap()]);
        });
        for (args, message) in [
            (spawning, "taplo format needs a tool process"),
            (missing, "upstream diagnostics: "),
        ] {
            let error = run_args(&args).expect_err(message);
            assert!(error.contains(message), "{error}");
            assert!(!root.join("out.pb").exists());
        }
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
