use super::fixtures::{Tool, plan, tool_request};
use quality_exec::schema::Plan;
use std::fs;

#[test]
fn tools_parsed_from_plan_instructions_keep_their_exec_plan_bytes() {
    for (tool, capability, golden) in [
        (
            Tool {
                class: "jsonnet",
                file: "a.jsonnet",
                id: "jsonnetfmt",
            },
            "format",
            r#"{"context":{},"max_rounds":10,"schema_version":25,"sources":{},"stages":[{"check_budget":null,"checks":[{"command":{"argv":["external/jsonnetfmt/jsonnetfmt","--test","${files}"],"argv_limit":32000,"cwd":"","dll_dirs":[],"env":[],"inherit":["SystemRoot"],"make_archives":[],"make_copies":[],"make_dirs":[],"make_extracts":[],"make_files":[],"outputs":[],"path_tools":[],"resolve_args":[],"resolve_program":false,"runfiles":"none","scrub":[],"short_tmp":false,"sort_json":false},"if_ok":false,"optional":false,"rendered":null,"result_codes":[],"stdout_to":null}],"files":["a.jsonnet"],"fix":{"accept":[0],"batch_budget":24000,"cell_sources":false,"clean_report":"none","command":{"argv":["external/jsonnetfmt/jsonnetfmt","-i","${files}"],"argv_limit":32000,"cwd":"","dll_dirs":[],"env":[],"inherit":["SystemRoot"],"make_archives":[],"make_copies":[],"make_dirs":[],"make_extracts":[],"make_files":[],"outputs":[],"path_tools":[],"resolve_args":[],"resolve_program":false,"runfiles":"none","scrub":[],"short_tmp":false,"sort_json":false},"crash":[],"groups":[],"match_newlines":false,"outputs_only":false,"quiet_stderr":false},"per_file_on_failure":false,"placeholders":[],"tool":"jsonnetfmt","tool_files":[]}]}"#,
        ),
        (
            Tool {
                class: "jsonnet",
                file: "a.jsonnet",
                id: "jsonnet_lint",
            },
            "lint",
            r#"{"context":{},"max_rounds":10,"schema_version":25,"sources":{},"stages":[{"check_budget":null,"checks":[{"command":{"argv":["external/jsonnet_lint/jsonnet_lint","${files}"],"argv_limit":32000,"cwd":"","dll_dirs":[],"env":[],"inherit":["SystemRoot"],"make_archives":[],"make_copies":[],"make_dirs":[],"make_extracts":[],"make_files":[],"outputs":[],"path_tools":[],"resolve_args":[],"resolve_program":false,"runfiles":"none","scrub":[],"short_tmp":false,"sort_json":false},"if_ok":false,"optional":false,"rendered":null,"result_codes":[],"stdout_to":null}],"files":["a.jsonnet"],"fix":null,"per_file_on_failure":false,"placeholders":[],"tool":"jsonnet_lint","tool_files":[]}]}"#,
        ),
        (
            Tool {
                class: "typst",
                file: "a.typ",
                id: "typstyle",
            },
            "format",
            r#"{"context":{},"max_rounds":10,"schema_version":25,"sources":{},"stages":[{"check_budget":null,"checks":[{"command":{"argv":["external/typstyle/typstyle","--check","${files}"],"argv_limit":32000,"cwd":"","dll_dirs":[],"env":[],"inherit":["SystemRoot"],"make_archives":[],"make_copies":[],"make_dirs":[],"make_extracts":[],"make_files":[],"outputs":[],"path_tools":[],"resolve_args":[],"resolve_program":false,"runfiles":"none","scrub":[],"short_tmp":false,"sort_json":false},"if_ok":false,"optional":false,"rendered":null,"result_codes":[],"stdout_to":null}],"files":["a.typ"],"fix":{"accept":[0],"batch_budget":24000,"cell_sources":false,"clean_report":"none","command":{"argv":["external/typstyle/typstyle","-i","${files}"],"argv_limit":32000,"cwd":"","dll_dirs":[],"env":[],"inherit":["SystemRoot"],"make_archives":[],"make_copies":[],"make_dirs":[],"make_extracts":[],"make_files":[],"outputs":[],"path_tools":[],"resolve_args":[],"resolve_program":false,"runfiles":"none","scrub":[],"short_tmp":false,"sort_json":false},"crash":[],"groups":[],"match_newlines":false,"outputs_only":false,"quiet_stderr":false},"per_file_on_failure":false,"placeholders":[],"tool":"typstyle","tool_files":[]}]}"#,
        ),
        (
            Tool {
                class: "xml",
                file: "a.xml",
                id: "xml_check",
            },
            "lint",
            r#"{"context":{},"max_rounds":10,"schema_version":25,"sources":{},"stages":[{"check_budget":24000,"checks":[{"command":{"argv":["external/xml_check/xml_check","${files}"],"argv_limit":32000,"cwd":"","dll_dirs":[],"env":[],"inherit":["SystemRoot"],"make_archives":[],"make_copies":[],"make_dirs":[],"make_extracts":[],"make_files":[],"outputs":[],"path_tools":[],"resolve_args":[],"resolve_program":false,"runfiles":"none","scrub":[],"short_tmp":false,"sort_json":false},"if_ok":false,"optional":false,"rendered":null,"result_codes":[],"stdout_to":null}],"files":["a.xml"],"fix":null,"per_file_on_failure":false,"placeholders":[],"tool":"xml_check","tool_files":[]}]}"#,
        ),
    ] {
        let (_dir, root, request) = tool_request(&tool, capability, "{}\n");
        let output = root.join("plan.json");
        plan(request.to_str().unwrap(), output.to_str().unwrap()).unwrap();
        let bytes = fs::read(&output).unwrap();
        let mut planned = Plan::from_json(&bytes).unwrap();
        assert_eq!(planned.to_json().as_bytes(), bytes, "{}", tool.id);
        planned.sources.clear();
        for step in &mut planned.stages[0].checks {
            step.command.env.clear();
        }
        if let Some(fix) = planned.stages[0].fix.as_mut() {
            fix.command.env.clear();
        }
        assert_eq!(planned.to_json(), golden, "{}", tool.id);
    }
}
