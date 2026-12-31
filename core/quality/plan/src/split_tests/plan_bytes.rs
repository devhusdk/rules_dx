use super::fixtures::{Tool, edited, plan, tool_request};
use quality_exec::schema::{Plan, Results, SCRATCH_PARENT};
use serde_json::json;
use std::fs;
use std::path::Path;

#[test]
fn tools_parsed_from_plan_instructions_keep_their_exec_plan_bytes() {
    for (tool, capability, config, golden) in [
        (
            Tool {
                class: "jsonnet",
                file: "a.jsonnet",
                id: "jsonnetfmt",
            },
            "format",
            None,
            r#"{"context":{},"max_rounds":10,"schema_version":37,"sources":{},"stages":[{"check_budget":null,"checks":[{"command":{"argv":["external/jsonnetfmt/jsonnetfmt","--test","${files}"],"argv_limit":32000,"cwd":"","dll_dirs":[],"env":[],"globs":"literal","inherit":["SystemRoot"],"make_archives":[],"make_copies":[],"make_dirs":[],"make_extracts":[],"make_files":[],"outputs":[],"path_tools":[],"resolve_args":[],"resolve_program":false,"runfiles":"none","scrub":[],"short_tmp":false,"sort_json":false},"files":null,"if_ok":false,"rendered":null,"results":{"codes":[],"phrases":[],"report":"none"},"stdout_to":null}],"config":null,"files":["a.jsonnet"],"fix":{"accept":[0],"batch_budget":24000,"cell_sources":false,"clean_report":"listed","command":{"argv":["external/jsonnetfmt/jsonnetfmt","-i","${files}"],"argv_limit":32000,"cwd":"","dll_dirs":[],"env":[],"globs":"literal","inherit":["SystemRoot"],"make_archives":[],"make_copies":[],"make_dirs":[],"make_extracts":[],"make_files":[],"outputs":[],"path_tools":[],"resolve_args":[],"resolve_program":false,"runfiles":"none","scrub":[],"short_tmp":false,"sort_json":false},"crash":[],"groups":[],"match_newlines":false,"outputs_only":false,"quiet_stderr":false,"results":{"codes":[],"phrases":[],"report":"none"}},"per_file_on_failure":true,"placeholders":[],"tool":"jsonnetfmt","tool_files":[]}]}"#,
        ),
        (
            Tool {
                class: "jsonnet",
                file: "a.jsonnet",
                id: "jsonnet_lint",
            },
            "lint",
            None,
            r#"{"context":{},"max_rounds":10,"schema_version":37,"sources":{},"stages":[{"check_budget":null,"checks":[{"command":{"argv":["external/jsonnet_lint/jsonnet_lint","${files}"],"argv_limit":32000,"cwd":"","dll_dirs":[],"env":[],"globs":"literal","inherit":["SystemRoot"],"make_archives":[],"make_copies":[],"make_dirs":[],"make_extracts":[],"make_files":[],"outputs":[],"path_tools":[],"resolve_args":[],"resolve_program":false,"runfiles":"none","scrub":[],"short_tmp":false,"sort_json":false},"files":null,"if_ok":false,"rendered":null,"results":{"codes":[],"phrases":[],"report":"none"},"stdout_to":null}],"config":null,"files":["a.jsonnet"],"fix":null,"per_file_on_failure":false,"placeholders":[],"tool":"jsonnet_lint","tool_files":[]}]}"#,
        ),
        (
            Tool {
                class: "typst",
                file: "a.typ",
                id: "typstyle",
            },
            "format",
            None,
            r#"{"context":{},"max_rounds":10,"schema_version":37,"sources":{},"stages":[{"check_budget":null,"checks":[{"command":{"argv":["external/typstyle/typstyle","--check","${files}"],"argv_limit":32000,"cwd":"","dll_dirs":[],"env":[],"globs":"literal","inherit":["SystemRoot"],"make_archives":[],"make_copies":[],"make_dirs":[],"make_extracts":[],"make_files":[],"outputs":[],"path_tools":[],"resolve_args":[],"resolve_program":false,"runfiles":"none","scrub":[],"short_tmp":false,"sort_json":false},"files":null,"if_ok":false,"rendered":null,"results":{"codes":[],"phrases":[],"report":"none"},"stdout_to":null}],"config":null,"files":["a.typ"],"fix":{"accept":[0],"batch_budget":24000,"cell_sources":false,"clean_report":"none","command":{"argv":["external/typstyle/typstyle","-i","${files}"],"argv_limit":32000,"cwd":"","dll_dirs":[],"env":[],"globs":"literal","inherit":["SystemRoot"],"make_archives":[],"make_copies":[],"make_dirs":[],"make_extracts":[],"make_files":[],"outputs":[],"path_tools":[],"resolve_args":[],"resolve_program":false,"runfiles":"none","scrub":[],"short_tmp":false,"sort_json":false},"crash":[],"groups":[],"match_newlines":false,"outputs_only":false,"quiet_stderr":false,"results":{"codes":[],"phrases":[],"report":"none"}},"per_file_on_failure":false,"placeholders":[],"tool":"typstyle","tool_files":[]}]}"#,
        ),
        (
            Tool {
                class: "xml",
                file: "a.xml",
                id: "xml_check",
            },
            "lint",
            None,
            r#"{"context":{},"max_rounds":10,"schema_version":37,"sources":{},"stages":[{"check_budget":24000,"checks":[{"command":{"argv":["external/xml_check/xml_check","${files}"],"argv_limit":32000,"cwd":"","dll_dirs":[],"env":[],"globs":"literal","inherit":["SystemRoot"],"make_archives":[],"make_copies":[],"make_dirs":[],"make_extracts":[],"make_files":[],"outputs":[],"path_tools":[],"resolve_args":[],"resolve_program":false,"runfiles":"none","scrub":[],"short_tmp":false,"sort_json":false},"files":null,"if_ok":false,"rendered":null,"results":{"codes":[],"phrases":[],"report":"none"},"stdout_to":null}],"config":null,"files":["a.xml"],"fix":null,"per_file_on_failure":false,"placeholders":[],"tool":"xml_check","tool_files":[]}]}"#,
        ),
        (
            Tool {
                class: "cue",
                file: "a.cue",
                id: "cue",
            },
            "lint",
            None,
            r#"{"context":{},"max_rounds":10,"schema_version":37,"sources":{},"stages":[{"check_budget":null,"checks":[{"command":{"argv":["external/cue/cue","fmt","--check","--diff","${files}"],"argv_limit":32000,"cwd":"","dll_dirs":[],"env":[],"globs":"literal","inherit":["SystemRoot"],"make_archives":[],"make_copies":[],"make_dirs":[],"make_extracts":[],"make_files":[],"outputs":[],"path_tools":[],"resolve_args":[],"resolve_program":false,"runfiles":"none","scrub":[],"short_tmp":false,"sort_json":false},"files":null,"if_ok":false,"rendered":null,"results":{"codes":[],"phrases":[],"report":"none"},"stdout_to":null}],"config":null,"files":["a.cue"],"fix":{"accept":[0],"batch_budget":24000,"cell_sources":false,"clean_report":"none","command":{"argv":["external/cue/cue","fmt","${files}"],"argv_limit":32000,"cwd":"","dll_dirs":[],"env":[],"globs":"literal","inherit":["SystemRoot"],"make_archives":[],"make_copies":[],"make_dirs":[],"make_extracts":[],"make_files":[],"outputs":[],"path_tools":[],"resolve_args":[],"resolve_program":false,"runfiles":"none","scrub":[],"short_tmp":false,"sort_json":false},"crash":[],"groups":[],"match_newlines":false,"outputs_only":false,"quiet_stderr":false,"results":{"codes":[],"phrases":[],"report":"none"}},"per_file_on_failure":false,"placeholders":[],"tool":"cue","tool_files":[]}]}"#,
        ),
        (
            Tool {
                class: "nix",
                file: "a.nix",
                id: "nixfmt",
            },
            "format",
            None,
            r#"{"context":{},"max_rounds":10,"schema_version":37,"sources":{},"stages":[{"check_budget":null,"checks":[{"command":{"argv":["external/nixfmt/nixfmt","--check","${files}"],"argv_limit":32000,"cwd":"","dll_dirs":[],"env":[],"globs":"literal","inherit":["SystemRoot"],"make_archives":[],"make_copies":[],"make_dirs":[],"make_extracts":[],"make_files":[],"outputs":[],"path_tools":[],"resolve_args":[],"resolve_program":false,"runfiles":"none","scrub":[],"short_tmp":false,"sort_json":false},"files":null,"if_ok":false,"rendered":null,"results":{"codes":[],"phrases":[],"report":"none"},"stdout_to":null}],"config":null,"files":["a.nix"],"fix":{"accept":[0],"batch_budget":24000,"cell_sources":false,"clean_report":"blank","command":{"argv":["external/nixfmt/nixfmt","${files}"],"argv_limit":32000,"cwd":"","dll_dirs":[],"env":[],"globs":"literal","inherit":["SystemRoot"],"make_archives":[],"make_copies":[],"make_dirs":[],"make_extracts":[],"make_files":[],"outputs":[],"path_tools":[],"resolve_args":[],"resolve_program":false,"runfiles":"none","scrub":[],"short_tmp":false,"sort_json":false},"crash":[],"groups":[],"match_newlines":false,"outputs_only":false,"quiet_stderr":false,"results":{"codes":[],"phrases":[],"report":"none"}},"per_file_on_failure":false,"placeholders":[],"tool":"nixfmt","tool_files":[]}]}"#,
        ),
        (
            Tool {
                class: "shell",
                file: "a.sh",
                id: "shfmt",
            },
            "format",
            None,
            r#"{"context":{},"max_rounds":10,"schema_version":37,"sources":{},"stages":[{"check_budget":null,"checks":[{"command":{"argv":["external/shfmt/shfmt","-d","${files}"],"argv_limit":32000,"cwd":"","dll_dirs":[],"env":[],"globs":"literal","inherit":["SystemRoot"],"make_archives":[],"make_copies":[],"make_dirs":[],"make_extracts":[],"make_files":[["${scratch}/.editorconfig","root = true\n\n"]],"outputs":[],"path_tools":[],"resolve_args":[],"resolve_program":false,"runfiles":"none","scrub":[],"short_tmp":false,"sort_json":false},"files":null,"if_ok":false,"rendered":null,"results":{"codes":[],"phrases":[],"report":"none"},"stdout_to":null}],"config":null,"files":["a.sh"],"fix":{"accept":[0],"batch_budget":24000,"cell_sources":false,"clean_report":"blank","command":{"argv":["external/shfmt/shfmt","-w","${files}"],"argv_limit":32000,"cwd":"","dll_dirs":[],"env":[],"globs":"literal","inherit":["SystemRoot"],"make_archives":[],"make_copies":[],"make_dirs":[],"make_extracts":[],"make_files":[["${scratch}/.editorconfig","root = true\n\n"]],"outputs":[],"path_tools":[],"resolve_args":[],"resolve_program":false,"runfiles":"none","scrub":[],"short_tmp":false,"sort_json":false},"crash":[],"groups":[],"match_newlines":false,"outputs_only":false,"quiet_stderr":false,"results":{"codes":[],"phrases":[],"report":"none"}},"per_file_on_failure":false,"placeholders":[],"tool":"shfmt","tool_files":[]}]}"#,
        ),
        (
            Tool {
                class: "text",
                file: "a.md",
                id: "typos",
            },
            "lint",
            None,
            r#"{"context":{},"max_rounds":10,"schema_version":37,"sources":{},"stages":[{"check_budget":24000,"checks":[{"command":{"argv":["external/typos/typos","--isolated","--force-exclude","--format","json","--","${files}"],"argv_limit":32000,"cwd":"","dll_dirs":[],"env":[],"globs":"relative","inherit":["SystemRoot"],"make_archives":[],"make_copies":[],"make_dirs":[],"make_extracts":[],"make_files":[],"outputs":[],"path_tools":[],"resolve_args":[],"resolve_program":false,"runfiles":"none","scrub":[],"short_tmp":false,"sort_json":false},"files":null,"if_ok":false,"rendered":null,"results":{"codes":[],"phrases":[],"report":"none"},"stdout_to":null}],"config":null,"files":["a.md"],"fix":{"accept":[0],"batch_budget":24000,"cell_sources":false,"clean_report":"blank","command":{"argv":["external/typos/typos","--config","${scratch}/.dx-typos-fix.toml","--isolated","--force-exclude","--write-changes","--no-check-filenames","--format","silent","--","${files}"],"argv_limit":32000,"cwd":"","dll_dirs":[],"env":[],"globs":"relative","inherit":["SystemRoot"],"make_archives":[],"make_copies":[],"make_dirs":[],"make_extracts":[],"make_files":[["${scratch}/.dx-typos-fix.toml","[default]\nextend-ignore-re = ['\\b\\w*\\p{Lu}\\w*\\b']\n"]],"outputs":[],"path_tools":[],"resolve_args":[],"resolve_program":false,"runfiles":"none","scrub":[],"short_tmp":false,"sort_json":false},"crash":[],"groups":[],"match_newlines":false,"outputs_only":false,"quiet_stderr":false,"results":{"codes":[],"phrases":[],"report":"none"}},"per_file_on_failure":false,"placeholders":[],"tool":"typos","tool_files":[]}]}"#,
        ),
        (
            Tool {
                class: "yaml",
                file: "a.yaml",
                id: "yamlfmt",
            },
            "format",
            None,
            r#"{"context":{},"max_rounds":10,"schema_version":37,"sources":{},"stages":[{"check_budget":null,"checks":[{"command":{"argv":["external/yamlfmt/yamlfmt","-lint","-q","-formatter","scan_folded_as_literal=true","-formatter","line_ending=lf","--","${files}"],"argv_limit":32000,"cwd":"","dll_dirs":[],"env":[],"globs":"relative","inherit":["SystemRoot"],"make_archives":[],"make_copies":[],"make_dirs":[],"make_extracts":[],"make_files":[],"outputs":[],"path_tools":[],"resolve_args":[],"resolve_program":false,"runfiles":"none","scrub":[],"short_tmp":false,"sort_json":false},"files":null,"if_ok":false,"rendered":null,"results":{"codes":[],"phrases":[],"report":"none"},"stdout_to":null}],"config":null,"files":["a.yaml"],"fix":{"accept":[0],"batch_budget":24000,"cell_sources":false,"clean_report":"exit","command":{"argv":["external/yamlfmt/yamlfmt","-formatter","scan_folded_as_literal=true","-formatter","line_ending=lf","--","${files}"],"argv_limit":32000,"cwd":"","dll_dirs":[],"env":[],"globs":"relative","inherit":["SystemRoot"],"make_archives":[],"make_copies":[],"make_dirs":[],"make_extracts":[],"make_files":[],"outputs":[],"path_tools":[],"resolve_args":[],"resolve_program":false,"runfiles":"none","scrub":[],"short_tmp":false,"sort_json":false},"crash":[],"groups":[],"match_newlines":false,"outputs_only":false,"quiet_stderr":false,"results":{"codes":[],"phrases":[],"report":"none"}},"per_file_on_failure":true,"placeholders":[],"tool":"yamlfmt","tool_files":[]}]}"#,
        ),
        (
            Tool {
                class: "lua",
                file: "a.lua",
                id: "stylua",
            },
            "format",
            None,
            r#"{"context":{},"max_rounds":10,"schema_version":37,"sources":{},"stages":[{"check_budget":null,"checks":[{"command":{"argv":["external/stylua/stylua","--no-editorconfig","--check","--output-format=json","${files}"],"argv_limit":32000,"cwd":"","dll_dirs":[],"env":[],"globs":"literal","inherit":["SystemRoot"],"make_archives":[],"make_copies":[],"make_dirs":[],"make_extracts":[],"make_files":[],"outputs":[],"path_tools":[],"resolve_args":[],"resolve_program":false,"runfiles":"none","scrub":[],"short_tmp":false,"sort_json":false},"files":null,"if_ok":false,"rendered":null,"results":{"codes":[],"phrases":[],"report":"none"},"stdout_to":null}],"config":null,"files":["a.lua"],"fix":{"accept":[0],"batch_budget":24000,"cell_sources":false,"clean_report":"blank","command":{"argv":["external/stylua/stylua","--no-editorconfig","${files}"],"argv_limit":32000,"cwd":"","dll_dirs":[],"env":[],"globs":"literal","inherit":["SystemRoot"],"make_archives":[],"make_copies":[],"make_dirs":[],"make_extracts":[],"make_files":[],"outputs":[],"path_tools":[],"resolve_args":[],"resolve_program":false,"runfiles":"none","scrub":[],"short_tmp":false,"sort_json":false},"crash":[],"groups":[],"match_newlines":false,"outputs_only":false,"quiet_stderr":false,"results":{"codes":[],"phrases":[],"report":"none"}},"per_file_on_failure":false,"placeholders":[],"tool":"stylua","tool_files":[]}]}"#,
        ),
        (
            Tool {
                class: "erlang",
                file: "a.erl",
                id: "erlfmt",
            },
            "format",
            None,
            r#"{"context":{},"max_rounds":10,"schema_version":37,"sources":{},"stages":[{"check_budget":null,"checks":[{"command":{"argv":["external/erlfmt/erlfmt","--check","${files}"],"argv_limit":32000,"cwd":"","dll_dirs":[],"env":[],"globs":"literal","inherit":["SystemRoot"],"make_archives":[],"make_copies":[],"make_dirs":[],"make_extracts":[],"make_files":[],"outputs":[],"path_tools":[],"resolve_args":[],"resolve_program":false,"runfiles":"none","scrub":[],"short_tmp":false,"sort_json":false},"files":null,"if_ok":false,"rendered":null,"results":{"codes":[],"phrases":[],"report":"none"},"stdout_to":null}],"config":null,"files":["a.erl"],"fix":{"accept":[0],"batch_budget":24000,"cell_sources":false,"clean_report":"exit","command":{"argv":["external/erlfmt/erlfmt","--write","${files}"],"argv_limit":32000,"cwd":"","dll_dirs":[],"env":[],"globs":"literal","inherit":["SystemRoot"],"make_archives":[],"make_copies":[],"make_dirs":[],"make_extracts":[],"make_files":[],"outputs":[],"path_tools":[],"resolve_args":[],"resolve_program":false,"runfiles":"none","scrub":[],"short_tmp":false,"sort_json":false},"crash":[],"groups":[],"match_newlines":false,"outputs_only":false,"quiet_stderr":true,"results":{"codes":[],"phrases":[],"report":"none"}},"per_file_on_failure":false,"placeholders":[],"tool":"erlfmt","tool_files":[]}]}"#,
        ),
        (
            Tool {
                class: "shell",
                file: "a.sh",
                id: "shellcheck",
            },
            "lint",
            None,
            r#"{"context":{},"max_rounds":10,"schema_version":37,"sources":{},"stages":[{"check_budget":null,"checks":[{"command":{"argv":["external/shellcheck/shellcheck","--format=gcc","--norc","${files}"],"argv_limit":32000,"cwd":"","dll_dirs":[],"env":[],"globs":"literal","inherit":["SystemRoot"],"make_archives":[],"make_copies":[],"make_dirs":[],"make_extracts":[],"make_files":[],"outputs":[],"path_tools":[],"resolve_args":[],"resolve_program":false,"runfiles":"none","scrub":[],"short_tmp":false,"sort_json":false},"files":null,"if_ok":false,"rendered":null,"results":{"codes":[],"phrases":[],"report":"none"},"stdout_to":null}],"config":null,"files":["a.sh"],"fix":null,"per_file_on_failure":false,"placeholders":[],"tool":"shellcheck","tool_files":[["a.sh","a.sh"]]}]}"#,
        ),
        (
            Tool {
                class: "yaml",
                file: "a.yaml",
                id: "yamllint",
            },
            "lint",
            None,
            r#"{"context":{},"max_rounds":10,"schema_version":37,"sources":{},"stages":[{"check_budget":null,"checks":[{"command":{"argv":["external/yamllint/yamllint","-f","parsable","-d","default","--","${files}"],"argv_limit":32000,"cwd":"","dll_dirs":[],"env":[],"globs":"relative","inherit":["SystemRoot"],"make_archives":[],"make_copies":[],"make_dirs":[],"make_extracts":[],"make_files":[],"outputs":[],"path_tools":[],"resolve_args":[],"resolve_program":false,"runfiles":"own","scrub":[],"short_tmp":false,"sort_json":false},"files":null,"if_ok":false,"rendered":null,"results":{"codes":[],"phrases":[],"report":"none"},"stdout_to":null}],"config":null,"files":["a.yaml"],"fix":null,"per_file_on_failure":false,"placeholders":[],"tool":"yamllint","tool_files":[["a.yaml","a.yaml"]]}]}"#,
        ),
        (
            Tool {
                class: "markdown",
                file: "a.md",
                id: "remark",
            },
            "lint",
            None,
            r#"{"context":{},"max_rounds":10,"schema_version":37,"sources":{},"stages":[{"check_budget":null,"checks":[{"command":{"argv":["external/remark/remark","--check","${files}"],"argv_limit":32000,"cwd":"","dll_dirs":[],"env":[],"globs":"literal","inherit":["SystemRoot"],"make_archives":[],"make_copies":[],"make_dirs":[],"make_extracts":[],"make_files":[],"outputs":[],"path_tools":[],"resolve_args":[],"resolve_program":false,"runfiles":"own_if_present","scrub":[],"short_tmp":false,"sort_json":false},"files":null,"if_ok":false,"rendered":null,"results":{"codes":[],"phrases":[],"report":"none"},"stdout_to":null}],"config":null,"files":["a.md"],"fix":null,"per_file_on_failure":false,"placeholders":[],"tool":"remark","tool_files":[]}]}"#,
        ),
        (
            Tool {
                class: "ruby",
                file: "a.rb",
                id: "rubocop",
            },
            "lint",
            None,
            r##"{"context":{},"max_rounds":10,"schema_version":37,"sources":{},"stages":[{"check_budget":null,"checks":[{"command":{"argv":["external/rubocop/rubocop","--force-exclusion","--format","json","--cache","false","--except","Layout,Lint/ScriptPermission","${files}"],"argv_limit":32000,"cwd":"","dll_dirs":[],"env":[],"globs":"literal","inherit":["SystemRoot"],"make_archives":[],"make_copies":[],"make_dirs":[],"make_extracts":[],"make_files":[],"outputs":[],"path_tools":[],"resolve_args":[],"resolve_program":false,"runfiles":"own","scrub":[],"short_tmp":false,"sort_json":false},"files":null,"if_ok":false,"rendered":null,"results":{"codes":[],"phrases":[],"report":"none"},"stdout_to":null}],"config":null,"files":["a.rb"],"fix":{"accept":[0,1],"batch_budget":24000,"cell_sources":false,"clean_report":"none","command":{"argv":["external/rubocop/rubocop","--force-exclusion","--autocorrect","--cache","false","--except","Layout,Lint/ScriptPermission,Style/ArgumentsForwarding","${files}"],"argv_limit":32000,"cwd":"","dll_dirs":[],"env":[],"globs":"literal","inherit":["SystemRoot"],"make_archives":[],"make_copies":[],"make_dirs":[],"make_extracts":[],"make_files":[],"outputs":[],"path_tools":[],"resolve_args":[],"resolve_program":false,"runfiles":"own","scrub":[],"short_tmp":false,"sort_json":false},"crash":["*An error occurred while * cop was inspecting *","# error occurred:","# errors occurred:"],"groups":[],"match_newlines":true,"outputs_only":false,"quiet_stderr":false,"results":{"codes":[],"phrases":[],"report":"none"}},"per_file_on_failure":false,"placeholders":[],"tool":"rubocop","tool_files":[]}]}"##,
        ),
        (
            Tool {
                class: "elixir",
                file: "a.ex",
                id: "mix_format",
            },
            "format",
            None,
            r#"{"context":{},"max_rounds":10,"schema_version":37,"sources":{},"stages":[{"check_budget":null,"checks":[{"command":{"argv":["external/mix_format/mix_format","--check-formatted","${files}"],"argv_limit":32000,"cwd":"","dll_dirs":[],"env":[],"globs":"paths","inherit":["SystemRoot"],"make_archives":[],"make_copies":[],"make_dirs":[],"make_extracts":[],"make_files":[],"outputs":[],"path_tools":[],"resolve_args":[],"resolve_program":false,"runfiles":"none","scrub":[],"short_tmp":false,"sort_json":false},"files":null,"if_ok":false,"rendered":null,"results":{"codes":[],"phrases":[],"report":"none"},"stdout_to":null}],"config":null,"files":["a.ex"],"fix":{"accept":[0],"batch_budget":24000,"cell_sources":false,"clean_report":"exit","command":{"argv":["external/mix_format/mix_format","${files}"],"argv_limit":32000,"cwd":"","dll_dirs":[],"env":[],"globs":"paths","inherit":["SystemRoot"],"make_archives":[],"make_copies":[],"make_dirs":[],"make_extracts":[],"make_files":[],"outputs":[],"path_tools":[],"resolve_args":[],"resolve_program":false,"runfiles":"none","scrub":[],"short_tmp":false,"sort_json":false},"crash":[],"groups":[],"match_newlines":false,"outputs_only":false,"quiet_stderr":true,"results":{"codes":[],"phrases":[],"report":"none"}},"per_file_on_failure":false,"placeholders":[],"tool":"mix_format","tool_files":[]}]}"#,
        ),
        (
            Tool {
                class: "ruby",
                file: "a.rb",
                id: "sorbet",
            },
            "typecheck",
            None,
            r#"{"context":{},"max_rounds":1,"schema_version":37,"sources":{},"stages":[{"check_budget":null,"checks":[{"command":{"argv":["external/sorbet/sorbet","--no-config","--color=never","--no-error-sections","--silence-dev-message","--max-threads=1","--","${files}"],"argv_limit":32000,"cwd":"","dll_dirs":[],"env":[],"globs":"literal","inherit":["SystemRoot"],"make_archives":[],"make_copies":[],"make_dirs":[],"make_extracts":[],"make_files":[],"outputs":[],"path_tools":[],"resolve_args":[],"resolve_program":false,"runfiles":"none","scrub":[],"short_tmp":false,"sort_json":false},"files":null,"if_ok":false,"rendered":null,"results":{"codes":[],"phrases":[],"report":"none"},"stdout_to":null}],"config":null,"files":["a.rb"],"fix":null,"per_file_on_failure":false,"placeholders":[],"tool":"sorbet","tool_files":[]}]}"#,
        ),
        (
            Tool {
                class: "c",
                file: "a.c",
                id: "clang_format",
            },
            "format",
            None,
            r#"{"context":{},"max_rounds":10,"schema_version":37,"sources":{},"stages":[{"check_budget":null,"checks":[{"command":{"argv":["external/clang_format/clang_format","--dry-run","--Werror","${files}"],"argv_limit":32000,"cwd":"","dll_dirs":[],"env":[],"globs":"literal","inherit":["SystemRoot"],"make_archives":[],"make_copies":[],"make_dirs":[],"make_extracts":[],"make_files":[],"outputs":[],"path_tools":[],"resolve_args":[],"resolve_program":false,"runfiles":"none","scrub":[],"short_tmp":false,"sort_json":false},"files":null,"if_ok":false,"rendered":null,"results":{"codes":[],"phrases":[],"report":"none"},"stdout_to":null}],"config":null,"files":["a.c"],"fix":{"accept":[0],"batch_budget":24000,"cell_sources":false,"clean_report":"blank","command":{"argv":["external/clang_format/clang_format","-i","${files}"],"argv_limit":32000,"cwd":"","dll_dirs":[],"env":[],"globs":"literal","inherit":["SystemRoot"],"make_archives":[],"make_copies":[],"make_dirs":[],"make_extracts":[],"make_files":[],"outputs":[],"path_tools":[],"resolve_args":[],"resolve_program":false,"runfiles":"none","scrub":[],"short_tmp":false,"sort_json":false},"crash":[],"groups":[],"match_newlines":false,"outputs_only":false,"quiet_stderr":false,"results":{"codes":[],"phrases":[],"report":"none"}},"per_file_on_failure":false,"placeholders":[],"tool":"clang_format","tool_files":[]}]}"#,
        ),
        (
            Tool {
                class: "go",
                file: "a.go",
                id: "staticcheck",
            },
            "lint",
            None,
            r#"{"context":{},"max_rounds":10,"schema_version":37,"sources":{},"stages":[{"check_budget":null,"checks":[],"config":null,"files":["a.go"],"fix":null,"per_file_on_failure":false,"placeholders":[],"tool":"staticcheck","tool_files":[]}]}"#,
        ),
        (
            Tool {
                class: "java",
                file: "a.java",
                id: "google_java_format",
            },
            "format",
            None,
            r#"{"context":{},"max_rounds":10,"schema_version":37,"sources":{},"stages":[{"check_budget":null,"checks":[{"command":{"argv":["external/google_java_format/google_java_format","--dry-run","--set-exit-if-changed","${files}"],"argv_limit":32000,"cwd":"","dll_dirs":[],"env":[],"globs":"literal","inherit":["SystemRoot"],"make_archives":[],"make_copies":[],"make_dirs":[],"make_extracts":[],"make_files":[],"outputs":[],"path_tools":[],"resolve_args":[],"resolve_program":false,"runfiles":"none","scrub":[],"short_tmp":false,"sort_json":false},"files":null,"if_ok":false,"rendered":null,"results":{"codes":[],"phrases":[],"report":"none"},"stdout_to":null}],"config":null,"files":["a.java"],"fix":{"accept":[0],"batch_budget":24000,"cell_sources":false,"clean_report":"listed","command":{"argv":["external/google_java_format/google_java_format","--replace","${files}"],"argv_limit":32000,"cwd":"","dll_dirs":[],"env":[],"globs":"literal","inherit":["SystemRoot"],"make_archives":[],"make_copies":[],"make_dirs":[],"make_extracts":[],"make_files":[],"outputs":[],"path_tools":[],"resolve_args":[],"resolve_program":false,"runfiles":"none","scrub":[],"short_tmp":false,"sort_json":false},"crash":[],"groups":[],"match_newlines":false,"outputs_only":false,"quiet_stderr":false,"results":{"codes":[],"phrases":[],"report":"none"}},"per_file_on_failure":false,"placeholders":[],"tool":"google_java_format","tool_files":[]}]}"#,
        ),
        (
            Tool {
                class: "kotlin",
                file: "a.kt",
                id: "ktfmt",
            },
            "format",
            None,
            r#"{"context":{},"max_rounds":10,"schema_version":37,"sources":{},"stages":[{"check_budget":null,"checks":[{"command":{"argv":["external/ktfmt/ktfmt","--kotlinlang-style","--dry-run","--set-exit-if-changed","${files}"],"argv_limit":32000,"cwd":"","dll_dirs":[],"env":[],"globs":"literal","inherit":["SystemRoot"],"make_archives":[],"make_copies":[],"make_dirs":[],"make_extracts":[],"make_files":[],"outputs":[],"path_tools":[],"resolve_args":[],"resolve_program":false,"runfiles":"none","scrub":[],"short_tmp":false,"sort_json":false},"files":null,"if_ok":false,"rendered":null,"results":{"codes":[],"phrases":[],"report":"none"},"stdout_to":null}],"config":null,"files":["a.kt"],"fix":{"accept":[0],"batch_budget":24000,"cell_sources":false,"clean_report":"listed","command":{"argv":["external/ktfmt/ktfmt","--kotlinlang-style","${files}"],"argv_limit":32000,"cwd":"","dll_dirs":[],"env":[],"globs":"literal","inherit":["SystemRoot"],"make_archives":[],"make_copies":[],"make_dirs":[],"make_extracts":[],"make_files":[],"outputs":[],"path_tools":[],"resolve_args":[],"resolve_program":false,"runfiles":"none","scrub":[],"short_tmp":false,"sort_json":false},"crash":[],"groups":[],"match_newlines":false,"outputs_only":false,"quiet_stderr":false,"results":{"codes":[],"phrases":[],"report":"none"}},"per_file_on_failure":false,"placeholders":[],"tool":"ktfmt","tool_files":[]}]}"#,
        ),
        (
            Tool {
                class: "csharp",
                file: "a.cs",
                id: "csharpier",
            },
            "format",
            None,
            r#"{"context":{},"max_rounds":10,"schema_version":37,"sources":{},"stages":[{"check_budget":null,"checks":[{"command":{"argv":["external/csharpier/csharpier","check","${files}"],"argv_limit":32000,"cwd":"","dll_dirs":[],"env":[],"globs":"literal","inherit":["SystemRoot"],"make_archives":[],"make_copies":[],"make_dirs":[],"make_extracts":[],"make_files":[],"outputs":[],"path_tools":[],"resolve_args":[],"resolve_program":false,"runfiles":"own","scrub":["files in #ms."],"short_tmp":false,"sort_json":false},"files":null,"if_ok":false,"rendered":null,"results":{"codes":[],"phrases":[],"report":"none"},"stdout_to":null}],"config":null,"files":["a.cs"],"fix":{"accept":[0],"batch_budget":24000,"cell_sources":false,"clean_report":"exit","command":{"argv":["external/csharpier/csharpier","format","--no-cache","${files}"],"argv_limit":32000,"cwd":"","dll_dirs":[],"env":[],"globs":"literal","inherit":["SystemRoot"],"make_archives":[],"make_copies":[],"make_dirs":[],"make_extracts":[],"make_files":[],"outputs":[],"path_tools":[],"resolve_args":[],"resolve_program":false,"runfiles":"own","scrub":["files in #ms."],"short_tmp":false,"sort_json":false},"crash":[],"groups":[],"match_newlines":false,"outputs_only":false,"quiet_stderr":false,"results":{"codes":[],"phrases":[],"report":"none"}},"per_file_on_failure":false,"placeholders":[],"tool":"csharpier","tool_files":[]}]}"#,
        ),
        (
            Tool {
                class: "zig",
                file: "a.zig",
                id: "zig_fmt",
            },
            "format",
            None,
            r#"{"context":{},"max_rounds":10,"schema_version":37,"sources":{},"stages":[{"check_budget":null,"checks":[{"command":{"argv":["external/zig_fmt/zig_fmt","fmt","--check","--color","off","${files}"],"argv_limit":32000,"cwd":"","dll_dirs":[],"env":[],"globs":"literal","inherit":["SystemRoot"],"make_archives":[],"make_copies":[],"make_dirs":[],"make_extracts":[],"make_files":[],"outputs":[],"path_tools":[],"resolve_args":[],"resolve_program":false,"runfiles":"none","scrub":[],"short_tmp":false,"sort_json":false},"files":null,"if_ok":false,"rendered":null,"results":{"codes":[],"phrases":[],"report":"none"},"stdout_to":null}],"config":null,"files":["a.zig"],"fix":{"accept":[0],"batch_budget":24000,"cell_sources":false,"clean_report":"listed","command":{"argv":["external/zig_fmt/zig_fmt","fmt","--color","off","${files}"],"argv_limit":32000,"cwd":"","dll_dirs":[],"env":[],"globs":"literal","inherit":["SystemRoot"],"make_archives":[],"make_copies":[],"make_dirs":[],"make_extracts":[],"make_files":[],"outputs":[],"path_tools":[],"resolve_args":[],"resolve_program":false,"runfiles":"none","scrub":[],"short_tmp":false,"sort_json":false},"crash":[],"groups":[],"match_newlines":false,"outputs_only":false,"quiet_stderr":false,"results":{"codes":[],"phrases":[],"report":"none"}},"per_file_on_failure":false,"placeholders":[],"tool":"zig_fmt","tool_files":[]}]}"#,
        ),
        (
            Tool {
                class: "julia",
                file: "a.jl",
                id: "julia_format",
            },
            "format",
            None,
            r#"{"context":{},"max_rounds":10,"schema_version":37,"sources":{},"stages":[{"check_budget":null,"checks":[{"command":{"argv":["external/julia_format/julia_format","--check","${files}"],"argv_limit":32000,"cwd":"","dll_dirs":[],"env":[],"globs":"literal","inherit":["SystemRoot"],"make_archives":[],"make_copies":[],"make_dirs":[],"make_extracts":[],"make_files":[],"outputs":[],"path_tools":[],"resolve_args":[],"resolve_program":false,"runfiles":"none","scrub":[],"serve":[],"short_tmp":false,"sort_json":false},"files":null,"if_ok":false,"rendered":null,"results":{"codes":[],"phrases":[],"report":"none"},"stdout_to":null}],"config":null,"files":["a.jl"],"fix":{"accept":[0],"batch_budget":24000,"cell_sources":false,"clean_report":"listed","command":{"argv":["external/julia_format/julia_format","--apply","${files}"],"argv_limit":32000,"cwd":"","dll_dirs":[],"env":[],"globs":"literal","inherit":["SystemRoot"],"make_archives":[],"make_copies":[],"make_dirs":[],"make_extracts":[],"make_files":[],"outputs":[],"path_tools":[],"resolve_args":[],"resolve_program":false,"runfiles":"none","scrub":[],"serve":[],"short_tmp":false,"sort_json":false},"crash":[],"groups":[],"match_newlines":false,"outputs_only":false,"quiet_stderr":false,"results":{"codes":[],"phrases":[],"report":"none"}},"per_file_on_failure":false,"placeholders":[],"tool":"julia_format","tool_files":[]}]}"#,
        ),
        (
            Tool {
                class: "python",
                file: "a.py",
                id: "pydoclint",
            },
            "lint",
            None,
            r#"{"context":{},"max_rounds":10,"schema_version":37,"sources":{},"stages":[{"check_budget":24000,"checks":[{"command":{"argv":["external/pydoclint/pydoclint","--quiet","${files}"],"argv_limit":32000,"cwd":"","dll_dirs":[],"env":[],"globs":"literal","inherit":["SystemRoot"],"make_archives":[],"make_copies":[],"make_dirs":[],"make_extracts":[],"make_files":[],"outputs":[],"path_tools":[],"resolve_args":[],"resolve_program":false,"runfiles":"own","scrub":[],"short_tmp":false,"sort_json":false},"files":null,"if_ok":false,"rendered":null,"results":{"codes":[],"phrases":[],"report":"none"},"stdout_to":null}],"config":null,"files":["a.py"],"fix":null,"per_file_on_failure":false,"placeholders":[],"tool":"pydoclint","tool_files":[]}]}"#,
        ),
        (
            Tool {
                class: "swift",
                file: "a.swift",
                id: "swift_lint",
            },
            "lint",
            None,
            r#"{"context":{},"max_rounds":10,"schema_version":37,"sources":{},"stages":[{"check_budget":null,"checks":[{"command":{"argv":["external/swift_lint/swift_lint","lint","--strict","${files}"],"argv_limit":32000,"cwd":"","dll_dirs":[],"env":[],"globs":"literal","inherit":["SystemRoot"],"make_archives":[],"make_copies":[],"make_dirs":[],"make_extracts":[],"make_files":[],"outputs":[],"path_tools":[],"resolve_args":[],"resolve_program":false,"runfiles":"none","scrub":[],"short_tmp":false,"sort_json":false},"files":null,"if_ok":false,"rendered":null,"results":{"codes":[],"phrases":[],"report":"none"},"stdout_to":null}],"config":null,"files":["a.swift"],"fix":null,"per_file_on_failure":false,"placeholders":[],"tool":"swift_lint","tool_files":[]}]}"#,
        ),
        (
            Tool {
                class: "latex",
                file: "a.tex",
                id: "chktex",
            },
            "lint",
            None,
            r#"{"context":{},"max_rounds":10,"schema_version":37,"sources":{},"stages":[{"check_budget":0,"checks":[{"command":{"argv":["external/chktex/chktex","-q","-I0","-n44","-S","TabSize=1","-f","%f:%l:%c:%d:%k:%n:%m\n","${files}"],"argv_limit":32000,"cwd":"","dll_dirs":[],"env":[],"globs":"literal","inherit":["SystemRoot"],"make_archives":[],"make_copies":[],"make_dirs":[],"make_extracts":[],"make_files":[],"outputs":[],"path_tools":[],"resolve_args":[],"resolve_program":false,"runfiles":"none","scrub":[],"short_tmp":false,"sort_json":false},"files":null,"if_ok":false,"rendered":null,"results":{"codes":[],"phrases":[],"report":"none"},"stdout_to":null}],"config":null,"files":["a.tex"],"fix":null,"per_file_on_failure":false,"placeholders":[],"tool":"chktex","tool_files":[]}]}"#,
        ),
        (
            Tool {
                class: "latex",
                file: "a.tex",
                id: "latexindent",
            },
            "format",
            None,
            r#"{"context":{},"max_rounds":10,"schema_version":37,"sources":{},"stages":[{"check_budget":0,"checks":[{"command":{"argv":["external/latexindent/latexindent","-k","-g=${scratch}/.dx-latexindent/indent.log","-c=${scratch}/.dx-latexindent/","${files}"],"argv_limit":32000,"cwd":"","dll_dirs":[],"env":[],"globs":"literal","inherit":["SystemRoot"],"make_archives":[],"make_copies":[],"make_dirs":["${scratch}/dx-latexindent/home","${scratch}/dx-latexindent/home","${scratch}/.dx-latexindent"],"make_extracts":[],"make_files":[],"outputs":[],"path_tools":[],"resolve_args":[],"resolve_program":false,"runfiles":"none","scrub":[],"short_tmp":false,"sort_json":false},"files":null,"if_ok":false,"rendered":null,"results":{"codes":[],"phrases":[],"report":"none"},"stdout_to":null}],"config":null,"files":["a.tex"],"fix":{"accept":[0],"batch_budget":0,"cell_sources":false,"clean_report":"exit","command":{"argv":["external/latexindent/latexindent","-w","-g=${scratch}/.dx-latexindent/indent.log","-c=${scratch}/.dx-latexindent/","${files}"],"argv_limit":32000,"cwd":"","dll_dirs":[],"env":[],"globs":"literal","inherit":["SystemRoot"],"make_archives":[],"make_copies":[],"make_dirs":["${scratch}/dx-latexindent/home","${scratch}/dx-latexindent/home","${scratch}/.dx-latexindent"],"make_extracts":[],"make_files":[],"outputs":[],"path_tools":[],"resolve_args":[],"resolve_program":false,"runfiles":"none","scrub":[],"short_tmp":false,"sort_json":false},"crash":[],"groups":[],"match_newlines":true,"outputs_only":false,"quiet_stderr":false,"results":{"codes":[],"phrases":[],"report":"none"}},"per_file_on_failure":false,"placeholders":[],"tool":"latexindent","tool_files":[]}]}"#,
        ),
        (
            Tool {
                class: "haskell",
                file: "a.hs",
                id: "ormolu",
            },
            "format",
            None,
            r#"{"context":{},"max_rounds":10,"schema_version":37,"sources":{},"stages":[{"check_budget":0,"checks":[{"command":{"argv":["external/ormolu/ormolu","--mode","check","--no-cabal","--no-dot-ormolu","--color","never","${files}"],"argv_limit":32000,"cwd":"","dll_dirs":[],"env":[],"globs":"literal","inherit":["SystemRoot"],"make_archives":[],"make_copies":[],"make_dirs":[],"make_extracts":[],"make_files":[],"outputs":[],"path_tools":[],"resolve_args":[],"resolve_program":false,"runfiles":"none","scrub":[],"short_tmp":false,"sort_json":false},"files":null,"if_ok":false,"rendered":null,"results":{"codes":[],"phrases":[],"report":"none"},"stdout_to":null}],"config":null,"files":["a.hs"],"fix":{"accept":[0],"batch_budget":24000,"cell_sources":false,"clean_report":"blank","command":{"argv":["external/ormolu/ormolu","--mode","inplace","--no-cabal","--no-dot-ormolu","--color","never","${files}"],"argv_limit":32000,"cwd":"","dll_dirs":[],"env":[],"globs":"literal","inherit":["SystemRoot"],"make_archives":[],"make_copies":[],"make_dirs":[],"make_extracts":[],"make_files":[],"outputs":[],"path_tools":[],"resolve_args":[],"resolve_program":false,"runfiles":"none","scrub":[],"short_tmp":false,"sort_json":false},"crash":[],"groups":[],"match_newlines":false,"outputs_only":false,"quiet_stderr":false,"results":{"codes":[],"phrases":[],"report":"none"}},"per_file_on_failure":false,"placeholders":[],"tool":"ormolu","tool_files":[]}]}"#,
        ),
        (
            Tool {
                class: "perl",
                file: "a.pl",
                id: "perltidy",
            },
            "format",
            None,
            r#"{"context":{},"max_rounds":10,"schema_version":37,"sources":{},"stages":[{"check_budget":0,"checks":[{"command":{"argv":["external/perltidy/perltidy","--noprofile","--standard-output","--standard-error-output","--output-line-ending=unix","${files}"],"argv_limit":32000,"cwd":"","dll_dirs":[],"env":[],"globs":"literal","inherit":["SystemRoot"],"make_archives":[],"make_copies":[],"make_dirs":[],"make_extracts":[],"make_files":[],"outputs":[],"path_tools":[],"resolve_args":[],"resolve_program":false,"runfiles":"none","scrub":[],"short_tmp":false,"sort_json":false},"files":null,"if_ok":false,"rendered":null,"results":{"codes":[],"phrases":[],"report":"none"},"stdout_to":null}],"config":null,"files":["a.pl"],"fix":{"accept":[0],"batch_budget":24000,"cell_sources":false,"clean_report":"rewrite","command":{"argv":["external/perltidy/perltidy","--noprofile","-nst","-b","-bext=/","--standard-error-output","--output-line-ending=unix","${files}"],"argv_limit":32000,"cwd":"","dll_dirs":[],"env":[],"globs":"literal","inherit":["SystemRoot"],"make_archives":[],"make_copies":[],"make_dirs":[],"make_extracts":[],"make_files":[],"outputs":[],"path_tools":[],"resolve_args":[],"resolve_program":false,"runfiles":"none","scrub":[],"short_tmp":false,"sort_json":false},"crash":[],"groups":[],"match_newlines":false,"outputs_only":false,"quiet_stderr":false,"results":{"codes":[],"phrases":[],"report":"none"}},"per_file_on_failure":false,"placeholders":[],"tool":"perltidy","tool_files":[]}]}"#,
        ),
        (
            Tool {
                class: "swift",
                file: "a.swift",
                id: "swift_format",
            },
            "format",
            None,
            r#"{"context":{},"max_rounds":10,"schema_version":37,"sources":{},"stages":[{"check_budget":0,"checks":[{"command":{"argv":["external/swift_format/swift_format","format","${files}"],"argv_limit":32000,"cwd":"","dll_dirs":[],"env":[],"globs":"literal","inherit":["SystemRoot"],"make_archives":[],"make_copies":[],"make_dirs":[],"make_extracts":[],"make_files":[],"outputs":[],"path_tools":[],"resolve_args":[],"resolve_program":false,"runfiles":"none","scrub":[],"short_tmp":false,"sort_json":false},"files":null,"if_ok":false,"rendered":null,"results":{"codes":[],"phrases":[],"report":"none"},"stdout_to":null}],"config":null,"files":["a.swift"],"fix":{"accept":[0],"batch_budget":24000,"cell_sources":false,"clean_report":"rewrite","command":{"argv":["external/swift_format/swift_format","format","--in-place","${files}"],"argv_limit":32000,"cwd":"","dll_dirs":[],"env":[],"globs":"literal","inherit":["SystemRoot"],"make_archives":[],"make_copies":[],"make_dirs":[],"make_extracts":[],"make_files":[],"outputs":[],"path_tools":[],"resolve_args":[],"resolve_program":false,"runfiles":"none","scrub":[],"short_tmp":false,"sort_json":false},"crash":[],"groups":[],"match_newlines":false,"outputs_only":false,"quiet_stderr":false,"results":{"codes":[],"phrases":[],"report":"none"}},"per_file_on_failure":false,"placeholders":[],"tool":"swift_format","tool_files":[]}]}"#,
        ),
        (
            Tool {
                class: "qml",
                file: "a.qml",
                id: "qmlformat",
            },
            "format",
            None,
            r#"{"context":{},"max_rounds":10,"schema_version":37,"sources":{},"stages":[{"check_budget":0,"checks":[{"command":{"argv":["external/qmlformat/qmlformat","--newline","unix","${files}"],"argv_limit":32000,"cwd":"","dll_dirs":[],"env":[],"globs":"literal","inherit":["SystemRoot"],"make_archives":[],"make_copies":[],"make_dirs":[],"make_extracts":[],"make_files":[],"outputs":[],"path_tools":[],"resolve_args":[],"resolve_program":false,"runfiles":"none","scrub":[],"short_tmp":false,"sort_json":false},"files":null,"if_ok":false,"rendered":null,"results":{"codes":[],"phrases":[],"report":"none"},"stdout_to":null}],"config":null,"files":["a.qml"],"fix":{"accept":[0],"batch_budget":24000,"cell_sources":false,"clean_report":"rewrite","command":{"argv":["external/qmlformat/qmlformat","--newline","unix","-i","${files}"],"argv_limit":32000,"cwd":"","dll_dirs":[],"env":[],"globs":"literal","inherit":["SystemRoot"],"make_archives":[],"make_copies":[],"make_dirs":[],"make_extracts":[],"make_files":[],"outputs":[],"path_tools":[],"resolve_args":[],"resolve_program":false,"runfiles":"none","scrub":[],"short_tmp":false,"sort_json":false},"crash":[],"groups":[],"match_newlines":false,"outputs_only":false,"quiet_stderr":false,"results":{"codes":[],"phrases":[],"report":"none"}},"per_file_on_failure":false,"placeholders":[],"tool":"qmlformat","tool_files":[]}]}"#,
        ),
        (
            Tool {
                class: "zig",
                file: "a.zig",
                id: "zig_ast_check",
            },
            "lint",
            None,
            r#"{"context":{},"max_rounds":10,"schema_version":37,"sources":{},"stages":[{"check_budget":0,"checks":[{"command":{"argv":["external/zig_ast_check/zig_ast_check","ast-check","--color","off","${files}"],"argv_limit":32000,"cwd":"","dll_dirs":[],"env":[],"globs":"literal","inherit":["SystemRoot"],"make_archives":[],"make_copies":[],"make_dirs":[],"make_extracts":[],"make_files":[],"outputs":[],"path_tools":[],"resolve_args":[],"resolve_program":false,"runfiles":"none","scrub":[],"short_tmp":false,"sort_json":false},"files":null,"if_ok":false,"rendered":null,"results":{"codes":[],"phrases":[],"report":"none"},"stdout_to":null}],"config":null,"files":["a.zig"],"fix":null,"per_file_on_failure":false,"placeholders":[],"tool":"zig_ast_check","tool_files":[]}]}"#,
        ),
        (
            Tool {
                class: "toml",
                file: "a.toml",
                id: "tombi",
            },
            "lint",
            Some("tombi.toml"),
            r#"{"context":{},"max_rounds":10,"schema_version":37,"sources":{},"stages":[{"check_budget":null,"checks":[{"command":{"argv":["external/tombi/tombi","lint","--offline","--diagnostics-format","json","--diagnostics-file","${scratch}/dx-tombi/report.json","${files}"],"argv_limit":32000,"cwd":"","dll_dirs":[],"env":[],"globs":"cwd_paths","inherit":["SystemRoot"],"make_archives":[],"make_copies":[],"make_dirs":["${scratch}/dx-tombi"],"make_extracts":[],"make_files":[],"outputs":["${scratch}/dx-tombi/report.json"],"path_tools":[],"resolve_args":[],"resolve_program":false,"runfiles":"none","scrub":[],"short_tmp":false,"sort_json":false},"files":null,"if_ok":false,"rendered":null,"results":{"codes":[],"phrases":[],"report":"none"},"stdout_to":null}],"config":"tombi.toml","files":["a.toml"],"fix":{"accept":[0],"batch_budget":24000,"cell_sources":false,"clean_report":"none","command":{"argv":["external/tombi/tombi","format","--offline","${files}"],"argv_limit":32000,"cwd":"","dll_dirs":[],"env":[],"globs":"cwd_paths","inherit":["SystemRoot"],"make_archives":[],"make_copies":[],"make_dirs":[],"make_extracts":[],"make_files":[],"outputs":[],"path_tools":[],"resolve_args":[],"resolve_program":false,"runfiles":"none","scrub":[],"short_tmp":false,"sort_json":false},"crash":[],"groups":[],"match_newlines":false,"outputs_only":false,"quiet_stderr":false,"results":{"codes":[],"phrases":[],"report":"none"}},"per_file_on_failure":false,"placeholders":[],"tool":"tombi","tool_files":[["tombi.toml","bound.cfg"]]}]}"#,
        ),
        (
            Tool {
                class: "toml",
                file: "a.toml",
                id: "tombi",
            },
            "format",
            Some("tombi.toml"),
            r#"{"context":{},"max_rounds":10,"schema_version":37,"sources":{},"stages":[{"check_budget":null,"checks":[{"command":{"argv":["external/tombi/tombi","format","--check","--offline","--diagnostics-format","json","--diagnostics-file","${scratch}/dx-tombi/report.json","${files}"],"argv_limit":32000,"cwd":"","dll_dirs":[],"env":[],"globs":"cwd_paths","inherit":["SystemRoot"],"make_archives":[],"make_copies":[],"make_dirs":["${scratch}/dx-tombi"],"make_extracts":[],"make_files":[],"outputs":["${scratch}/dx-tombi/report.json"],"path_tools":[],"resolve_args":[],"resolve_program":false,"runfiles":"none","scrub":[],"short_tmp":false,"sort_json":false},"files":null,"if_ok":false,"rendered":null,"results":{"codes":[],"phrases":[],"report":"none"},"stdout_to":null}],"config":"tombi.toml","files":["a.toml"],"fix":{"accept":[0],"batch_budget":24000,"cell_sources":false,"clean_report":"exit","command":{"argv":["external/tombi/tombi","format","--offline","${files}"],"argv_limit":32000,"cwd":"","dll_dirs":[],"env":[],"globs":"cwd_paths","inherit":["SystemRoot"],"make_archives":[],"make_copies":[],"make_dirs":[],"make_extracts":[],"make_files":[],"outputs":[],"path_tools":[],"resolve_args":[],"resolve_program":false,"runfiles":"none","scrub":[],"short_tmp":false,"sort_json":false},"crash":[],"groups":[],"match_newlines":false,"outputs_only":false,"quiet_stderr":false,"results":{"codes":[],"phrases":[],"report":"none"}},"per_file_on_failure":false,"placeholders":[],"tool":"tombi","tool_files":[["tombi.toml","bound.cfg"]]}]}"#,
        ),
        (
            Tool {
                class: "typescript",
                file: "a.ts",
                id: "biome",
            },
            "lint",
            Some("biome.json"),
            r#"{"context":{},"max_rounds":10,"schema_version":37,"sources":{},"stages":[{"check_budget":null,"checks":[{"command":{"argv":["external/biome/biome","lint","--reporter=json","--colors=off","--no-errors-on-unmatched","--config-path","${scratch}","--error-on-warnings","--vcs-enabled=false","${files}"],"argv_limit":32000,"cwd":"","dll_dirs":[],"env":[],"globs":"literal","inherit":["SystemRoot"],"make_archives":[],"make_copies":[],"make_dirs":[],"make_extracts":[],"make_files":[],"outputs":[],"path_tools":[],"resolve_args":[],"resolve_program":false,"runfiles":"none","scrub":["\"duration\":#","\"scannerDuration\":#"],"short_tmp":false,"sort_json":false},"files":null,"if_ok":false,"rendered":null,"results":{"codes":[],"phrases":[],"report":"none"},"stdout_to":null}],"config":"biome.json","files":["a.ts"],"fix":{"accept":[0],"batch_budget":24000,"cell_sources":false,"clean_report":"none","command":{"argv":["external/biome/biome","lint","--reporter=json","--colors=off","--no-errors-on-unmatched","--config-path","${scratch}","--write","--vcs-enabled=false","${files}"],"argv_limit":32000,"cwd":"","dll_dirs":[],"env":[],"globs":"literal","inherit":["SystemRoot"],"make_archives":[],"make_copies":[],"make_dirs":[],"make_extracts":[],"make_files":[],"outputs":[],"path_tools":[],"resolve_args":[],"resolve_program":false,"runfiles":"none","scrub":["\"duration\":#","\"scannerDuration\":#"],"short_tmp":false,"sort_json":false},"crash":[],"groups":[],"match_newlines":false,"outputs_only":false,"quiet_stderr":false,"results":{"codes":[],"phrases":[],"report":"none"}},"per_file_on_failure":false,"placeholders":[],"tool":"biome","tool_files":[["biome.json","bound.cfg"]]}]}"#,
        ),
        (
            Tool {
                class: "typescript",
                file: "a.ts",
                id: "biome",
            },
            "format",
            Some("biome.json"),
            r#"{"context":{},"max_rounds":10,"schema_version":37,"sources":{},"stages":[{"check_budget":null,"checks":[{"command":{"argv":["external/biome/biome","format","--reporter=json","--colors=off","--no-errors-on-unmatched","--config-path","${scratch}","${files}"],"argv_limit":32000,"cwd":"","dll_dirs":[],"env":[],"globs":"literal","inherit":["SystemRoot"],"make_archives":[],"make_copies":[],"make_dirs":[],"make_extracts":[],"make_files":[],"outputs":[],"path_tools":[],"resolve_args":[],"resolve_program":false,"runfiles":"none","scrub":["\"duration\":#","\"scannerDuration\":#"],"short_tmp":false,"sort_json":false},"files":null,"if_ok":false,"rendered":null,"results":{"codes":[],"phrases":[],"report":"none"},"stdout_to":null}],"config":"biome.json","files":["a.ts"],"fix":{"accept":[0],"batch_budget":24000,"cell_sources":false,"clean_report":"exit","command":{"argv":["external/biome/biome","format","--reporter=json","--colors=off","--no-errors-on-unmatched","--config-path","${scratch}","--write","${files}"],"argv_limit":32000,"cwd":"","dll_dirs":[],"env":[],"globs":"literal","inherit":["SystemRoot"],"make_archives":[],"make_copies":[],"make_dirs":[],"make_extracts":[],"make_files":[],"outputs":[],"path_tools":[],"resolve_args":[],"resolve_program":false,"runfiles":"none","scrub":["\"duration\":#","\"scannerDuration\":#"],"short_tmp":false,"sort_json":false},"crash":[],"groups":[],"match_newlines":false,"outputs_only":false,"quiet_stderr":false,"results":{"codes":[],"phrases":[],"report":"none"}},"per_file_on_failure":false,"placeholders":[],"tool":"biome","tool_files":[["biome.json","bound.cfg"]]}]}"#,
        ),
        (
            Tool {
                class: "typescript",
                file: "a.ts",
                id: "prettier",
            },
            "format",
            None,
            r#"{"context":{},"max_rounds":10,"schema_version":37,"sources":{},"stages":[{"check_budget":null,"checks":[{"command":{"argv":["external/prettier/prettier","--no-editorconfig","--check","${files}"],"argv_limit":32000,"cwd":"","dll_dirs":[],"env":[],"globs":"literal","inherit":["SystemRoot"],"make_archives":[],"make_copies":[],"make_dirs":[],"make_extracts":[],"make_files":[],"outputs":[],"path_tools":[],"resolve_args":[],"resolve_program":false,"runfiles":"own_if_present","scrub":[],"short_tmp":false,"sort_json":false},"files":null,"if_ok":false,"rendered":null,"results":{"codes":[],"phrases":[],"report":"none"},"stdout_to":null}],"config":null,"files":["a.ts"],"fix":{"accept":[0],"batch_budget":24000,"cell_sources":false,"clean_report":"exit","command":{"argv":["external/prettier/prettier","--no-editorconfig","--write","${files}"],"argv_limit":32000,"cwd":"","dll_dirs":[],"env":[],"globs":"literal","inherit":["SystemRoot"],"make_archives":[],"make_copies":[],"make_dirs":[],"make_extracts":[],"make_files":[],"outputs":[],"path_tools":[],"resolve_args":[],"resolve_program":false,"runfiles":"own_if_present","scrub":[],"short_tmp":false,"sort_json":false},"crash":[],"groups":[],"match_newlines":false,"outputs_only":false,"quiet_stderr":false,"results":{"codes":[],"phrases":[],"report":"none"}},"per_file_on_failure":false,"placeholders":[],"tool":"prettier","tool_files":[["a.ts","a.ts"]]}]}"#,
        ),
        (
            Tool {
                class: "html",
                file: "a.html",
                id: "djlint",
            },
            "lint",
            None,
            r#"{"context":{},"max_rounds":10,"schema_version":37,"sources":{},"stages":[{"check_budget":0,"checks":[{"command":{"argv":["external/djlint/djlint","--lint","--quiet","--linter-output-format","{filename}:{line}: {code} {message}","${files}"],"argv_limit":32000,"cwd":"","dll_dirs":[],"env":[],"globs":"literal","inherit":["SystemRoot"],"make_archives":[],"make_copies":[],"make_dirs":[],"make_extracts":[],"make_files":[["${scratch}/.git",""]],"outputs":[],"path_tools":[],"resolve_args":[],"resolve_program":false,"runfiles":"own","scrub":[],"short_tmp":false,"sort_json":false},"files":null,"if_ok":false,"rendered":null,"results":{"codes":[],"phrases":[],"report":"none"},"stdout_to":null}],"config":null,"files":["a.html"],"fix":null,"per_file_on_failure":false,"placeholders":[],"tool":"djlint","tool_files":[]}]}"#,
        ),
        (
            Tool {
                class: "html",
                file: "a.html",
                id: "djlint",
            },
            "format",
            None,
            r#"{"context":{},"max_rounds":10,"schema_version":37,"sources":{},"stages":[{"check_budget":0,"checks":[{"command":{"argv":["external/djlint/djlint","--check","${files}"],"argv_limit":32000,"cwd":"","dll_dirs":[],"env":[],"globs":"literal","inherit":["SystemRoot"],"make_archives":[],"make_copies":[],"make_dirs":[],"make_extracts":[],"make_files":[["${scratch}/.git",""]],"outputs":[],"path_tools":[],"resolve_args":[],"resolve_program":false,"runfiles":"own","scrub":[],"short_tmp":false,"sort_json":false},"files":null,"if_ok":false,"rendered":null,"results":{"codes":[],"phrases":[],"report":"none"},"stdout_to":null}],"config":null,"files":["a.html"],"fix":{"accept":[0,1],"batch_budget":24000,"cell_sources":false,"clean_report":"exit","command":{"argv":["external/djlint/djlint","--reformat","--quiet","${files}"],"argv_limit":32000,"cwd":"","dll_dirs":[],"env":[],"globs":"literal","inherit":["SystemRoot"],"make_archives":[],"make_copies":[],"make_dirs":[],"make_extracts":[],"make_files":[["${scratch}/.git",""]],"outputs":[],"path_tools":[],"resolve_args":[],"resolve_program":false,"runfiles":"own","scrub":[],"short_tmp":false,"sort_json":false},"crash":[],"groups":[],"match_newlines":false,"outputs_only":false,"quiet_stderr":false,"results":{"codes":[],"phrases":[],"report":"none"}},"per_file_on_failure":false,"placeholders":[],"tool":"djlint","tool_files":[]}]}"#,
        ),
        (
            Tool {
                class: "kotlin",
                file: "a.kt",
                id: "detekt",
            },
            "lint",
            Some("detekt.yml"),
            r#"{"context":{},"max_rounds":10,"schema_version":37,"sources":{},"stages":[{"check_budget":null,"checks":[{"command":{"argv":["external/detekt/detekt","--config","${scratch}/detekt.yml","--report","xml:${scratch}/.dx-detekt/report.xml","--input","${files_joined:,}"],"argv_limit":32000,"cwd":"","dll_dirs":[],"env":[],"globs":"literal","inherit":["SystemRoot"],"make_archives":[],"make_copies":[],"make_dirs":["${scratch}/.dx-detekt"],"make_extracts":[],"make_files":[],"outputs":["${scratch}/.dx-detekt/report.xml"],"path_tools":[],"resolve_args":[],"resolve_program":false,"runfiles":"none","scrub":[],"short_tmp":false,"sort_json":false},"files":null,"if_ok":false,"rendered":null,"results":{"codes":[],"phrases":[],"report":"none"},"stdout_to":null}],"config":"detekt.yml","files":["a.kt"],"fix":null,"per_file_on_failure":false,"placeholders":[],"tool":"detekt","tool_files":[["detekt.yml","bound.cfg"]]}]}"#,
        ),
        (
            Tool {
                class: "asciidoc",
                file: "a.adoc",
                id: "asciidoctor",
            },
            "lint",
            None,
            r#"{"context":{},"max_rounds":10,"schema_version":37,"sources":{},"stages":[{"check_budget":0,"checks":[{"command":{"argv":["external/asciidoctor/asciidoctor","--out-file=-","--failure-level=WARN","--safe-mode=secure","${files}"],"argv_limit":32000,"cwd":"","dll_dirs":[],"env":[],"globs":"literal","inherit":["SystemRoot"],"make_archives":[],"make_copies":[],"make_dirs":[],"make_extracts":[],"make_files":[],"outputs":[],"path_tools":[],"resolve_args":[],"resolve_program":false,"runfiles":"own_if_present","scrub":[],"short_tmp":false,"sort_json":false},"files":null,"if_ok":false,"rendered":null,"results":{"codes":[],"phrases":[],"report":"none"},"stdout_to":null}],"config":null,"files":["a.adoc"],"fix":null,"per_file_on_failure":false,"placeholders":[],"tool":"asciidoctor","tool_files":[]}]}"#,
        ),
        (
            Tool {
                class: "typst",
                file: "a.typ",
                id: "tinymist",
            },
            "lint",
            None,
            r#"{"context":{},"max_rounds":10,"schema_version":37,"sources":{},"stages":[{"check_budget":0,"checks":[{"command":{"argv":["external/tinymist/tinymist","lint","--root","${scratch}","--ignore-system-fonts","--diagnostic-format","short","${files}"],"argv_limit":32000,"cwd":"","dll_dirs":[],"env":[],"globs":"literal","inherit":["SystemRoot"],"make_archives":[],"make_copies":[],"make_dirs":[],"make_extracts":[],"make_files":[],"outputs":[],"path_tools":[],"resolve_args":[],"resolve_program":false,"runfiles":"none","scrub":[],"short_tmp":false,"sort_json":false},"files":null,"if_ok":false,"rendered":null,"results":{"codes":[],"phrases":[],"report":"none"},"stdout_to":null}],"config":null,"files":["a.typ"],"fix":null,"per_file_on_failure":false,"placeholders":[],"tool":"tinymist","tool_files":[]}]}"#,
        ),
        (
            Tool {
                class: "toml",
                file: "a.toml",
                id: "taplo",
            },
            "lint",
            None,
            r#"{"context":{},"max_rounds":10,"schema_version":37,"sources":{},"stages":[{"check_budget":null,"checks":[{"command":{"argv":["external/taplo/taplo","lint","--colors=never","--no-auto-config","--schema","${scratch_url}/dx-taplo-lint/schema.json","${files}"],"argv_limit":32000,"cwd":"","dll_dirs":[],"env":[],"globs":"paths","inherit":["SystemRoot"],"make_archives":[],"make_copies":[],"make_dirs":[],"make_extracts":[],"make_files":[],"outputs":[],"path_tools":[],"resolve_args":[],"resolve_program":false,"runfiles":"none","scrub":[],"short_tmp":false,"sort_json":false},"files":null,"if_ok":false,"rendered":null,"results":{"codes":[],"phrases":[],"report":"none"},"stdout_to":null}],"config":null,"files":["a.toml"],"fix":{"accept":[0],"batch_budget":24000,"cell_sources":false,"clean_report":"none","command":{"argv":["external/taplo/taplo","format","--colors=never","--no-auto-config","${files}"],"argv_limit":32000,"cwd":"","dll_dirs":[],"env":[],"globs":"paths","inherit":["SystemRoot"],"make_archives":[],"make_copies":[],"make_dirs":[],"make_extracts":[],"make_files":[],"outputs":[],"path_tools":[],"resolve_args":[],"resolve_program":false,"runfiles":"none","scrub":[],"short_tmp":false,"sort_json":false},"crash":["*load_config: invalid configuration file*"],"groups":[],"match_newlines":false,"outputs_only":false,"quiet_stderr":false,"results":{"codes":[],"phrases":[],"report":"none"}},"per_file_on_failure":false,"placeholders":[],"tool":"taplo","tool_files":[]}]}"#,
        ),
        (
            Tool {
                class: "toml",
                file: "a.toml",
                id: "taplo",
            },
            "format",
            None,
            r#"{"context":{},"max_rounds":10,"schema_version":37,"sources":{},"stages":[{"check_budget":null,"checks":[{"command":{"argv":["external/taplo/taplo","format","--colors=never","--no-auto-config","--check","${files}"],"argv_limit":32000,"cwd":"","dll_dirs":[],"env":[],"globs":"paths","inherit":["SystemRoot"],"make_archives":[],"make_copies":[],"make_dirs":[],"make_extracts":[],"make_files":[],"outputs":[],"path_tools":[],"resolve_args":[],"resolve_program":false,"runfiles":"none","scrub":[],"short_tmp":false,"sort_json":false},"files":null,"if_ok":false,"rendered":null,"results":{"codes":[],"phrases":[],"report":"none"},"stdout_to":null}],"config":null,"files":["a.toml"],"fix":{"accept":[0],"batch_budget":24000,"cell_sources":false,"clean_report":"blank","command":{"argv":["external/taplo/taplo","format","--colors=never","--no-auto-config","${files}"],"argv_limit":32000,"cwd":"","dll_dirs":[],"env":[],"globs":"paths","inherit":["SystemRoot"],"make_archives":[],"make_copies":[],"make_dirs":[],"make_extracts":[],"make_files":[],"outputs":[],"path_tools":[],"resolve_args":[],"resolve_program":false,"runfiles":"none","scrub":[],"short_tmp":false,"sort_json":false},"crash":["*load_config: invalid configuration file*"],"groups":[],"match_newlines":false,"outputs_only":false,"quiet_stderr":false,"results":{"codes":[],"phrases":[],"report":"none"}},"per_file_on_failure":true,"placeholders":[],"tool":"taplo","tool_files":[]}]}"#,
        ),
        (
            Tool {
                class: "fsharp",
                file: "a.fs",
                id: "fantomas",
            },
            "format",
            None,
            r#"{"context":{},"max_rounds":10,"schema_version":37,"sources":{},"stages":[{"check_budget":null,"checks":[{"command":{"argv":["external/fantomas/fantomas","check","--json","${files}"],"argv_limit":32000,"cwd":"","dll_dirs":[],"env":[],"globs":"literal","inherit":["SystemRoot"],"make_archives":[],"make_copies":[],"make_dirs":[],"make_extracts":[],"make_files":[["${scratch}/.editorconfig","root = true\n\n[*.{fs,fsi,fsx}]\nend_of_line = lf\n"]],"outputs":[],"path_tools":[],"resolve_args":[],"resolve_program":false,"runfiles":"own","scrub":[],"short_tmp":false,"sort_json":false},"files":null,"if_ok":false,"rendered":null,"results":{"codes":[],"phrases":[],"report":"none"},"stdout_to":null}],"config":null,"files":["a.fs"],"fix":{"accept":[0],"batch_budget":24000,"cell_sources":false,"clean_report":"exit","command":{"argv":["external/fantomas/fantomas","${files}"],"argv_limit":32000,"cwd":"","dll_dirs":[],"env":[],"globs":"literal","inherit":["SystemRoot"],"make_archives":[],"make_copies":[],"make_dirs":[],"make_extracts":[],"make_files":[["${scratch}/.editorconfig","root = true\n\n[*.{fs,fsi,fsx}]\nend_of_line = lf\n"]],"outputs":[],"path_tools":[],"resolve_args":[],"resolve_program":false,"runfiles":"own","scrub":[],"short_tmp":false,"sort_json":false},"crash":[],"groups":[],"match_newlines":false,"outputs_only":false,"quiet_stderr":false,"results":{"codes":[],"phrases":[],"report":"none"}},"per_file_on_failure":false,"placeholders":[],"tool":"fantomas","tool_files":[]}]}"#,
        ),
        (
            Tool {
                class: "starlark",
                file: "BUILD.bazel",
                id: "buildifier",
            },
            "lint",
            None,
            r#"{"context":{},"max_rounds":10,"schema_version":37,"sources":{},"stages":[{"check_budget":24000,"checks":[{"command":{"argv":["external/buildifier/buildifier","--mode=check","--format=json","--lint=warn","--config=off","${files}"],"argv_limit":32000,"cwd":"","dll_dirs":[],"env":[],"globs":"literal","inherit":["SystemRoot"],"make_archives":[],"make_copies":[],"make_dirs":[],"make_extracts":[],"make_files":[],"outputs":[],"path_tools":[],"resolve_args":[],"resolve_program":false,"runfiles":"none","scrub":[],"short_tmp":false,"sort_json":false},"files":null,"if_ok":false,"rendered":null,"results":{"codes":[],"phrases":[],"report":"none"},"stdout_to":null}],"config":null,"files":["BUILD.bazel"],"fix":{"accept":[0],"batch_budget":24000,"cell_sources":false,"clean_report":"file_states","command":{"argv":["external/buildifier/buildifier","--mode=fix","--lint=fix","--config=off","${files}"],"argv_limit":32000,"cwd":"","dll_dirs":[],"env":[],"globs":"literal","inherit":["SystemRoot"],"make_archives":[],"make_copies":[],"make_dirs":[],"make_extracts":[],"make_files":[],"outputs":[],"path_tools":[],"resolve_args":[],"resolve_program":false,"runfiles":"none","scrub":[],"short_tmp":false,"sort_json":false},"crash":[],"groups":[],"match_newlines":false,"outputs_only":false,"quiet_stderr":false,"results":{"codes":[],"phrases":[],"report":"none"}},"per_file_on_failure":false,"placeholders":[],"tool":"buildifier","tool_files":[]}]}"#,
        ),
        (
            Tool {
                class: "starlark",
                file: "BUILD.bazel",
                id: "buildifier",
            },
            "format",
            None,
            r#"{"context":{},"max_rounds":10,"schema_version":37,"sources":{},"stages":[{"check_budget":24000,"checks":[{"command":{"argv":["external/buildifier/buildifier","--mode=check","--format=json","--lint=warn","--config=off","${files}"],"argv_limit":32000,"cwd":"","dll_dirs":[],"env":[],"globs":"literal","inherit":["SystemRoot"],"make_archives":[],"make_copies":[],"make_dirs":[],"make_extracts":[],"make_files":[],"outputs":[],"path_tools":[],"resolve_args":[],"resolve_program":false,"runfiles":"none","scrub":[],"short_tmp":false,"sort_json":false},"files":null,"if_ok":false,"rendered":null,"results":{"codes":[],"phrases":[],"report":"none"},"stdout_to":null}],"config":null,"files":["BUILD.bazel"],"fix":{"accept":[0],"batch_budget":24000,"cell_sources":false,"clean_report":"file_states","command":{"argv":["external/buildifier/buildifier","--mode=fix","--lint=fix","--config=off","${files}"],"argv_limit":32000,"cwd":"","dll_dirs":[],"env":[],"globs":"literal","inherit":["SystemRoot"],"make_archives":[],"make_copies":[],"make_dirs":[],"make_extracts":[],"make_files":[],"outputs":[],"path_tools":[],"resolve_args":[],"resolve_program":false,"runfiles":"none","scrub":[],"short_tmp":false,"sort_json":false},"crash":[],"groups":[],"match_newlines":false,"outputs_only":false,"quiet_stderr":false,"results":{"codes":[],"phrases":[],"report":"none"}},"per_file_on_failure":false,"placeholders":[],"tool":"buildifier","tool_files":[]}]}"#,
        ),
        (
            Tool {
                class: "dart",
                file: "a.dart",
                id: "dart",
            },
            "format",
            None,
            r#"{"context":{},"max_rounds":10,"schema_version":37,"sources":{},"stages":[{"check_budget":null,"checks":[{"command":{"argv":["external/dart/dart","--suppress-analytics","format","--output=none","--set-exit-if-changed","${files}"],"argv_limit":32000,"cwd":"","dll_dirs":[],"env":[],"globs":"literal","inherit":["SystemRoot"],"make_archives":[],"make_copies":[],"make_dirs":[],"make_extracts":[],"make_files":[],"outputs":[],"path_tools":[],"resolve_args":[],"resolve_program":false,"runfiles":"none","scrub":["in #.# seconds"],"short_tmp":false,"sort_json":false},"files":null,"if_ok":false,"rendered":null,"results":{"codes":[],"phrases":[],"report":"none"},"stdout_to":null}],"config":null,"files":["a.dart"],"fix":{"accept":[0],"batch_budget":24000,"cell_sources":false,"clean_report":"exit","command":{"argv":["external/dart/dart","--suppress-analytics","format","--output=write","${files}"],"argv_limit":32000,"cwd":"","dll_dirs":[],"env":[],"globs":"literal","inherit":["SystemRoot"],"make_archives":[],"make_copies":[],"make_dirs":[],"make_extracts":[],"make_files":[],"outputs":[],"path_tools":[],"resolve_args":[],"resolve_program":false,"runfiles":"none","scrub":["in #.# seconds"],"short_tmp":false,"sort_json":false},"crash":[],"groups":[],"match_newlines":false,"outputs_only":false,"quiet_stderr":false,"results":{"codes":[],"phrases":[],"report":"none"}},"per_file_on_failure":false,"placeholders":[],"tool":"dart","tool_files":[]}]}"#,
        ),
        (
            Tool {
                class: "gherkin",
                file: "f/a.feature",
                id: "gplint",
            },
            "lint",
            Some(".gplintrc"),
            r#"{"context":{},"max_rounds":10,"schema_version":37,"sources":{},"stages":[{"check_budget":null,"checks":[{"command":{"argv":["external/gplint/gplint","-f","json","-i","dx-gplint-no-ignore","-c","${scratch}/.gplintrc","${files}"],"argv_limit":32000,"cwd":"","dll_dirs":[],"env":[],"globs":"literal","inherit":["SystemRoot"],"make_archives":[],"make_copies":[],"make_dirs":[],"make_extracts":[],"make_files":[],"outputs":[],"path_tools":[],"resolve_args":[],"resolve_program":false,"runfiles":"own_if_present","scrub":[],"short_tmp":false,"sort_json":false},"files":null,"if_ok":false,"rendered":null,"results":{"codes":[],"phrases":[],"report":"none"},"stdout_to":null}],"config":".gplintrc","files":["f/a.feature"],"fix":null,"per_file_on_failure":false,"placeholders":[],"tool":"gplint","tool_files":[[".gplintrc","bound.cfg"]]}]}"#,
        ),
        (
            Tool {
                class: "markdown",
                file: "d/a.md",
                id: "markdown_check",
            },
            "lint",
            None,
            r#"{"context":{},"max_rounds":10,"schema_version":37,"sources":{},"stages":[{"check_budget":null,"checks":[{"command":{"argv":["external/markdown_check/markdown_check","--root","${scratch}","--files","${scratch}/.dx-file-list/markdown_check.json","--kind","unclosed-code-fence","--kind","heading-hierarchy","--kind","missing-code-fence-language"],"argv_limit":32000,"cwd":"","dll_dirs":[],"env":[],"globs":"literal","inherit":["SystemRoot"],"make_archives":[],"make_copies":[],"make_dirs":[],"make_extracts":[],"make_files":[["${scratch}/.dx-file-list/markdown_check.json","{\"sources\":[\"d/a.md\"]}"]],"outputs":[],"path_tools":[],"resolve_args":[],"resolve_program":false,"runfiles":"none","scrub":[],"short_tmp":false,"sort_json":false},"files":null,"if_ok":false,"rendered":null,"results":{"codes":[],"phrases":[],"report":"none"},"stdout_to":null}],"config":null,"files":["d/a.md"],"fix":null,"per_file_on_failure":false,"placeholders":[],"tool":"markdown_check","tool_files":[]}]}"#,
        ),
        (
            Tool {
                class: "toml",
                file: "d/a.toml",
                id: "schema_check",
            },
            "typecheck",
            None,
            r#"{"context":{},"max_rounds":1,"schema_version":37,"sources":{},"stages":[{"check_budget":null,"checks":[{"command":{"argv":["external/schema_check/schema_check","--root","${scratch}","--files","${scratch}/.dx-file-list/schema_check.json"],"argv_limit":32000,"cwd":"","dll_dirs":[],"env":[],"globs":"literal","inherit":["SystemRoot"],"make_archives":[],"make_copies":[],"make_dirs":[],"make_extracts":[],"make_files":[["${scratch}/.dx-file-list/schema_check.json","{\"schemas\":[],\"sources\":[\"d/a.toml\"]}"]],"outputs":[],"path_tools":[],"resolve_args":[],"resolve_program":false,"runfiles":"none","scrub":[],"short_tmp":false,"sort_json":false},"files":null,"if_ok":false,"rendered":null,"results":{"codes":[],"phrases":[],"report":"none"},"stdout_to":null}],"config":null,"files":["d/a.toml"],"fix":null,"per_file_on_failure":false,"placeholders":[],"tool":"schema_check","tool_files":[]}]}"#,
        ),
        (
            Tool {
                class: "php",
                file: "p/a.php",
                id: "phpcs",
            },
            "lint",
            None,
            r#"{"context":{},"max_rounds":10,"schema_version":37,"sources":{},"stages":[{"check_budget":null,"checks":[{"command":{"argv":["external/phpcs/phpcs","--report=json","-q","--no-colors","--no-cache","--basepath=","--standard=PSR12","--","${files}"],"argv_limit":32000,"cwd":"","dll_dirs":[],"env":[],"globs":"literal","inherit":["SystemRoot"],"make_archives":[],"make_copies":[],"make_dirs":[],"make_extracts":[],"make_files":[],"outputs":[],"path_tools":[],"resolve_args":[],"resolve_program":false,"runfiles":"none","scrub":[],"short_tmp":false,"sort_json":false},"files":null,"if_ok":false,"rendered":null,"results":{"codes":[],"phrases":[],"report":"none"},"stdout_to":null}],"config":null,"files":["p/a.php"],"fix":null,"per_file_on_failure":false,"placeholders":[],"tool":"phpcs","tool_files":[]}]}"#,
        ),
        (
            Tool {
                class: "php",
                file: "p/a.php",
                id: "phpstan",
            },
            "lint",
            None,
            r#"{"context":{},"max_rounds":10,"schema_version":37,"sources":{},"stages":[{"check_budget":null,"checks":[{"command":{"argv":["external/phpstan/phpstan","analyse","--no-progress","--no-interaction","--error-format=json","-c","${scratch}/.dx-phpstan/dx.neon","--","${files}"],"argv_limit":32000,"cwd":"","dll_dirs":[],"env":[],"globs":"literal","inherit":["SystemRoot"],"make_archives":[],"make_copies":[],"make_dirs":["${scratch}/.dx-phpstan/tmp"],"make_extracts":[],"make_files":[["${scratch}/.dx-phpstan/dx.neon","parameters:\n    level: 5\n    tmpDir: '${scratch}/.dx-phpstan/tmp'\n    parallel:\n        maximumNumberOfProcesses: 0\n"]],"outputs":[],"path_tools":[],"resolve_args":[],"resolve_program":false,"runfiles":"none","scrub":[],"short_tmp":false,"sort_json":false},"files":null,"if_ok":false,"rendered":null,"results":{"codes":[],"phrases":[],"report":"none"},"stdout_to":null}],"config":null,"files":["p/a.php"],"fix":null,"per_file_on_failure":false,"placeholders":[],"tool":"phpstan","tool_files":[]}]}"#,
        ),
        (
            Tool {
                class: "dart",
                file: "dart/a.dart",
                id: "dart",
            },
            "lint",
            None,
            r#"{"context":{},"max_rounds":10,"schema_version":37,"sources":{},"stages":[{"check_budget":null,"checks":[{"command":{"argv":["external/dart/dart","--suppress-analytics","analyze","--format=json","--cache=${scratch}/.dx-dart-analysis","${scratch}/analysis_options.yaml","${files}"],"argv_limit":32000,"cwd":"","dll_dirs":[],"env":[],"globs":"literal","inherit":["SystemRoot"],"make_archives":[],"make_copies":[],"make_dirs":[],"make_extracts":[],"make_files":[],"outputs":[],"path_tools":[],"resolve_args":[],"resolve_program":false,"runfiles":"none","scrub":["in #.# seconds"],"short_tmp":false,"sort_json":false},"files":null,"if_ok":false,"rendered":null,"results":{"codes":[],"phrases":[],"report":"none"},"stdout_to":null}],"config":null,"files":["dart/a.dart"],"fix":null,"per_file_on_failure":false,"placeholders":[],"tool":"dart","tool_files":[]}]}"#,
        ),
        (
            Tool {
                class: "dart",
                file: "dart/a.dart",
                id: "dart",
            },
            "typecheck",
            None,
            r#"{"context":{},"max_rounds":1,"schema_version":37,"sources":{},"stages":[{"check_budget":null,"checks":[{"command":{"argv":["external/dart/dart","--suppress-analytics","analyze","--format=json","--cache=${scratch}/.dx-dart-analysis","${scratch}/analysis_options.yaml","${files}"],"argv_limit":32000,"cwd":"","dll_dirs":[],"env":[],"globs":"literal","inherit":["SystemRoot"],"make_archives":[],"make_copies":[],"make_dirs":[],"make_extracts":[],"make_files":[],"outputs":[],"path_tools":[],"resolve_args":[],"resolve_program":false,"runfiles":"none","scrub":["in #.# seconds"],"short_tmp":false,"sort_json":false},"files":null,"if_ok":false,"rendered":null,"results":{"codes":[],"phrases":[],"report":"none"},"stdout_to":null}],"config":null,"files":["dart/a.dart"],"fix":null,"per_file_on_failure":false,"placeholders":[],"tool":"dart","tool_files":[]}]}"#,
        ),
        (
            Tool {
                class: "python",
                file: "py/a.py",
                id: "ruff",
            },
            "format",
            None,
            r#"{"context":{},"max_rounds":10,"schema_version":37,"sources":{},"stages":[{"check_budget":24000,"checks":[{"command":{"argv":["external/ruff/ruff","format","--isolated","--config","src = [${file_dirs}]","--no-cache","--no-respect-gitignore","--check","--output-format","json","${files}"],"argv_limit":32000,"cwd":"","dll_dirs":[],"env":[],"globs":"literal","inherit":["SystemRoot"],"make_archives":[],"make_copies":[],"make_dirs":[],"make_extracts":[],"make_files":[],"outputs":[],"path_tools":[],"resolve_args":[],"resolve_program":false,"runfiles":"none","scrub":[],"short_tmp":false,"sort_json":false},"files":null,"if_ok":false,"rendered":null,"results":{"codes":[],"phrases":[],"report":"none"},"stdout_to":null}],"config":null,"files":["py/a.py"],"fix":{"accept":[0],"batch_budget":24000,"cell_sources":true,"clean_report":"blank","command":{"argv":["external/ruff/ruff","format","--isolated","--config","src = [${file_dirs}]","--no-cache","--no-respect-gitignore","${files}"],"argv_limit":32000,"cwd":"","dll_dirs":[],"env":[],"globs":"literal","inherit":["SystemRoot"],"make_archives":[],"make_copies":[],"make_dirs":[],"make_extracts":[],"make_files":[],"outputs":[],"path_tools":[],"resolve_args":[],"resolve_program":false,"runfiles":"none","scrub":[],"short_tmp":false,"sort_json":false},"crash":[],"groups":[],"match_newlines":false,"outputs_only":false,"quiet_stderr":false,"results":{"codes":[],"phrases":[],"report":"none"}},"per_file_on_failure":false,"placeholders":["py/a.py"],"tool":"ruff","tool_files":[]}]}"#,
        ),
        (
            Tool {
                class: "python",
                file: "py/a.py",
                id: "ruff",
            },
            "lint",
            None,
            r#"{"context":{},"max_rounds":10,"schema_version":37,"sources":{},"stages":[{"check_budget":24000,"checks":[{"command":{"argv":["external/ruff/ruff","check","--isolated","--config","src = [${file_dirs}]","--no-cache","--no-respect-gitignore","--ignore","EXE001,EXE002","--output-format","json","${files}"],"argv_limit":32000,"cwd":"","dll_dirs":[],"env":[],"globs":"literal","inherit":["SystemRoot"],"make_archives":[],"make_copies":[],"make_dirs":[],"make_extracts":[],"make_files":[],"outputs":[],"path_tools":[],"resolve_args":[],"resolve_program":false,"runfiles":"none","scrub":[],"short_tmp":false,"sort_json":false},"files":null,"if_ok":false,"rendered":null,"results":{"codes":[],"phrases":[],"report":"none"},"stdout_to":null}],"config":null,"files":["py/a.py"],"fix":{"accept":[0,1],"batch_budget":24000,"cell_sources":true,"clean_report":"none","command":{"argv":["external/ruff/ruff","check","--isolated","--config","src = [${file_dirs}]","--no-cache","--no-respect-gitignore","--ignore","EXE001,EXE002","--fix","${files}"],"argv_limit":32000,"cwd":"","dll_dirs":[],"env":[],"globs":"literal","inherit":["SystemRoot"],"make_archives":[],"make_copies":[],"make_dirs":[],"make_extracts":[],"make_files":[],"outputs":[],"path_tools":[],"resolve_args":[],"resolve_program":false,"runfiles":"none","scrub":[],"short_tmp":false,"sort_json":false},"crash":[],"groups":[],"match_newlines":false,"outputs_only":false,"quiet_stderr":false,"results":{"codes":[],"phrases":[],"report":"none"}},"per_file_on_failure":false,"placeholders":["py/a.py"],"tool":"ruff","tool_files":[]}]}"#,
        ),
    ] {
        let (_dir, root, request) = tool_request(&tool, capability, "{}\n# typed: true\n");
        if let Some(config) = config {
            let bound = root.join("bound.cfg");
            fs::write(&bound, "{}\n").unwrap();
            edited(&request, |doc| {
                let entry = &mut doc["tools"][tool.id];
                entry["config"] = json!(config);
                entry["files"] = json!([{"mirror_rel": config, "exec": bound.to_str().unwrap()}]);
            });
        }
        let output = root.join("plan.json");
        plan(&request, output.to_str().unwrap()).unwrap();
        let bytes = fs::read(&output).unwrap();
        let mut planned = Plan::from_json(&bytes).unwrap();
        assert_eq!(planned.to_json().as_bytes(), bytes, "{}", tool.id);
        planned.sources.clear();
        for file in &mut planned.stages[0].tool_files {
            file.1 = Path::new(&file.1)
                .strip_prefix(&root)
                .unwrap()
                .to_str()
                .unwrap()
                .to_owned();
        }
        let stage = &mut planned.stages[0];
        for step in &mut stage.checks {
            step.results = Results::default();
        }
        if let Some(fix) = stage.fix.as_mut() {
            fix.results = Results::default();
        }
        let checks = stage.checks.iter_mut().map(|step| &mut step.command);
        for command in checks.chain(stage.fix.as_mut().map(|fix| &mut fix.command)) {
            command.env.clear();
            if cfg!(windows) {
                command.lock.clear();
                command
                    .make_dirs
                    .retain(|dir| !dir.starts_with(SCRATCH_PARENT));
            }
        }
        let with_forward_slashes = |json: &str| {
            if cfg!(windows) {
                json.replace(r"\\", "/")
            } else {
                json.to_owned()
            }
        };
        assert_eq!(
            with_forward_slashes(&planned.to_json()),
            with_forward_slashes(golden),
            "{}",
            tool.id
        );
    }
}
