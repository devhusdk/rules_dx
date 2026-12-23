use alloc::collections::BTreeMap;

use quality_finding::common::FileFinding;
use quality_parse::delegated::{self, Upstream};
use quality_result::proto::Diagnostic;

use super::check::{CheckCall, ToolDef};
use super::split::SplitCheck;
use super::{RealBackend, RealTool, RunnerError, failed, with_staged};

pub(super) const TOOLS: &[ToolDef] = &[
    ToolDef {
        id: "clippy",
        run: findings,
    },
    ToolDef {
        id: "rustc",
        run: findings,
    },
    ToolDef {
        id: "roslyn",
        run: findings,
    },
    ToolDef {
        id: "csc",
        run: findings,
    },
    ToolDef {
        id: "fsc",
        run: findings,
    },
    ToolDef {
        id: "erlc",
        run: findings,
    },
    ToolDef {
        id: "elixirc",
        run: findings,
    },
    ToolDef {
        id: "clang_syntax",
        run: findings,
    },
    ToolDef {
        id: "flang",
        run: findings,
    },
    ToolDef {
        id: "ghc",
        run: findings,
    },
    ToolDef {
        id: "ldc",
        run: findings,
    },
    ToolDef {
        id: "ocaml",
        run: findings,
    },
    ToolDef {
        id: "swiftc",
        run: findings,
    },
    ToolDef {
        id: "zig",
        run: findings,
    },
    ToolDef {
        id: "javac",
        run: findings,
    },
    ToolDef {
        id: "kotlinc",
        run: findings,
    },
    ToolDef {
        id: "scalac",
        run: findings,
    },
    ToolDef {
        id: "nvcc_syntax",
        run: findings,
    },
    ToolDef {
        id: "errcheck",
        run: findings,
    },
    ToolDef {
        id: "gotype",
        run: findings,
    },
    ToolDef {
        id: "govet",
        run: findings,
    },
    ToolDef {
        id: "tsc",
        run: findings,
    },
    ToolDef {
        id: "zanuda",
        run: |backend, call| backend.check_zanuda(call),
    },
];

pub(super) const SPLIT_CHECKS: &[SplitCheck] = &[
    SplitCheck {
        each_file: false,
        id: "clippy",
        invocation: None,
        per_file_on_failure: |_| false,
    },
    SplitCheck {
        each_file: false,
        id: "clang_syntax",
        invocation: None,
        per_file_on_failure: |_| false,
    },
    SplitCheck {
        each_file: false,
        id: "csc",
        invocation: None,
        per_file_on_failure: |_| false,
    },
    SplitCheck {
        each_file: false,
        id: "elixirc",
        invocation: None,
        per_file_on_failure: |_| false,
    },
    SplitCheck {
        each_file: false,
        id: "erlc",
        invocation: None,
        per_file_on_failure: |_| false,
    },
    SplitCheck {
        each_file: false,
        id: "errcheck",
        invocation: None,
        per_file_on_failure: |_| false,
    },
    SplitCheck {
        each_file: false,
        id: "flang",
        invocation: None,
        per_file_on_failure: |_| false,
    },
    SplitCheck {
        each_file: false,
        id: "fsc",
        invocation: None,
        per_file_on_failure: |_| false,
    },
    SplitCheck {
        each_file: false,
        id: "ghc",
        invocation: None,
        per_file_on_failure: |_| false,
    },
    SplitCheck {
        each_file: false,
        id: "gotype",
        invocation: None,
        per_file_on_failure: |_| false,
    },
    SplitCheck {
        each_file: false,
        id: "govet",
        invocation: None,
        per_file_on_failure: |_| false,
    },
    SplitCheck {
        each_file: false,
        id: "javac",
        invocation: None,
        per_file_on_failure: |_| false,
    },
    SplitCheck {
        each_file: false,
        id: "kotlinc",
        invocation: None,
        per_file_on_failure: |_| false,
    },
    SplitCheck {
        each_file: false,
        id: "ldc",
        invocation: None,
        per_file_on_failure: |_| false,
    },
    SplitCheck {
        each_file: false,
        id: "nvcc_syntax",
        invocation: None,
        per_file_on_failure: |_| false,
    },
    SplitCheck {
        each_file: false,
        id: "ocaml",
        invocation: None,
        per_file_on_failure: |_| false,
    },
    SplitCheck {
        each_file: false,
        id: "roslyn",
        invocation: None,
        per_file_on_failure: |_| false,
    },
    SplitCheck {
        each_file: false,
        id: "rustc",
        invocation: None,
        per_file_on_failure: |_| false,
    },
    SplitCheck {
        each_file: false,
        id: "scalac",
        invocation: None,
        per_file_on_failure: |_| false,
    },
    SplitCheck {
        each_file: false,
        id: "swiftc",
        invocation: None,
        per_file_on_failure: |_| false,
    },
    SplitCheck {
        each_file: false,
        id: "tsc",
        invocation: None,
        per_file_on_failure: |_| false,
    },
    SplitCheck {
        each_file: false,
        id: "zig",
        invocation: None,
        per_file_on_failure: |_| false,
    },
];

pub(super) fn read_upstream<'tool>(
    tool_id: &str,
    tool: &'tool RealTool,
) -> Result<Upstream<'tool>, RunnerError> {
    Upstream::read(tool_id, &tool.upstream_diagnostics, &tool.tool_files).map_err(failed)
}

pub(super) fn findings(
    backend: &RealBackend,
    call: &CheckCall<'_>,
) -> Result<Vec<FileFinding>, RunnerError> {
    let upstream = read_upstream(call.tool_id, call.tool)?;
    let fixes = backend.clippy_fixes.borrow();
    with_staged(call, true, |batch| {
        delegated::findings(call.tool_id, call.capability, &upstream, batch, &fixes).map_err(failed)
    })
}

pub(super) fn pathless_diagnostics(
    tool_id: &str,
    tool: &RealTool,
    files: &BTreeMap<String, String>,
) -> Result<Vec<Diagnostic>, RunnerError> {
    let rels: Vec<&str> = files.keys().map(String::as_str).collect();
    delegated::pathless_diagnostics(tool_id, &read_upstream(tool_id, tool)?, &rels).map_err(failed)
}
