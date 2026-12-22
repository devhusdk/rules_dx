use quality_finding::common::FileFinding;
use quality_finding::{ColumnEncoding, TextPosition};
use quality_parse::delegated::{self, Upstream};
use quality_result::proto::Diagnostic;

use super::check::{CheckCall, ToolDef};
use super::split::SplitCheck;
use super::{
    AppliedClippy, BTreeMap, BTreeSet, RealBackend, RealTool, RunnerError, failed, reanchor,
    with_staged,
};

pub(super) fn clippy_key(found: &FileFinding) -> AppliedClippy {
    (
        found.file.clone(),
        found.finding.rule_id.clone(),
        found.finding.start.line,
        found.finding.start.column,
    )
}

#[derive(Debug, Default)]
pub(super) struct ClippyFixes {
    pub applied: BTreeSet<AppliedClippy>,
    pub spliced: BTreeMap<String, Spliced>,
}

#[derive(Debug)]
pub(super) struct Spliced {
    pub after: String,
    pub before: String,
    pub edits: Vec<Splice>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Splice {
    pub end: usize,
    pub replacement: usize,
    pub start: usize,
}

#[derive(Clone, Copy)]
enum Edge {
    End,
    Start,
}

impl Spliced {
    fn rebase(&self, found: &mut FileFinding) {
        let FileFinding { file, finding } = found;
        let encoding = finding.encoding;
        finding.start = self.moved(finding.start, Edge::Start, encoding);
        finding.end = finding.end.map(|end| self.moved(end, Edge::End, encoding));
        let own = dx_path_core::posix_str(file);
        for location in finding
            .related
            .iter_mut()
            .filter_map(|item| item.location.as_mut())
            .filter(|location| dx_path_core::posix_str(&location.file) == own)
        {
            location.start = self.moved(location.start, Edge::Start, encoding);
            location.end = location.end.map(|end| self.moved(end, Edge::End, encoding));
        }
    }

    fn moved(&self, position: TextPosition, edge: Edge, encoding: ColumnEncoding) -> TextPosition {
        quality_adapter::line_col_to_byte(&self.before, position.line, position.column, encoding)
            .and_then(|old| usize::try_from(old).ok())
            .and_then(|old| position_at(&self.after, self.moved_byte(old, edge), encoding))
            .unwrap_or(position)
    }

    fn moved_byte(&self, old: usize, edge: Edge) -> usize {
        let (mut old_cursor, mut new_cursor) = (0, 0);
        for edit in &self.edits {
            let passed = edit.end < old
                || (edit.end == old && (edit.start < old || matches!(edge, Edge::Start)));
            if passed {
                new_cursor += edit.start - old_cursor + edit.replacement;
                old_cursor = edit.end;
            } else if edit.start < old {
                let new = new_cursor + edit.start - old_cursor;
                return match edge {
                    Edge::Start => new,
                    Edge::End => new + edit.replacement,
                };
            } else {
                break;
            }
        }
        new_cursor + old - old_cursor
    }
}

fn position_at(text: &str, byte: usize, encoding: ColumnEncoding) -> Option<TextPosition> {
    let head = text.get(..byte)?;
    let line_start = head.rfind('\n').map_or(0, |newline| newline + 1);
    Some(TextPosition {
        line: head.bytes().filter(|&each| each == b'\n').count() as u64 + 1,
        column: quality_adapter::column_width(head.get(line_start..)?, encoding) + 1,
    })
}

pub(super) const TOOLS: &[ToolDef] = &[
    ToolDef {
        id: "clippy",
        run: clippy,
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

fn read_upstream<'tool>(
    tool_id: &str,
    tool: &'tool RealTool,
) -> Result<Upstream<'tool>, RunnerError> {
    Upstream::read(tool_id, &tool.upstream_diagnostics, &tool.tool_files).map_err(failed)
}

pub(super) fn findings(
    _backend: &RealBackend,
    call: &CheckCall<'_>,
) -> Result<Vec<FileFinding>, RunnerError> {
    let upstream = read_upstream(call.tool_id, call.tool)?;
    with_staged(call, true, |batch| {
        delegated::findings(call.tool_id, call.capability, &upstream, batch).map_err(failed)
    })
}

fn clippy(backend: &RealBackend, call: &CheckCall<'_>) -> Result<Vec<FileFinding>, RunnerError> {
    let pairs = &call.staged.pairs;
    let rels: Vec<&str> = pairs.iter().map(|pair| pair.0.as_str()).collect();
    let fixes = backend.clippy_fixes.borrow();
    let mut findings = clippy_upstream_findings(call.tool_id, call.tool, &rels)?;
    findings.retain(|found| !fixes.applied.contains(&clippy_key(found)));
    for found in &mut findings {
        if let Some(spliced) = fixes.spliced.get(&found.file) {
            spliced.rebase(found);
        }
        let absolute = reanchor(call.tool_id, pairs, &found.file)?;
        found.file = absolute.to_string_lossy().into_owned();
    }
    Ok(findings)
}

pub(super) fn clippy_upstream_findings(
    tool_id: &str,
    tool: &RealTool,
    rels: &[&str],
) -> Result<Vec<FileFinding>, RunnerError> {
    delegated::clippy(tool_id, &read_upstream(tool_id, tool)?, rels).map_err(failed)
}

pub(super) fn build_dep_diagnostics(
    tool_id: &str,
    tool: &RealTool,
) -> Result<Vec<Diagnostic>, RunnerError> {
    delegated::build_dep_diagnostics(tool_id, &read_upstream(tool_id, tool)?).map_err(failed)
}
