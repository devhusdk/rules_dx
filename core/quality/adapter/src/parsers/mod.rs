mod actionlint;
mod ansible_lint;
mod avro;
mod bicep;
mod biome;
mod buf;
mod buildifier;
mod capnp;
mod cfn_lint;
mod check_jsonschema;
mod checkmake;
mod chktex;
mod clang_format;
mod clang_syntax;
mod clang_tidy;
mod cmakelint;
mod container_structure_test;
mod credo;
mod csharpier;
mod cue;
mod dart_analyze;
mod dart_format;
mod deadnix;
mod detekt;
mod dialyzer;
mod djlint;
mod docstrfmt;
mod dscanner;
mod elixirc;
mod elvis;
mod erlc;
mod erlfmt;
mod eslint;
mod fantomas;
mod flang;
mod flatc;
mod fortitude;
mod fsc;
mod fsharplint;
mod gersemi;
mod ghc;
mod gnu_diagnostics;
mod go_analysis;
mod gofumpt;
mod google_java_format;
mod gplint;
mod hadolint;
mod helm;
mod hlint;
mod jet;
mod jsonnet_lint;
mod jsonnetfmt;
mod julia_format;
mod julialint;
mod jvm_diagnostics;
pub mod jvm_unused_deps;
mod keep_sorted;
mod ktfmt;
mod kubeconform;
mod latexindent;
mod ldc;
mod luals;
mod lychee;
mod markdown;
mod mbake;
mod mix_format;
mod modfmt;
mod msvc_syntax;
mod nixfmt;
mod notebook_outputs;
mod nvcc_syntax;
mod ocaml_compile;
mod opa;
mod ormolu;
mod perlcritic;
mod perltidy;
mod phpcs;
mod phpstan;
mod pkl;
mod pkl_lsp;
mod pmd;
mod prettier;
mod psscriptanalyzer;
mod pydoclint;
mod qmlformat;
mod qmllint;
mod redocly;
mod regal;
mod remark;
mod roslyn;
mod rubocop;
mod ruff;
mod rust;
pub mod rust_unused_deps;
mod rustfmt;
pub mod sarif;
mod scalafix;
mod scalafmt;
mod selene;
mod shellcheck;
mod shfmt;
mod sorbet;
mod spotbugs;
mod sqlfluff;
mod staticcheck;
mod stylelint;
mod stylua;
mod swift_format;
mod swift_lint;
mod swiftc;
mod taplo;
mod terraform;
mod terraform_validate;
mod tflint;
mod thrift;
mod tinymist;
mod tombi;
mod topiary;
mod trivy_config;
mod trivy_image_config;
mod tsc;
mod ty;
mod typos;
mod typstyle;
mod vale;
mod weeder;
mod xml_check;
mod yamlfmt;
mod yamllint;
mod zanuda;
mod zig_ast_check;
mod zig_compile;
mod zig_fmt;
mod zizmor;

pub use actionlint::parse_actionlint;
pub use ansible_lint::parse_ansible_lint;
pub use avro::{avdl_imports, parse_avro};
pub use bicep::{
    bicep_build_compile_error, bicep_syntax_error, parse_bicep_format, parse_bicep_lint,
};
pub use biome::{parse_biome_format, parse_biome_lint};
pub use buf::{parse_buf_format, parse_buf_lint};
pub use buildifier::parse_buildifier;
pub use capnp::parse_capnp;
pub use cfn_lint::parse_cfn_lint;
pub use check_jsonschema::{CheckJsonschemaTarget, parse_check_jsonschema};
pub use checkmake::parse_checkmake;
pub use chktex::parse_chktex;
pub use clang_format::parse_clang_format;
pub use clang_syntax::parse_clang_syntax;
pub use clang_tidy::parse_clang_tidy;
pub use cmakelint::parse_cmakelint;
pub use container_structure_test::parse_container_structure_test;
pub use credo::parse_credo;
pub use csharpier::parse_csharpier;
pub use cue::{parse_cue, parse_cue_vet};
pub use dart_analyze::{DartAnalyzeView, parse_dart_analyze};
pub use dart_format::parse_dart_format;
pub use deadnix::parse_deadnix;
pub use detekt::parse_detekt;
pub use dialyzer::parse_dialyzer;
pub use djlint::{djlint_ran, parse_djlint, parse_djlint_format};
pub use docstrfmt::parse_docstrfmt;
pub use dscanner::parse_dscanner;
pub use elixirc::parse_elixirc;
pub use elvis::parse_elvis;
pub use erlc::parse_erlc;
pub use erlfmt::parse_erlfmt;
pub use eslint::{parse_eslint, parse_graphql_eslint};
pub use fantomas::parse_fantomas;
pub use flang::parse_flang;
pub use flatc::{FlatcReport, parse_flatc};
pub use fortitude::parse_fortitude;
pub use fsc::parse_fsc;
pub use fsharplint::parse_fsharplint;
pub use gersemi::parse_gersemi;
pub use ghc::parse_ghc;
pub use go_analysis::{parse_go_analysis, parse_gotype};
pub use gofumpt::parse_gofumpt;
pub use google_java_format::parse_google_java_format;
pub use gplint::parse_gplint;
pub use hadolint::parse_hadolint;
pub use helm::{RenderedFile, parse_helm_lint, parse_helm_template_error, split_rendered};
pub use hlint::parse_hlint;
pub use jet::parse_jet;
pub use jsonnet_lint::parse_jsonnet_lint;
pub use jsonnetfmt::parse_jsonnetfmt;
pub use julia_format::parse_julia_format;
pub use julialint::parse_julialint;
pub use jvm_diagnostics::parse_jvm_diagnostics;
pub use keep_sorted::{parse_keep_sorted, parse_keep_sorted_lint};
pub use ktfmt::parse_ktfmt;
pub use kubeconform::{KubeconformTarget, parse_kubeconform};
pub use latexindent::parse_latexindent;
pub use ldc::parse_ldc;
pub use luals::parse_luals;
pub use lychee::parse_lychee;
pub use markdown::parse_markdown_findings;
pub use mbake::parse_mbake;
pub use mix_format::parse_mix_format;
pub use modfmt::parse_modfmt;
pub use msvc_syntax::parse_msvc_syntax;
pub use nixfmt::parse_nixfmt;
pub use notebook_outputs::parse_notebook_outputs;
pub use nvcc_syntax::parse_nvcc_syntax;
pub use ocaml_compile::parse_ocaml_compile;
pub use opa::{parse_opa_check, parse_opa_fmt};
pub use ormolu::parse_ormolu;
pub use perlcritic::parse_perlcritic;
pub use perltidy::parse_perltidy;
pub use phpcs::parse_phpcs;
pub use phpstan::{keep_unused_public, parse_phpstan};
pub use pkl::{parse_pkl, parse_pkl_eval};
pub use pkl_lsp::parse_pkl_lsp;
pub use pmd::parse_pmd;
pub use prettier::{parse_prettier_check, parse_prettier_check_with_sources};
pub use psscriptanalyzer::{parse_psscriptanalyzer, parse_psscriptanalyzer_format};
pub use pydoclint::parse_pydoclint;
pub use qmlformat::parse_qmlformat;
pub use qmllint::{QmllintView, parse_qmllint, parse_qmllint_report};
pub use redocly::parse_redocly;
pub use regal::parse_regal;
pub use remark::parse_remark;
pub use roslyn::{UNUSED_REFERENCE_RULE, parse_csc, parse_roslyn, parse_unused_references};
pub use rubocop::parse_rubocop;
pub use ruff::{parse_ruff, parse_ruff_format};
pub use rust::{parse_clippy, parse_rustc};
pub use rustfmt::parse_rustfmt;
pub use scalafix::parse_scalafix;
pub use scalafmt::parse_scalafmt;
pub use selene::parse_selene;
pub use shellcheck::parse_shellcheck;
pub use shfmt::parse_shfmt;
pub use sorbet::parse_sorbet;
pub use spotbugs::parse_spotbugs;
pub use sqlfluff::parse_sqlfluff;
pub use staticcheck::parse_staticcheck;
pub use stylelint::parse_stylelint;
pub use stylua::parse_stylua;
pub use swift_format::parse_swift_format;
pub use swift_lint::parse_swift_lint;
pub use swiftc::parse_swiftc;
pub use taplo::{parse_taplo_format_check, parse_taplo_lint};
pub use terraform::parse_terraform;
pub use terraform_validate::{parse_terraform_init, parse_terraform_validate};
pub use tflint::parse_tflint;
pub use thrift::{ThriftReport, parse_thrift};
pub use tinymist::parse_tinymist;
pub use tombi::parse_tombi;
pub use topiary::parse_topiary;
pub use trivy_config::parse_trivy_config;
pub use trivy_image_config::parse_trivy_image_config;
pub use tsc::{parse_tsc, parse_tsc_format};
pub use ty::parse_ty;
pub use typos::parse_typos;
pub use typstyle::parse_typstyle;
pub use vale::parse_vale;
pub use weeder::parse_weeder;
pub use xml_check::parse_xml_check;
pub use yamlfmt::parse_yamlfmt;
pub use yamllint::parse_yamllint;
pub use zanuda::parse_zanuda;
pub use zig_ast_check::parse_zig_ast_check;
pub use zig_compile::parse_zig_compile;
pub use zig_fmt::parse_zig_fmt;
pub use zizmor::parse_zizmor;

use std::path::Path;

use crate::{ColumnEncoding, Finding, TextPosition, ToolSeverity};

/// A finding with the file it was reported for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileFinding {
    /// The reported file.
    pub file: String,
    /// The finding.
    pub finding: Finding,
}

/// A tool report that could not be parsed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ParseError {
    /// The report is not valid JSON.
    #[error("{tool} output is not the pinned JSON grammar: {detail}")]
    Json {
        /// The tool id.
        tool: &'static str,
        /// What went wrong.
        detail: String,
    },
    /// The report is outside the pinned grammar.
    #[error("{tool} output is outside the pinned grammar: {detail}")]
    Shape {
        /// The tool id.
        tool: &'static str,
        /// What went wrong.
        detail: String,
    },
    /// The analysis was incomplete.
    #[error("{tool} analysis was incomplete: {detail}")]
    Incomplete {
        /// The tool id.
        tool: &'static str,
        /// What went wrong.
        detail: String,
    },
    /// A file was not among the checked files.
    #[error("{tool} reported an unchecked file: {path}")]
    UnknownFile {
        /// The tool id.
        tool: &'static str,
        /// The unchecked path.
        path: String,
    },
    /// The vale config is unusable.
    #[error("vale needs a usable config: {detail}")]
    ValeConfig {
        /// What went wrong.
        detail: String,
    },
    /// The output is too large.
    #[error("{tool} output exceeds max size {limit} bytes (got {bytes})")]
    TooLarge {
        /// The tool id.
        tool: &'static str,
        /// The output size.
        bytes: usize,
        /// The size limit.
        limit: usize,
    },
}

impl ParseError {
    fn shape(tool: &'static str, detail: impl Into<String>) -> Self {
        Self::Shape {
            tool,
            detail: detail.into(),
        }
    }
}

/// Largest tool output accepted.
pub const MAX_OUTPUT_BYTES: usize = 8 * 1024 * 1024;

/// Check output size.
///
/// # Errors
///
/// Returns an error when the output exceeds the limit.
#[inline]
pub fn check_output_size(tool: &'static str, bytes: &[u8]) -> Result<(), ParseError> {
    if bytes.len() > MAX_OUTPUT_BYTES {
        return Err(ParseError::TooLarge {
            tool,
            bytes: bytes.len(),
            limit: MAX_OUTPUT_BYTES,
        });
    }
    Ok(())
}

pub(super) fn same_drive_path(a: &str, b: &str) -> bool {
    fn drive(path: &str) -> Option<(u8, &str)> {
        match path.as_bytes() {
            [letter, b':', ..] if letter.is_ascii_alphabetic() => path
                .get(2..)
                .map(|rest| (letter.to_ascii_uppercase(), rest)),
            _ => None,
        }
    }
    fn separator(byte: u8) -> u8 {
        if byte == b'\\' { b'/' } else { byte }
    }
    match (drive(a), drive(b)) {
        (Some((left, a_rest)), Some((right, b_rest))) => {
            left == right
                && a_rest.len() == b_rest.len()
                && a_rest
                    .bytes()
                    .zip(b_rest.bytes())
                    .all(|(x, y)| separator(x) == separator(y))
        }
        (None, None) => a == b,
        _ => false,
    }
}

fn known<'input>(
    tool: &'static str,
    files: &[&'input str],
    path: &str,
) -> Result<&'input str, ParseError> {
    files
        .iter()
        .find(|file| same_drive_path(file, path))
        .copied()
        .ok_or_else(|| ParseError::UnknownFile {
            tool,
            path: path.to_owned(),
        })
}

fn known_relative<'input>(
    tool: &'static str,
    files: &[&'input str],
    cwd: &Path,
    path: &str,
) -> Result<&'input str, ParseError> {
    use std::path::{Component, PathBuf};
    let wanted: PathBuf = Path::new(path)
        .components()
        .skip_while(|part| matches!(part, Component::CurDir))
        .collect();
    files
        .iter()
        .copied()
        .find(|file| {
            let file = Path::new(file);
            file == wanted || file.strip_prefix(cwd).is_ok_and(|rest| rest == wanted)
        })
        .ok_or_else(|| ParseError::UnknownFile {
            tool,
            path: path.to_owned(),
        })
}

fn known_spelled<'input>(
    tool: &'static str,
    files: &[&'input str],
    path: &str,
) -> Result<&'input str, ParseError> {
    let wanted = dx_path::posix(Path::new(path));
    files
        .iter()
        .copied()
        .find(|file| dx_path::posix(Path::new(file)) == wanted)
        .ok_or_else(|| ParseError::UnknownFile {
            tool,
            path: path.to_owned(),
        })
}

fn known_native<'input>(
    tool: &'static str,
    files: &[&'input str],
    path: &str,
) -> Result<&'input str, ParseError> {
    if cfg!(windows) {
        known_spelled(tool, files, path)
    } else {
        known(tool, files, path)
    }
}

fn known_lexical<'input>(
    tool: &'static str,
    files: &[&'input str],
    path: &str,
) -> Result<&'input str, ParseError> {
    use std::path::{Component, PathBuf};
    let mut clean = PathBuf::new();
    let mut valid = true;
    let plain = dx_path::without_verbatim_str(path);
    for part in Path::new(plain.as_ref()).components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => valid &= clean.pop(),
            other @ (Component::Prefix(_) | Component::RootDir | Component::Normal(_)) => {
                clean.push(other.as_os_str())
            }
        }
    }
    files
        .iter()
        .copied()
        .find(|file| valid && Path::new(file) == clean)
        .ok_or_else(|| ParseError::UnknownFile {
            tool,
            path: path.to_owned(),
        })
}

fn lines<'input>(tool: &'static str, raw: &'input [u8]) -> Result<Vec<&'input str>, ParseError> {
    Ok(as_text(tool, raw)?
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect())
}

fn located<'input>(
    tool: &'static str,
    line: &'input str,
    files: &[&'input str],
) -> Result<(&'input str, &'input str), ParseError> {
    if let Some(found) = prefixed(line, files) {
        return Ok(found);
    }
    if !line.contains(':') {
        return Err(missing(tool, "location", line));
    }
    let skip = if dx_path::drive_rooted(line) { 2 } else { 0 };
    let end = line
        .get(skip..)
        .and_then(|tail| tail.find(':'))
        .map_or(line.len(), |at| at + skip);
    Err(ParseError::UnknownFile {
        tool,
        path: line.get(..end).unwrap_or(line).to_owned(),
    })
}

fn prefixed<'input>(
    line: &'input str,
    files: &[&'input str],
) -> Option<(&'input str, &'input str)> {
    files
        .iter()
        .copied()
        .filter_map(|file| {
            let head = line.get(..file.len())?;
            let same = head == file
                || (cfg!(windows) && dx_path::posix_str(head) == dx_path::posix_str(file));
            if !same {
                return None;
            }
            line.get(file.len()..)?
                .strip_prefix(':')
                .map(|rest| (file, rest))
        })
        .max_by_key(|(file, _)| file.len())
}

fn row_col(text: &str, sep: char) -> Option<(u64, u64)> {
    let (row, col) = text.split_once(sep)?;
    Some((row.trim().parse().ok()?, col.trim().parse().ok()?))
}

fn path_row_col(text: &str) -> Option<(&str, u64, u64)> {
    let (rest, col) = text.rsplit_once(':')?;
    let (path, row) = rest.rsplit_once(':')?;
    if path.is_empty() {
        return None;
    }
    Some((path, row.trim().parse().ok()?, col.trim().parse().ok()?))
}

fn columned<'input>(
    tool: &'static str,
    line: &str,
    rest: &'input str,
) -> Result<(u64, u64, &'input str), ParseError> {
    let mut parts = rest.splitn(3, ':');
    let line_no = numbered(tool, "line", line, parts.next())?;
    let column = numbered(tool, "column", line, parts.next())?;
    let tail = parts
        .next()
        .ok_or_else(|| missing(tool, "message", line))?
        .trim();
    Ok((line_no, column, tail))
}

fn numbered(
    tool: &'static str,
    what: &str,
    line: &str,
    text: Option<&str>,
) -> Result<u64, ParseError> {
    text.ok_or_else(|| missing(tool, what, line))?
        .trim()
        .parse()
        .map_err(|error| ParseError::shape(tool, format!("malformed {what}: {line}: {error}")))
}

fn finding(
    tool: &'static str,
    file: &str,
    rule_id: String,
    message: String,
    severity: ToolSeverity,
    start: TextPosition,
    encoding: ColumnEncoding,
) -> FileFinding {
    FileFinding {
        file: file.to_owned(),
        finding: Finding {
            tool_id: tool.to_owned(),
            rule_id,
            message,
            severity,
            start,
            end: None,
            suggestions: Vec::new(),
            encoding,
            related: Vec::new(),
        },
    }
}

fn require_findings(
    tool: &'static str,
    findings: &[FileFinding],
    code: Option<i32>,
) -> Result<(), ParseError> {
    if findings.is_empty() && code != Some(0_i32) {
        return Err(ParseError::shape(
            tool,
            format!("exit {} with no diagnostics", code_name(code)),
        ));
    }
    Ok(())
}

fn point(line: u64, column: u64) -> (TextPosition, Option<TextPosition>) {
    (TextPosition { line, column }, None)
}

fn missing(tool: &'static str, what: &str, line: &str) -> ParseError {
    ParseError::shape(tool, format!("malformed {what}: {line}"))
}

fn code_name(code: Option<i32>) -> String {
    code.map_or_else(|| "signal".to_owned(), |code| code.to_string())
}

const DEV_NULL: &str = "/dev/null";

fn diff_paths(text: &str) -> Vec<String> {
    let mut paths: Vec<String> = Vec::new();
    let lines: Vec<&str> = text.lines().collect();
    let mut index = 0;
    while let Some(current) = lines.get(index).copied() {
        let old = current.strip_prefix("--- ");
        index += 1;
        if let Some((old_count, new_count)) = hunk_counts(current) {
            index = hunk_end(&lines, index, old_count, new_count);
            continue;
        }
        let Some(old) = old else {
            continue;
        };
        let new = lines.get(index).and_then(|next| next.strip_prefix("+++ "));
        if new.is_some() {
            index += 1;
        }
        let git = git_prefixed(Some(old), new);
        let path = match new {
            Some(new) => diff_path(new, git, false).or_else(|| diff_path(old, git, !git)),
            None => diff_path(old, git, !git),
        };
        if let Some(path) = path
            && !paths.contains(&path)
        {
            paths.push(path);
        }
    }
    paths
}

fn hunk_counts(line: &str) -> Option<(usize, usize)> {
    let rest = line.strip_prefix("@@ -")?;
    let (old, rest) = rest.split_once(" +")?;
    let new = rest.split_once(" @@").map_or(rest, |(new, _)| new);
    Some((range_count(old)?, range_count(new)?))
}

fn range_count(range: &str) -> Option<usize> {
    match range.split_once(',') {
        Some((_, count)) => count.parse().ok(),
        None => Some(1),
    }
}

fn hunk_end(lines: &[&str], mut index: usize, old_count: usize, new_count: usize) -> usize {
    let mut old_seen = 0;
    let mut new_seen = 0;
    while let Some(line) = lines.get(index)
        && (old_seen < old_count || new_seen < new_count)
    {
        match line.as_bytes().first() {
            Some(b' ') => {
                old_seen += 1;
                new_seen += 1;
            }
            Some(b'-') => old_seen += 1,
            Some(b'+') => new_seen += 1,
            Some(b'\\') => {}
            _ => break,
        }
        index += 1;
    }
    index
}
fn git_prefixed(old: Option<&str>, new: Option<&str>) -> bool {
    match (old, new) {
        (Some(old), Some(new)) if new == DEV_NULL => old.starts_with("a/"),
        (Some(old), Some(new)) if old == DEV_NULL => new.starts_with("b/"),
        (Some(old), Some(new)) => old.starts_with("a/") && new.starts_with("b/"),
        _ => false,
    }
}

fn diff_path(raw: &str, git: bool, orig: bool) -> Option<String> {
    let path = raw.split('\t').next().unwrap_or(raw).trim();
    let path = if git {
        path.strip_prefix("a/")
            .or_else(|| path.strip_prefix("b/"))
            .unwrap_or(path)
    } else {
        path
    };
    let path = if orig {
        path.strip_suffix(".orig").unwrap_or(path)
    } else {
        path
    };
    if path.is_empty() || path == DEV_NULL {
        return None;
    }
    Some(path.to_owned())
}

/// Which exit codes a diff tool may use.
#[derive(Debug, Clone, Copy)]
pub enum DiffExit {
    /// Exit zero.
    Zero,
    /// Any non-zero exit.
    NonZero,
    /// Exit zero or one.
    ZeroOrOne,
    /// Exit one.
    One,
}

impl DiffExit {
    fn allows(self, code: Option<i32>) -> bool {
        match self {
            Self::Zero => code == Some(0),
            Self::NonZero => code != Some(0),
            Self::ZeroOrOne => code == Some(0) || code == Some(1),
            Self::One => code == Some(1),
        }
    }
}

fn rubocop_offense(
    tool: &'static str,
    checked: &str,
    off: &serde_json::Value,
) -> Result<FileFinding, ParseError> {
    let line = off
        .get("location")
        .and_then(|l| l.get("line"))
        .and_then(serde_json::Value::as_u64)
        .ok_or_else(|| ParseError::Shape {
            tool,
            detail: "missing line".to_owned(),
        })?;
    let col = off
        .get("location")
        .and_then(|l| l.get("column"))
        .and_then(serde_json::Value::as_u64)
        .ok_or_else(|| ParseError::Shape {
            tool,
            detail: "missing column".to_owned(),
        })?;
    let message = off
        .get("message")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_owned();
    if message.is_empty() {
        return Err(ParseError::Shape {
            tool,
            detail: "missing message".to_owned(),
        });
    }
    let rule = off
        .get("cop_name")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_owned();
    let severity = match off.get("severity").and_then(|v| v.as_str()) {
        Some("error" | "fatal") => ToolSeverity::Error,
        Some("warning" | "convention" | "refactor") => ToolSeverity::Warning,
        Some("info") => ToolSeverity::Info,
        other => {
            return Err(ParseError::Shape {
                tool,
                detail: format!("unknown severity {other:?}"),
            });
        }
    };
    if line == 0 || col == 0 {
        return Err(ParseError::Shape {
            tool,
            detail: "positions must be nonzero".to_owned(),
        });
    }
    let (start, end) = point(line, col);
    Ok(FileFinding {
        file: checked.to_owned(),
        finding: Finding {
            tool_id: tool.to_owned(),
            rule_id: rule,
            message,
            severity,
            start,
            end,
            suggestions: Vec::new(),
            encoding: ColumnEncoding::Scalars,
            related: Vec::new(),
        },
    })
}

pub(super) fn rubocop_json(
    tool: &'static str,
    stdout: &[u8],
    stderr: &[u8],
    code: Option<i32>,
    files: &[&str],
    cwd: &Path,
) -> Result<Vec<FileFinding>, ParseError> {
    check_output_size(tool, stdout)?;
    check_output_size(tool, stderr)?;
    if let Some(crash) = rubocop_crash(stderr) {
        return Err(ParseError::Shape {
            tool,
            detail: format!("cop crashed: {crash}"),
        });
    }
    let stderr = String::from_utf8_lossy(stderr);
    let lines: Vec<String> = stderr
        .lines()
        .map(|line| mix_format::strip_ansi(line).trim().to_owned())
        .collect();
    if !matches!(code, Some(0_i32 | 1_i32)) {
        let first = lines
            .iter()
            .find(|line| !line.is_empty())
            .map_or("no stderr", String::as_str);
        return Err(ParseError::Shape {
            tool,
            detail: format!("exit {} : {first}", code_name(code)),
        });
    }
    let value: serde_json::Value =
        serde_json::from_slice(stdout).map_err(|err| ParseError::Json {
            tool,
            detail: err.to_string(),
        })?;
    let entries = value
        .get("files")
        .and_then(|v| v.as_array())
        .ok_or_else(|| ParseError::Shape {
            tool,
            detail: "missing files".to_owned(),
        })?;
    let mut findings = Vec::new();
    for entry in entries {
        let path = entry
            .get("path")
            .and_then(|v| v.as_str())
            .ok_or_else(|| ParseError::Shape {
                tool,
                detail: "missing path".to_owned(),
            })?;
        let checked = known_relative(tool, files, cwd, path)?;
        let offenses = entry
            .get("offenses")
            .and_then(|v| v.as_array())
            .ok_or_else(|| ParseError::Shape {
                tool,
                detail: "missing offenses".to_owned(),
            })?;
        for off in offenses {
            findings.push(rubocop_offense(tool, checked, off)?);
        }
    }
    if findings.is_empty() && code != Some(0_i32) {
        return Err(ParseError::Shape {
            tool,
            detail: format!("exit {} with no diagnostics", code_name(code)),
        });
    }
    Ok(findings)
}

/// Rubocop crash.
#[inline]
#[must_use]
pub fn rubocop_crash(stderr: &[u8]) -> Option<String> {
    let stderr = String::from_utf8_lossy(stderr);
    let lines: Vec<String> = stderr
        .lines()
        .map(|line| mix_format::strip_ansi(line).trim().to_owned())
        .collect();
    let inspecting = lines.iter().find(|line| {
        line.contains("An error occurred while ") && line.contains(" cop was inspecting ")
    });
    inspecting
        .or_else(|| lines.iter().find(|line| rubocop_error_summary(line)))
        .cloned()
}

fn rubocop_error_summary(line: &str) -> bool {
    let Some((count, rest)) = line.split_once(' ') else {
        return false;
    };
    !count.is_empty()
        && count.bytes().all(|b| b.is_ascii_digit())
        && matches!(rest, "error occurred:" | "errors occurred:")
}

fn diff_format(
    tool: &'static str,
    bytes: &[u8],
    code: Option<i32>,
    files: &[&str],
    exit: DiffExit,
) -> Result<Vec<FileFinding>, ParseError> {
    let text = as_text(tool, bytes)?;
    let paths = diff_paths(text);
    if paths.is_empty() {
        if code == Some(0_i32) {
            return Ok(Vec::new());
        }
        return Err(ParseError::Shape {
            tool,
            detail: format!("exit {} with no diff markers", code_name(code)),
        });
    }
    if !exit.allows(code) {
        return Err(ParseError::Shape {
            tool,
            detail: format!("exit {} with diff markers", code_name(code)),
        });
    }
    unformatted(tool, files, &paths)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Spelling<'input> {
    Exact,
    Below(&'input Path),
}

pub(super) fn listed_paths(
    tool: &'static str,
    bytes: &[u8],
    code: Option<i32>,
    files: &[&str],
    noise: &[&str],
    spelling: Spelling<'_>,
) -> Result<Vec<FileFinding>, ParseError> {
    let text = as_text(tool, bytes)?;
    let mut paths: Vec<&str> = Vec::new();
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || noise.contains(&trimmed) {
            continue;
        }
        let path = trimmed.strip_prefix("./").unwrap_or(trimmed);
        if !paths.contains(&path) {
            paths.push(path);
        }
    }
    if paths.is_empty() {
        if code == Some(0_i32) {
            return Ok(Vec::new());
        }
        return Err(ParseError::Shape {
            tool,
            detail: format!("exit {} with no paths", code_name(code)),
        });
    }
    let mut findings = Vec::with_capacity(paths.len());
    for path in paths {
        let checked = match spelling {
            Spelling::Exact => known(tool, files, path)?,
            Spelling::Below(cwd) => known_relative(tool, files, cwd, path)?,
        };
        findings.push(unformatted_at(tool, checked, 1, 1, ColumnEncoding::Scalars));
    }
    Ok(findings)
}

pub(super) fn rewrite_format(
    tool: &'static str,
    stdout: &[u8],
    code: Option<i32>,
    input: &[u8],
    file: &str,
    encoding: ColumnEncoding,
) -> Result<Vec<FileFinding>, ParseError> {
    as_text(tool, stdout)?;
    if code != Some(0_i32) {
        return Err(ParseError::Shape {
            tool,
            detail: format!("exit {} (want 0)", code_name(code)),
        });
    }
    if stdout.is_empty() && !input.is_empty() {
        return Err(ParseError::shape(tool, "no output for a non-empty file"));
    }
    if stdout == input {
        return Ok(Vec::new());
    }
    Ok(vec![unformatted_at(tool, file, 1, 1, encoding)])
}

fn as_text<'input>(tool: &'static str, bytes: &'input [u8]) -> Result<&'input str, ParseError> {
    check_output_size(tool, bytes)?;
    std::str::from_utf8(bytes).map_err(|err| ParseError::Shape {
        tool,
        detail: err.to_string(),
    })
}

fn unformatted(
    tool: &'static str,
    files: &[&str],
    paths: &[String],
) -> Result<Vec<FileFinding>, ParseError> {
    paths
        .iter()
        .map(|path| {
            Ok(unformatted_at(
                tool,
                known_native(tool, files, path)?,
                1,
                1,
                ColumnEncoding::Scalars,
            ))
        })
        .collect()
}

pub(super) fn unformatted_at(
    tool: &'static str,
    file: &str,
    line: u64,
    column: u64,
    encoding: ColumnEncoding,
) -> FileFinding {
    finding(
        tool,
        file,
        String::new(),
        "file is not formatted".to_owned(),
        ToolSeverity::Warning,
        TextPosition { line, column },
        encoding,
    )
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::{
        FileFinding, MAX_OUTPUT_BYTES, ParseError, Spelling, check_output_size, code_name,
        columned, finding, known, known_native, known_relative, lines, located, missing, numbered,
        path_row_col, prefixed, require_findings, row_col,
    };
    use crate::{ColumnEncoding, Finding, TextPosition, ToolSeverity};

    #[test]
    fn lines_drops_blank_lines_and_trims_the_rest() {
        assert_eq!(
            lines("tsc", b"  a.rs:1:1: x  \n\n\t\n b.rs:2:2: y\n").expect("read"),
            vec!["a.rs:1:1: x", "b.rs:2:2: y"]
        );
        let actual = lines("tsc", b"\n \n").expect("read");
        assert!(actual.is_empty(), "{actual:?}");
        assert!(matches!(
            lines("tsc", &[0xff]),
            Err(ParseError::Shape { tool: "tsc", .. })
        ));
        let big = vec![b'x'; MAX_OUTPUT_BYTES + 1];
        assert!(matches!(
            lines("tsc", &big),
            Err(ParseError::TooLarge { tool: "tsc", .. })
        ));
    }

    #[test]
    fn a_path_in_host_slashes_names_its_checked_file() {
        let files = ["src/a.js"];
        assert_eq!(known_native("biome", &files, "src/a.js"), Ok("src/a.js"));
        assert_eq!(
            known_native("biome", &files, "src\\a.js").is_ok(),
            cfg!(windows)
        );
        assert!(known_native("biome", &files, "src/b.js").err().is_some());
    }

    #[test]
    fn a_drive_letter_matches_in_either_case() {
        let files = ["D:/w/a.dart"];
        assert_eq!(known("dart", &files, "d:/w/a.dart"), Ok("D:/w/a.dart"));
        assert!(known("dart", &files, "d:/w/b.dart").err().is_some());
        assert!(known("dart", &["/w/a.dart"], "/W/a.dart").err().is_some());
        assert_eq!(
            known("dart", &[r"D:\w\a.dart"], "d:/w/a.dart"),
            Ok(r"D:\w\a.dart")
        );
        assert!(known("dart", &["/w/a"], "/w\\a").err().is_some());
    }

    #[test]
    fn shape_builds_the_shape_variant() {
        assert_eq!(
            ParseError::shape("t", "d"),
            ParseError::Shape {
                tool: "t",
                detail: "d".to_owned()
            }
        );
    }

    #[test]
    fn row_col_reads_exactly_two_numbers() {
        assert_eq!(row_col("3:7", ':'), Some((3, 7)));
        assert_eq!(row_col(" 3 , 7 ", ','), Some((3, 7)));
        assert_eq!(row_col("3", ':'), None);
        assert_eq!(row_col("a:7", ':'), None);
        assert_eq!(row_col("3:7:", ':'), None);
    }

    #[test]
    fn path_row_col_needs_a_path_line_and_column() {
        assert_eq!(path_row_col("src/a.ex:3:7"), Some(("src/a.ex", 3, 7)));
        assert_eq!(path_row_col(":3:7"), None);
        assert_eq!(path_row_col("src/a.ex:3"), None);
        assert_eq!(path_row_col("src/a.ex"), None);
        assert_eq!(path_row_col(r"C:\a.x:3:7"), Some((r"C:\a.x", 3, 7)));
    }

    #[test]
    fn prefixed_picks_the_longest_checked_file() {
        let files = ["/s/a", "/s/a.b"];
        assert_eq!(prefixed("/s/a.b:1: x", &files), Some(("/s/a.b", "1: x")));
        assert_eq!(prefixed("/s/a:1: x", &files), Some(("/s/a", "1: x")));
        assert_eq!(prefixed("/s/a.bc", &files), None);
        assert_eq!(prefixed("/s/z:1: x", &files), None);
    }

    #[test]
    fn prefixed_reads_backslashes_only_on_windows() {
        let files = ["m/a.py"];
        let found = prefixed(r"m\a.py:1: x", &files);
        if cfg!(windows) {
            assert_eq!(found, Some(("m/a.py", "1: x")));
        } else {
            assert_eq!(found, None);
        }
    }

    #[test]
    fn known_relative_drops_a_leading_current_directory() {
        let cwd = Path::new("/s");
        let files = ["/s/lib/g.cue", "m/a.cue"];
        assert_eq!(
            known_relative("cue", &files, cwd, "./lib/g.cue").expect("known"),
            "/s/lib/g.cue"
        );
        assert_eq!(
            known_relative("cue", &files, cwd, "./m/a.cue").expect("known"),
            "m/a.cue"
        );
        assert!(
            known_relative("cue", &files, cwd, "./lib/h.cue")
                .err()
                .is_some()
        );
    }

    #[test]
    fn located_splits_the_path_and_holds_it_to_the_run() {
        let files = ["/s/a.rs"];
        assert_eq!(
            located("tsc", "/s/a.rs:1:2: x", &files).expect("located"),
            ("/s/a.rs", "1:2: x")
        );
        assert!(matches!(
            located("tsc", "/s/b.rs:1:2: x", &files),
            Err(ParseError::UnknownFile { path, .. }) if path == "/s/b.rs"
        ));
        assert!(
            located("tsc", "no-colon-here", &files)
                .expect_err("no location")
                .to_string()
                .contains("malformed location: no-colon-here")
        );
    }

    #[test]
    fn known_lexical_matches_a_verbatim_spelling_of_a_checked_file() {
        let files = [r"C:\a\b.rs", r"\\h\s\c.rs", "/s/a.rs"];
        for (path, want) in [
            (r"\\?\C:\a\b.rs", r"C:\a\b.rs"),
            (r"\\?\UNC\h\s\c.rs", r"\\h\s\c.rs"),
            ("/s/a.rs", "/s/a.rs"),
        ] {
            assert_eq!(super::known_lexical("t", &files, path), Ok(want), "{path}");
        }
    }

    #[test]
    fn located_reads_colon_in_unix_path() {
        assert_eq!(
            located("tsc", "a:b.sh:1:2: x", &["a:b.sh"]).expect("located"),
            ("a:b.sh", "1:2: x")
        );
    }

    #[test]
    fn located_matches_drive_rooted_paths() {
        let files = [r"C:\a", r"C:\a:b"];
        assert_eq!(
            located("tsc", r"C:\a:b:1:2: x", &files).expect("located"),
            (r"C:\a:b", "1:2: x")
        );
        assert_eq!(
            located("tsc", r"C:\a:1:2: x", &files).expect("located"),
            (r"C:\a", "1:2: x")
        );
        assert!(matches!(
            located("tsc", r"C:\x\b.sh:1:1: m", &files),
            Err(ParseError::UnknownFile { path, .. }) if path == r"C:\x\b.sh"
        ));
        assert!(
            located("tsc", "no-colon-here", &files)
                .expect_err("no location")
                .to_string()
                .contains("malformed location")
        );
    }

    #[test]
    fn columned_splits_the_line_the_column_and_the_tail() {
        assert_eq!(
            columned(
                "tsc",
                "/s/a.rs:3:4: tail: with colons",
                "3:4: tail: with colons"
            )
            .expect("columned"),
            (3, 4, "tail: with colons")
        );
        assert_eq!(
            columned("tsc", "/s/a.rs: 3 :4:x", " 3 :4:x").expect("columned"),
            (3, 4, "x")
        );
        for (rest, field) in [
            ("x:4:tail", "line"),
            ("3:x:tail", "column"),
            ("3:4", "message"),
        ] {
            assert!(
                columned("tsc", "/s/a.rs:3:4:t", rest)
                    .expect_err("malformed")
                    .to_string()
                    .contains(&format!("malformed {field}")),
                "{rest} must fail as a missing {field}"
            );
        }
    }

    #[test]
    fn numbered_names_the_field_it_could_not_read() {
        assert_eq!(
            numbered("tsc", "line", "l", Some(" 12 ")).expect("read"),
            12
        );
        assert_eq!(
            numbered("tsc", "line", "l", Some(""))
                .expect_err("empty")
                .to_string(),
            ParseError::shape(
                "tsc",
                "malformed line: l: cannot parse integer from empty string"
            )
            .to_string()
        );
        assert_eq!(
            numbered("tsc", "line", "l", None)
                .expect_err("absent")
                .to_string(),
            missing("tsc", "line", "l").to_string()
        );
        assert_eq!(
            numbered("tsc", "line", "l", Some("x"))
                .expect_err("text")
                .to_string(),
            ParseError::shape("tsc", "malformed line: l: invalid digit found in string")
                .to_string()
        );
    }

    #[test]
    fn finding_carries_the_tool_the_position_and_nothing_else() {
        let found = finding(
            "tsc",
            "/s/a.rs",
            "R1".to_owned(),
            "msg".to_owned(),
            ToolSeverity::Error,
            TextPosition { line: 3, column: 4 },
            ColumnEncoding::Scalars,
        );
        assert_eq!(found.file, "/s/a.rs");
        assert_eq!(
            found.finding,
            Finding {
                tool_id: "tsc".to_owned(),
                rule_id: "R1".to_owned(),
                message: "msg".to_owned(),
                severity: ToolSeverity::Error,
                start: TextPosition { line: 3, column: 4 },
                end: None,
                suggestions: Vec::new(),
                encoding: ColumnEncoding::Scalars,
                related: Vec::new(),
            }
        );
    }

    #[test]
    fn require_findings_rejects_only_a_silent_non_zero_exit() {
        assert!(require_findings("tsc", &[], Some(0_i32)).ok().is_some());
        assert!(require_findings("tsc", &[], None).err().is_some());
        assert!(require_findings("tsc", &[], Some(1_i32)).err().is_some());
        let one: Vec<FileFinding> = vec![finding(
            "tsc",
            "/s/a.rs",
            String::new(),
            "m".to_owned(),
            ToolSeverity::Warning,
            TextPosition { line: 1, column: 1 },
            ColumnEncoding::Scalars,
        )];
        assert!(require_findings("tsc", &one, Some(1_i32)).ok().is_some());
        assert!(
            require_findings("tsc", &[], Some(2_i32))
                .expect_err("silent exit")
                .to_string()
                .contains("exit 2 with no diagnostics")
        );
    }

    #[test]
    fn error_display_is_stable() {
        assert!(
            ParseError::Json {
                tool: "vale",
                detail: "x".to_owned()
            }
            .to_string()
            .contains("vale")
        );
        assert!(
            ParseError::UnknownFile {
                tool: "taplo",
                path: "/s/x".to_owned()
            }
            .to_string()
            .contains("/s/x")
        );
        assert!(
            ParseError::ValeConfig {
                detail: "E100".to_owned()
            }
            .to_string()
            .contains("E100")
        );
        assert!(
            ParseError::TooLarge {
                tool: "sarif",
                bytes: MAX_OUTPUT_BYTES + 1,
                limit: MAX_OUTPUT_BYTES,
            }
            .to_string()
            .contains("max size")
        );
    }

    #[test]
    fn every_sarif_consumer_rejects_a_failed_invocation() {
        let failed = br#"{"version":"2.1.0","runs":[{"tool":{"driver":{"name":"t"}},"results":[],"invocations":[{"executionSuccessful":false,"toolConfigurationNotifications":[{"level":"error","message":{"text":"missing class"}}]}]}]}"#;
        let files = ["/s/a.java"];
        let results = [
            super::pmd::parse_pmd(failed, Some(0_i32), &files),
            super::spotbugs::parse_spotbugs(failed, Some(0_i32), &files),
            super::roslyn::parse_roslyn(failed, Some(0_i32), &files),
        ];
        for result in results {
            let err = result.expect_err("incomplete");
            assert!(matches!(err, ParseError::Incomplete { .. }), "{err}");
            assert!(err.to_string().contains("missing class"), "{err}");
        }
    }

    #[test]
    fn output_size_guard_rejects_oversized() {
        assert!(check_output_size("tsc", b"ok").ok().is_some());
        assert!(
            check_output_size("tsc", &vec![b'x'; MAX_OUTPUT_BYTES])
                .ok()
                .is_some()
        );
        let big = vec![b'x'; MAX_OUTPUT_BYTES + 1];
        assert_eq!(
            check_output_size("tsc", &big),
            Err(ParseError::TooLarge {
                tool: "tsc",
                bytes: big.len(),
                limit: MAX_OUTPUT_BYTES,
            })
        );
        assert!(
            super::sarif::parse_sarif(
                "sarif-test",
                &big,
                Some(1_i32),
                &["/s/a.java"],
                ColumnEncoding::Utf16
            )
            .err()
            .is_some()
        );
    }

    #[test]
    fn diff_headers_resolve_every_real_producer_shape() {
        assert_eq!(
            super::diff_paths("--- a/x.go\n+++ b/x.go\n@@ -1 +1 @@\n-a\n+b\n"),
            ["x.go"]
        );
        assert_eq!(
            super::diff_paths(
                "diff x.go.orig x.go\n--- x.go.orig\n+++ x.go\n@@ -1 +1 @@\n-a\n+b\n"
            ),
            ["x.go"]
        );
        assert_eq!(
            super::diff_paths(
                "diff -u x.proto.orig x.proto\n--- x.proto.orig\t2024-01-02 03:04:05.0 +0000\n+++ x.proto\t2024-01-02 03:04:06.0 +0000\n@@ -1 +1 @@\n-a\n+b\n"
            ),
            ["x.proto"]
        );
        assert_eq!(
            super::diff_paths(
                "--- a/q.sql\n+++ b/q.sql\n@@ -1,2 +1,2 @@\n CREATE TABLE t (id int);\n--- drop the old table\n+-- drop the unused table\n"
            ),
            ["q.sql"]
        );
        assert_eq!(
            super::diff_paths(
                "--- a/k.go\n+++ b/k.go\n@@ -5,5 +5,5 @@ import \"fmt\"\n func main() {\n \tfmt.Println(\"a\")\n \tfmt.Println(\"b\")\n--- keep\n+--- other\n }\n"
            ),
            ["k.go"]
        );
        assert_eq!(
            super::diff_paths(
                "--- a/x.go.orig\n+++ x.go\n@@ -1 +1 @@\n-a\n+b\n--- a/y.go.orig\n+++ y.go\n@@ -1 +1 @@\n-c\n+d\n"
            ),
            ["x.go", "y.go"]
        );
        assert_eq!(
            super::diff_paths(
                "--- a/x.go\n+++ b/x.go\n@@ -1,2 +1,2 @@\n-a\n\n+b\n--- a/y.go\n+++ b/y.go\n@@ -1 +1 @@\n-c\n+d\n"
            ),
            ["x.go", "y.go"]
        );
        assert_eq!(
            super::diff_paths("--- a/gone.go\n+++ /dev/null\n@@ -1 +0,0 @@\n-a\n"),
            ["gone.go"]
        );
        assert_eq!(
            super::diff_paths("--- gone.go.orig\n+++ /dev/null\n@@ -1 +0,0 @@\n-a\n"),
            ["gone.go"]
        );
        assert_eq!(
            super::diff_paths("--- /dev/null\n+++ b/new.go\n@@ -0,0 +1 @@\n+a\n"),
            ["new.go"]
        );
        let actual = super::diff_paths("--- .orig\n@@ -1 +1 @@\n-a\n+b\n");
        assert!(actual.is_empty(), "{actual:?}");
        assert_eq!(
            super::diff_paths("--- a/.orig\n+++ b/.orig\n@@ -1 +1 @@\n-a\n+b\n"),
            [".orig"]
        );
    }

    #[test]
    fn diff_headers_keep_a_file_whose_own_name_ends_in_orig() {
        assert_eq!(
            super::diff_paths("--- a/patch.orig\n+++ b/patch.orig\n@@ -1 +1 @@\n-a\n+b\n"),
            ["patch.orig"]
        );
        assert_eq!(
            super::diff_paths("--- a/patch.orig\n+++ /dev/null\n@@ -1 +0,0 @@\n-a\n"),
            ["patch.orig"]
        );
        assert_eq!(
            super::diff_paths(
                "diff patch.orig.orig patch.orig\n--- patch.orig.orig\n+++ patch.orig\n@@ -1 +1 @@\n-a\n+b\n"
            ),
            ["patch.orig"]
        );
        assert_eq!(
            super::diff_paths("--- patch.orig.orig\n+++ /dev/null\n@@ -1 +0,0 @@\n-a\n"),
            ["patch.orig"]
        );
        assert_eq!(
            super::diff_paths("--- run.sh.orig\n+++ run.sh\n@@ -1 +1 @@\n-a\n+b\n"),
            ["run.sh"]
        );
    }

    #[test]
    fn diff_headers_keep_a_real_a_directory_that_is_not_a_git_prefix() {
        assert_eq!(
            super::diff_paths(
                "diff a/x.go.orig a/x.go\n--- a/x.go.orig\n+++ a/x.go\n@@ -1 +1 @@\n-a\n+b\n"
            ),
            ["a/x.go"]
        );
        assert_eq!(
            super::diff_paths("--- a/x.go\n@@ -1 +1 @@\n-a\n+b\n"),
            ["a/x.go"]
        );
        assert_eq!(
            super::diff_paths("--- a/x.go.orig\n+++ a/x.go\n@@ -1 +1 @@\n-a\n+b\n"),
            ["a/x.go"]
        );
        assert_eq!(
            super::diff_paths("--- b/x.go.orig\n+++ b/x.go\n@@ -1 +1 @@\n-a\n+b\n"),
            ["b/x.go"]
        );
        assert_eq!(
            super::diff_paths("--- a/a/x.go\n+++ b/a/x.go\n@@ -1 +1 @@\n-a\n+b\n"),
            ["a/x.go"]
        );
    }

    #[test]
    fn diff_format_rejects_a_header_naming_a_file_the_run_never_gave() {
        let diff = b"--- a/x.go.orig\n+++ a/x.go\n@@ -1 +1 @@\n-a\n+b\n";
        let err = super::diff_format("t", diff, Some(0_i32), &["x.go"], super::DiffExit::Zero)
            .expect_err("a/x.go was never checked");
        assert!(matches!(err, ParseError::UnknownFile { path, .. } if path == "a/x.go"));
        let findings =
            super::diff_format("t", diff, Some(0_i32), &["a/x.go"], super::DiffExit::Zero)
                .expect("parsed");
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].file, "a/x.go");
    }

    #[cfg(windows)]
    #[test]
    fn diff_format_matches_a_checked_file_spelled_with_backslashes() {
        let diff = b"--- D:/w/x.go.orig\n+++ D:/w/x.go\n@@ -1 +1 @@\n-a\n+b\n";
        let findings =
            super::diff_format("t", diff, Some(1), &["D:\\w\\x.go"], super::DiffExit::One)
                .expect("parsed");
        assert_eq!(findings[0].file, "D:\\w\\x.go");
    }

    #[test]
    fn diff_format_reports_each_named_file_once() {
        let diff = b"--- a/x.go.orig\n+++ x.go\n@@ -1 +1 @@\n-a\n+b\n";
        let findings = super::diff_format("t", diff, Some(0_i32), &["x.go"], super::DiffExit::Zero)
            .expect("parsed");
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].file, "x.go");
        assert_eq!(findings[0].finding.message, "file is not formatted");
    }

    #[test]
    fn diff_format_holds_each_tool_to_its_own_exit_code() {
        let diff = b"--- a/x.go.orig\n+++ x.go\n@@ -1 +1 @@\n-a\n+b\n";
        for (exit, code, ok) in [
            (super::DiffExit::Zero, Some(0_i32), true),
            (super::DiffExit::Zero, Some(1_i32), false),
            (super::DiffExit::NonZero, Some(1_i32), true),
            (super::DiffExit::NonZero, Some(0_i32), false),
            (super::DiffExit::ZeroOrOne, Some(0_i32), true),
            (super::DiffExit::ZeroOrOne, Some(1_i32), true),
            (super::DiffExit::ZeroOrOne, Some(3_i32), false),
            (super::DiffExit::One, Some(1_i32), true),
            (super::DiffExit::One, Some(0_i32), false),
            (super::DiffExit::One, Some(2_i32), false),
        ] {
            let name = format!("{exit:?}");
            let got = super::diff_format("t", diff, code, &["x.go"], exit).is_ok();
            assert_eq!(got, ok, "{name} at {code:?}");
        }
        for exit in [
            super::DiffExit::Zero,
            super::DiffExit::NonZero,
            super::DiffExit::ZeroOrOne,
            super::DiffExit::One,
        ] {
            let actual = super::diff_format("t", b"", Some(0_i32), &["x.go"], exit).expect("clean");
            assert!(actual.is_empty(), "{actual:?}");
        }
    }

    #[test]
    fn listed_paths_reports_each_listed_file_once() {
        let listed = b"\n  x.go  \n./x.go\n\nx.go\n";
        let findings =
            super::listed_paths("t", listed, Some(1_i32), &["x.go"], &[], Spelling::Exact)
                .expect("parsed");
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].file, "x.go");
        assert_eq!(findings[0].finding.message, "file is not formatted");
        assert_eq!(
            findings[0].finding.start,
            TextPosition { line: 1, column: 1 }
        );
        assert!(matches!(
            super::listed_paths("t", b"y.go\n", Some(1_i32), &["x.go"], &[], Spelling::Exact),
            Err(ParseError::UnknownFile { path, .. }) if path == "y.go"
        ));
    }

    #[test]
    fn listed_paths_skips_lines_that_name_no_file() {
        let listed = b"HEADER: none\nx.go\n";
        let findings = super::listed_paths(
            "t",
            listed,
            Some(1_i32),
            &["x.go"],
            &["HEADER: none"],
            Spelling::Exact,
        )
        .expect("parsed");
        assert_eq!(findings.len(), 1);
        let actual = super::listed_paths(
            "t",
            b"HEADER: none\n",
            Some(0_i32),
            &["x.go"],
            &["HEADER: none"],
            Spelling::Exact,
        )
        .expect("clean");
        assert!(actual.is_empty(), "{actual:?}");
    }

    #[test]
    fn listed_paths_gates_an_empty_list_on_the_exit_code() {
        for code in [Some(3_i32), None] {
            let err = super::listed_paths("t", b"", code, &["x.go"], &[], Spelling::Exact)
                .expect_err("a listed tool that named nothing");
            assert_eq!(
                err.to_string(),
                format!(
                    "t output is outside the pinned grammar: exit {} with no paths",
                    code_name(code)
                )
            );
        }
        assert!(matches!(
            super::listed_paths("t", &[0xff], Some(1_i32), &["x.go"], &[], Spelling::Exact),
            Err(ParseError::Shape { .. })
        ));
    }

    #[test]
    fn listed_paths_reads_a_path_spelled_below_the_working_directory() {
        let cwd = Path::new("/w");
        let files = ["/w/sub/x.tf"];
        let findings = super::listed_paths(
            "t",
            b"sub/x.tf\n",
            Some(3_i32),
            &files,
            &[],
            Spelling::Below(cwd),
        )
        .expect("parsed");
        assert_eq!(findings[0].file, "/w/sub/x.tf");
        assert!(matches!(
            super::listed_paths(
                "t",
                b"sub/x.tf\n",
                Some(3_i32),
                &files,
                &[],
                Spelling::Exact
            ),
            Err(ParseError::UnknownFile { .. })
        ));
        assert!(matches!(
            super::listed_paths(
                "t",
                b"../w/sub/x.tf\n",
                Some(3_i32),
                &files,
                &[],
                Spelling::Below(cwd)
            ),
            Err(ParseError::UnknownFile { .. })
        ));
    }

    fn below(state: &mut u64, bound: usize) -> usize {
        let bound = u64::try_from(bound).expect("bound fits in u64");
        usize::try_from(xorshift(state) % bound).expect("value below a usize bound")
    }

    fn xorshift(state: &mut u64) -> u64 {
        let mut x = *state;
        x ^= x << 13_u32;
        x ^= x >> 7_u32;
        x ^= x << 17_u32;
        *state = x;
        x
    }

    const FUZZ_FILES: &[&str] = &[
        "/s/a.ts",
        "/s/a.java",
        "/s/a.js",
        "/s/a.bzl",
        "/s/x.toml",
        "/s/x.rs",
        "/s/a.py",
        "/s/x.proto",
        "/s/Hello.java",
        "/s/dirty.toml",
        "/s/a.c",
        "/s/a.cc",
        "/s/a.h",
        "/s/a.cs",
        "/s/a.fs",
        "/s/a.go",
        "/s/a.scala",
        "/s/a.kt",
        "/s/a.kts",
        "/s/a.rb",
        "/s/a.ex",
        "/s/a.exs",
        "/s/a.sh",
        "/s/a.ps1",
        "/s/a.qml",
        "/s/a.yaml",
        "/s/a.yml",
        "/s/a.tf",
        "/s/a.cue",
        "/s/a.libsonnet",
        "/s/a.pkl",
        "/s/a.css",
        "/s/a.html",
        "/s/a.txt",
        "/s/a.pp",
        "/s/a.mdx",
        "/s/a.fbs",
    ];

    const FUZZ_SEEDS: &[&[u8]] = &[
        b"",
        b"{}\n",
        b"[]\n",
        b"null\n",
        b"not json",
        b"/s/a.ts(1,1): error TS1234: msg\n",
        br#"{"version":"2.1.0","runs":[]}"#,
        br#"{"version":"2.1.0","runs":[{"tool":{"driver":{"name":"T"}},"results":[{"ruleId":"r","level":"error","message":{"text":"m"},"locations":[{"physicalLocation":{"artifactLocation":{"uri":"/s/a.java"},"region":{"startLine":1,"startColumn":1}}}]}]}]}"#,
        br#"[{"filePath":"/s/a.js","messages":[{"ruleId":"x","severity":2,"message":"m","line":1,"column":1}]}]"#,
        br#"{"success":false,"files":[{"filename":"/s/a.bzl","formatted":false,"valid":true,"warnings":[]}]}"#,
        br#"{"path":"/s/x.proto","start_line":1,"start_column":1,"type":"T","message":"m"}"#,
        br#"{"diagnostics":[{"severity":"error","message":"m","category":"c","location":{"path":"/s/a.js","start":{"line":1,"column":1},"end":{"line":1,"column":2}}}],"command":"lint"}"#,
        br#"{"files":[{"path":"/s/a.fs","status":"needs-formatting"}]}"#,
        br#"[{"type":"error","symbol":"s","message":"m","message-id":"E1","line":1,"column":0,"path":"/s/a.py"}]"#,
        br#"{"files":[{"path":"/s/a.rb","offenses":[{"message":"m","severity":"convention","cop_name":"c","location":{"line":1,"column":1}}]}]}"#,
        br#"[{"code":"S1000","severity":"warning","location":{"file":"/s/a.go","line":1,"column":1},"message":"m"}]"#,
        br#"[{"source":"/s/a.css","warnings":[{"line":1,"column":2,"rule":"r","text":"m","severity":"error"}]}]"#,
        br#"[{"file":"/s/a.mdx","formatted":false}]"#,
        b"/s/a.mdx:5:1: Expected a closing tag\n",
        br#"{"diagnostics":[{"file":"/s/a.qml","line":1,"message":"m"}]}"#,
        br#"{"path":"/s/a.scala","line":1,"column":1,"rule":"r","message":"m","severity":"error"}"#,
        b"path:1:1: E100 message\n",
        b"\nerror:\n  /s/a.fbs:1: 19: error: msg\n\n",
        b"\nerror:\n  /s/a.fbs(1, 19): error: msg\n",
        b"/s/o/a_generated.h: \\\n /s/a.fbs\n",
        b"error: bad\n  \xe2\x94\x8c\xe2\x94\x80 /s/x.toml:1:5\n",
        b"Diff in /s/x.rs:1:\n-fn  main(){}\n+fn main() {}\n",
        b"--- a/x.py\n+++ b/x.py\n@@ -1 +1 @@\n-a\n+b\n",
        b"--- /dev/null\n+++ b/x.py\n@@ -0,0 +1 @@\n+a\n",
        b"/s/a.c:4:3: warning: msg [readability-else-after-return]\n",
        b"/s/a.c:4:3: note: msg\n",
        b"/s/a.go:10:5: unchecked error\n",
        b"/s/a.bzl:3: out of order\n",
        b"/s/a.py:1:1: E501 line too long\n",
        b"/s/a.py:1:1: C901 too complex\n",
        b"/s/a.yaml:3:1: msg here\n",
        b"/s/a.sh:1:1: msg here\n",
        b"/s/a.ps1:1:1: [Rule.Name] msg\n",
        b"/s/a.py\n    4: DOC101: msg\n",
        b"/s/a.py\n",
        b"/s/Hello.java:3: error: [DeadException] msg\n1 error\n",
        b"/s/a.c\n",
        b"./a.cs\n",
        b"<results version=\"2\"><errors><error id=\"a\" severity=\"error\" msg=\"m\"><location file=\"/s/a.c\" line=\"1\"/></error></errors></results>",
        b"<results version=\"2\"></results>",
        b"{\n",
        b"\xff\xfe\x00",
    ];

    type FuzzFn = fn(&[u8], Option<i32>, &[&str]) -> Result<Vec<FileFinding>, ParseError>;

    fn fuzz_biome_lint(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        super::biome::parse_biome_lint(input, code, files)
    }

    fn fuzz_biome_format(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        super::biome::parse_biome_format(input, code, files)
    }

    fn fuzz_buf_lint(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        super::buf::parse_buf_lint(input, code, files, &[])
    }

    fn fuzz_buf_format(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        super::buf::parse_buf_format(
            input,
            b"",
            code,
            input,
            files.first().copied().unwrap_or("x.proto"),
        )
    }

    fn fuzz_clang_format(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        super::clang_format::parse_clang_format(input, code, files)
    }

    fn fuzz_clang_syntax(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        super::clang_syntax::parse_clang_syntax(input, code, files)
    }

    fn fuzz_clang_tidy(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        super::clang_tidy::parse_clang_tidy(input, code, files)
    }

    fn fuzz_csharpier(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        super::csharpier::parse_csharpier(input, code, files)
    }

    fn fuzz_cue(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        super::cue::parse_cue(input, input, code, files, Path::new("/"))
    }

    fn fuzz_djlint(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        super::djlint::parse_djlint(input, code, files)
    }

    fn fuzz_djlint_format(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        super::djlint::parse_djlint_format(input, code, files)
    }

    fn fuzz_go_analysis(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        super::go_analysis::parse_go_analysis("govet", input, code, files)
    }

    fn fuzz_gotype(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        super::go_analysis::parse_gotype("gotype", input, code, files)
    }

    fn fuzz_eslint(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        super::eslint::parse_eslint(input, code, files)
    }

    fn fuzz_graphql_eslint(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        super::eslint::parse_graphql_eslint(input, code, files)
    }

    fn fuzz_redocly(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        let root = files.first().copied().unwrap_or("/scratch/openapi.yaml");
        super::redocly::parse_redocly(input, code, root, Path::new("/"), files)
    }

    fn fuzz_fantomas(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        super::fantomas::parse_fantomas(input, code, files, Path::new("/scratch"))
    }

    fn fuzz_flatc(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        let both = super::flatc::parse_flatc(input, input, code, files)?;
        Ok(both.findings)
    }

    fn fuzz_avro(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        super::avro::parse_avro(input, input, code, files)
    }

    fn fuzz_thrift(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        let both = super::thrift::parse_thrift(input, input, code, files)?;
        Ok(both.findings)
    }

    fn fuzz_topiary(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        super::topiary::parse_topiary(input, code, files)
    }

    fn fuzz_fortitude(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        super::fortitude::parse_fortitude(input, code, files)
    }

    fn fuzz_fsc(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        super::fsc::parse_fsc(input, code, files)
    }

    fn fuzz_fsharplint(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        super::fsharplint::parse_fsharplint(input, code, files)
    }

    fn fuzz_gofumpt(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        super::gofumpt::parse_gofumpt(input, code, files)
    }

    fn fuzz_google_java_format(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        super::google_java_format::parse_google_java_format(input, code, files)
    }

    fn fuzz_helm(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        drop(super::helm::parse_helm_template_error(input, "", files));
        drop(super::helm::split_rendered(input));
        super::helm::parse_helm_lint(input, code, "", files)
    }

    fn fuzz_jet(
        input: &[u8],
        _code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        super::jet::parse_jet(input, files)
    }

    fn fuzz_julialint(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        super::julialint::parse_julialint(input, code, files)
    }

    fn fuzz_jsonnet_lint(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        super::jsonnet_lint::parse_jsonnet_lint(input, input, code, files)
    }

    fn fuzz_jsonnetfmt(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        super::jsonnetfmt::parse_jsonnetfmt(input, input, code, files)
    }

    fn fuzz_keep_sorted(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        super::keep_sorted::parse_keep_sorted(input, code, files)
    }

    fn fuzz_keep_sorted_lint(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        super::keep_sorted::parse_keep_sorted_lint(input, code, files)
    }

    fn fuzz_ktfmt(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        super::ktfmt::parse_ktfmt(input, code, files)
    }

    fn fuzz_lychee(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        super::lychee::parse_lychee(input, input, code, files)
    }

    fn fuzz_luals(
        input: &[u8],
        _code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        super::luals::parse_luals(input, files)
    }

    fn fuzz_markdown_findings(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        super::markdown::parse_markdown_findings(input, code, files)
    }

    fn fuzz_notebook_outputs(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        super::notebook_outputs::parse_notebook_outputs(input, code, files)
    }

    fn fuzz_modfmt(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        super::modfmt::parse_modfmt(input, code, files)
    }

    fn fuzz_nixfmt(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        super::nixfmt::parse_nixfmt(input, input, code, files)
    }

    fn fuzz_msvc_syntax(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        super::msvc_syntax::parse_msvc_syntax(input, code, files)
    }

    fn fuzz_nvcc_syntax(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        super::nvcc_syntax::parse_nvcc_syntax(input, code, files)
    }

    fn fuzz_ormolu(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        super::ormolu::parse_ormolu(input, input, code, files)
    }

    fn fuzz_cue_vet(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        super::cue::parse_cue_vet(input, input, code, files, files, Path::new("/"))
    }

    fn fuzz_bicep_lint(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        super::bicep::parse_bicep_lint(input, code, files)
    }

    fn fuzz_bicep_format(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        super::bicep::parse_bicep_format(
            input,
            b"",
            code,
            input,
            files.first().copied().unwrap_or(""),
        )
    }

    fn fuzz_ocaml_compile(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        super::ocaml_compile::parse_ocaml_compile(input, code, files)
    }

    fn fuzz_opa_fmt(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        super::opa::parse_opa_fmt(
            input,
            input,
            code,
            input,
            files.first().copied().unwrap_or(""),
        )
    }

    fn fuzz_opa_check(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        super::opa::parse_opa_check(input, input, code, files)
    }

    fn fuzz_perlcritic(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        super::perlcritic::parse_perlcritic(input, code, files)
    }

    fn fuzz_perltidy(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        super::perltidy::parse_perltidy(
            input,
            input,
            code,
            input,
            files.first().copied().unwrap_or(""),
        )
    }

    fn fuzz_pkl_eval(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        super::pkl::parse_pkl_eval(input, input, code, files)
    }

    fn fuzz_pkl_lsp(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        super::pkl_lsp::parse_pkl_lsp(input, code, files)
    }

    fn fuzz_pkl(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        super::pkl::parse_pkl(input, input, code, files)
    }

    fn fuzz_phpcs(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        super::phpcs::parse_phpcs(input, code, files)
    }

    fn fuzz_phpstan(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        super::phpstan::parse_phpstan(input, code, files)
    }

    fn fuzz_pmd(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        super::pmd::parse_pmd(input, code, files)
    }

    fn fuzz_prettier_check(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        super::prettier::parse_prettier_check(input, code, files)
    }

    fn fuzz_psscriptanalyzer(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        super::psscriptanalyzer::parse_psscriptanalyzer(input, code, files)
    }

    fn fuzz_psscriptanalyzer_format(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        super::psscriptanalyzer::parse_psscriptanalyzer_format(input, code, files)
    }

    fn fuzz_pydoclint(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        super::pydoclint::parse_pydoclint(input, code, files)
    }

    fn fuzz_qmlformat(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        super::qmlformat::parse_qmlformat(input, code, b"", files.first().copied().unwrap_or(""))
    }

    fn fuzz_detekt(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        super::detekt::parse_detekt(input, code, files)
    }

    fn fuzz_credo(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        super::credo::parse_credo(input, b"dx-credo: {\"invalid\":[]}\n", code, files)
    }

    fn fuzz_elvis(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        super::elvis::parse_elvis(input, b"", code, files)
    }

    fn fuzz_flang(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        super::flang::parse_flang(input, code, files)
    }

    fn fuzz_ghc(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        super::ghc::parse_ghc(input, code, files)
    }

    fn fuzz_erlc(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        super::erlc::parse_erlc(input, code, files)
    }

    fn fuzz_elixirc(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        super::elixirc::parse_elixirc(input, code, files)
    }

    fn fuzz_ldc(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        super::ldc::parse_ldc(input, code, files)
    }

    fn fuzz_dialyzer(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        super::dialyzer::parse_dialyzer(input, code, files)
    }

    fn fuzz_erlfmt(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        super::erlfmt::parse_erlfmt(b"", input, code, files)
    }

    fn fuzz_mix_format(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        super::mix_format::parse_mix_format(b"", input, code, files, Path::new("/"))
    }

    fn fuzz_dart_format(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        super::dart_format::parse_dart_format(input, input, code, files)
    }

    fn fuzz_dart_analyze(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        super::dart_analyze::parse_dart_analyze(
            input,
            b"",
            code,
            files,
            "/s/analysis_options.yaml",
            super::dart_analyze::DartAnalyzeView::Lint,
        )
    }

    fn fuzz_julia_format(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        super::julia_format::parse_julia_format(input, input, code, files)
    }

    fn fuzz_zanuda(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        super::zanuda::parse_zanuda(input, code, files)
    }

    fn fuzz_zig_compile(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        super::zig_compile::parse_zig_compile(input, code, files)
    }

    fn fuzz_zig_ast_check(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        super::zig_ast_check::parse_zig_ast_check(input, input, code, files)
    }

    fn fuzz_swift_format(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        super::swift_format::parse_swift_format(
            input,
            input,
            code,
            input,
            files.first().copied().unwrap_or(""),
        )
    }

    fn fuzz_swiftc(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        super::swiftc::parse_swiftc(input, code, files)
    }

    fn fuzz_swift_lint(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        super::swift_lint::parse_swift_lint(input, input, code, files)
    }

    fn fuzz_zig_fmt(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        super::zig_fmt::parse_zig_fmt(input, input, code, files)
    }

    fn fuzz_qmllint(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        let lint =
            super::qmllint::parse_qmllint(input, code, files, super::qmllint::QmllintView::Lint);
        let types = super::qmllint::parse_qmllint(
            input,
            code,
            files,
            super::qmllint::QmllintView::Typecheck,
        );
        lint.and_then(|mut found| {
            found.extend(types?);
            Ok(found)
        })
    }

    fn fuzz_csc(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        super::roslyn::parse_csc(input, code, files)
    }

    fn fuzz_jvm_diagnostics(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        super::jvm_diagnostics::parse_jvm_diagnostics("javac", input, code, files)
    }

    fn fuzz_roslyn(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        super::roslyn::parse_roslyn(input, code, files)
    }

    fn fuzz_deadnix(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        super::deadnix::parse_deadnix(input, input, code, files)
    }

    fn fuzz_ansible_lint(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        super::ansible_lint::parse_ansible_lint(input, input, code, files)
    }

    fn fuzz_capnp(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        super::capnp::parse_capnp(input, code, files)
    }

    fn fuzz_cfn_lint(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        super::cfn_lint::parse_cfn_lint(input, input, code, files)
    }

    fn fuzz_kubeconform(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        let targets: Vec<super::KubeconformTarget<'_>> = files
            .iter()
            .map(|file| super::KubeconformTarget {
                reported: file,
                file,
                documents: &[],
            })
            .collect();
        super::kubeconform::parse_kubeconform(input, input, code, &targets)
    }

    fn fuzz_check_jsonschema(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        let targets: Vec<super::CheckJsonschemaTarget<'_>> = files
            .iter()
            .map(|file| super::CheckJsonschemaTarget {
                reported: file,
                file,
                bytes: b"{}",
                filetype: crate::json_schema::Filetype::Json,
            })
            .collect();
        super::check_jsonschema::parse_check_jsonschema(input, input, code, &targets)
    }

    fn fuzz_checkmake(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        super::checkmake::parse_checkmake(input, input, code, files, None)
    }

    fn fuzz_cmakelint(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        super::cmakelint::parse_cmakelint(input, input, code, files)
    }

    fn fuzz_gplint(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        super::gplint::parse_gplint(input, code, files)
    }

    fn fuzz_docstrfmt(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        super::docstrfmt::parse_docstrfmt(input, input, code, files)
    }

    fn fuzz_mbake(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        super::mbake::parse_mbake(input, input, code, files)
    }

    fn fuzz_gersemi(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        super::gersemi::parse_gersemi(input, input, code, files)
    }

    fn fuzz_trivy_config(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        super::trivy_config::parse_trivy_config(input, input, code, files)
    }

    fn fuzz_container_structure_test(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        let file = files.first().copied().unwrap_or("BUILD.bazel");
        super::container_structure_test::parse_container_structure_test(
            input, input, code, "image", file,
        )
    }

    fn fuzz_trivy_image_config(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        let file = files.first().copied().unwrap_or("BUILD.bazel");
        super::trivy_image_config::parse_trivy_image_config(
            input, input, code, "image", "image", file,
        )
    }

    fn fuzz_tflint(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        super::tflint::parse_tflint(input, code, files)
    }

    fn fuzz_actionlint(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        super::actionlint::parse_actionlint(input, input, code, files, Path::new(""))
    }

    fn fuzz_zizmor(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        super::zizmor::parse_zizmor(input, input, code, files)
    }

    fn fuzz_hadolint(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        super::hadolint::parse_hadolint(input, input, code, files)
    }

    fn fuzz_weeder(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        super::weeder::parse_weeder(input, input, code, files)
    }

    fn fuzz_hlint(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        super::hlint::parse_hlint(input, input, code, files)
    }

    fn fuzz_rubocop(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        super::rubocop::parse_rubocop(input, input, code, files, Path::new(""))
    }

    fn fuzz_ruff(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        super::ruff::parse_ruff(input, code, files, &[])
    }

    fn fuzz_ruff_format(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        super::ruff::parse_ruff_format(input, code, files, &[])
    }

    fn fuzz_clippy(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        super::rust::parse_clippy(input, code, files)
    }

    fn fuzz_rustc(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        super::rust::parse_rustc(input, code, files)
    }

    fn fuzz_buildifier(
        input: &[u8],
        _code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        super::buildifier::parse_buildifier(input, input, files)
    }

    fn fuzz_rustfmt(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        super::rustfmt::parse_rustfmt(input, input, code, files)
    }

    fn fuzz_sarif(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        super::sarif::parse_sarif("fuzz", input, code, files, ColumnEncoding::Utf16)
    }

    fn fuzz_scalafix(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        super::scalafix::parse_scalafix(input, b"", code, files)
    }

    fn fuzz_scalafmt(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        super::scalafmt::parse_scalafmt(input, b"", code, files, Path::new("/"))
    }

    fn fuzz_shellcheck(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        super::shellcheck::parse_shellcheck(input, code, files)
    }

    fn fuzz_selene(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        super::selene::parse_selene(input, code, files)
    }

    fn fuzz_sorbet(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        super::sorbet::parse_sorbet(input, code, files)
    }

    fn fuzz_shfmt(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        super::shfmt::parse_shfmt(input, code, files)
    }

    fn fuzz_spotbugs(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        super::spotbugs::parse_spotbugs(input, code, files)
    }

    fn fuzz_sqlfluff(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        super::sqlfluff::parse_sqlfluff(input, input, code, files)
    }

    fn fuzz_staticcheck(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        super::staticcheck::parse_staticcheck(input, code, files)
    }

    fn fuzz_regal(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        super::regal::parse_regal(input, input, code, files)
    }

    fn fuzz_remark(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        super::remark::parse_remark(input, input, code, files)
    }

    fn fuzz_stylelint(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        super::stylelint::parse_stylelint(input, code, files)
    }

    fn fuzz_stylua(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        super::stylua::parse_stylua(input, input, code, files)
    }

    fn fuzz_taplo_lint(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        super::taplo::parse_taplo_lint(input, code, files)
    }

    fn fuzz_taplo_format_check(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        super::taplo::parse_taplo_format_check(input, code, files)
    }

    fn fuzz_terraform(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        super::terraform::parse_terraform(input, input, code, files, Path::new("/"))
    }

    fn fuzz_terraform_init(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        super::terraform_validate::parse_terraform_init(input, input, code, Path::new("/"), files)
    }

    fn fuzz_terraform_validate(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        super::terraform_validate::parse_terraform_validate(input, code, Path::new("/"), files)
    }

    fn fuzz_tsc(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        super::tsc::parse_tsc(input, code, files)
    }

    fn fuzz_ty(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        super::ty::parse_ty(input, code, files)
    }

    fn fuzz_chktex(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        super::chktex::parse_chktex(input, input, code, files)
    }

    fn fuzz_latexindent(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        super::latexindent::parse_latexindent(input, input, code, files)
    }

    fn fuzz_tinymist(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        super::tinymist::parse_tinymist(input, input, code, files)
    }

    fn fuzz_tombi(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        super::tombi::parse_tombi(input, input, code, files)
    }

    fn fuzz_typos(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        super::typos::parse_typos(input, code, files)
    }

    fn fuzz_typstyle(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        super::typstyle::parse_typstyle(input, input, code, files, Path::new("/"))
    }

    fn fuzz_vale(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        super::vale::parse_vale(input, code, files)
    }

    fn fuzz_xml_check(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        super::xml_check::parse_xml_check(input, code, files)
    }

    fn fuzz_yamlfmt(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        super::yamlfmt::parse_yamlfmt(input, code, files)
    }

    fn fuzz_yamllint(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        super::yamllint::parse_yamllint(input, code, files)
    }

    fn fuzz_jvm_unused_dependencies(
        input: &[u8],
        _code: Option<i32>,
        _files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        super::jvm_unused_deps::parse_unused_dependencies("javac", input, input).map(|_| Vec::new())
    }

    fn fuzz_jvm_missing_dependencies(
        input: &[u8],
        _code: Option<i32>,
        _files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        super::jvm_unused_deps::parse_missing_dependencies("javac", input, input)
            .map(|_| Vec::new())
    }

    fn fuzz_scalac_unused_dependencies(
        input: &[u8],
        _code: Option<i32>,
        _files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        super::jvm_unused_deps::parse_scalac_unused_dependencies(input, input).map(|_| Vec::new())
    }

    fn fuzz_scalac_missing_dependencies(
        input: &[u8],
        _code: Option<i32>,
        _files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        super::jvm_unused_deps::parse_scalac_missing_dependencies(input, input).map(|_| Vec::new())
    }

    fn fuzz_rust_unused_dependencies(
        input: &[u8],
        _code: Option<i32>,
        _files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        super::rust_unused_deps::parse_unused_dependencies(input).map(|_| Vec::new())
    }

    const FUZZ_PARSERS: &[(&str, FuzzFn)] = &[
        ("prettier_check", fuzz_prettier_check),
        ("dart_format", fuzz_dart_format),
        ("markdown_findings", fuzz_markdown_findings),
        ("notebook_outputs", fuzz_notebook_outputs),
        ("jvm_unused_dependencies", fuzz_jvm_unused_dependencies),
        ("jvm_missing_dependencies", fuzz_jvm_missing_dependencies),
        (
            "scalac_unused_dependencies",
            fuzz_scalac_unused_dependencies,
        ),
        (
            "scalac_missing_dependencies",
            fuzz_scalac_missing_dependencies,
        ),
        ("rust_unused_dependencies", fuzz_rust_unused_dependencies),
        ("biome_lint", fuzz_biome_lint),
        ("biome_format", fuzz_biome_format),
        ("buf_lint", fuzz_buf_lint),
        ("buf_format", fuzz_buf_format),
        ("checkmake", fuzz_checkmake),
        ("gersemi", fuzz_gersemi),
        ("cmakelint", fuzz_cmakelint),
        ("tflint", fuzz_tflint),
        ("trivy_config", fuzz_trivy_config),
        ("container_structure_test", fuzz_container_structure_test),
        ("trivy_image_config", fuzz_trivy_image_config),
        ("thrift", fuzz_thrift),
        ("avro", fuzz_avro),
        ("topiary", fuzz_topiary),
        ("clang_format", fuzz_clang_format),
        ("clang_syntax", fuzz_clang_syntax),
        ("clang_tidy", fuzz_clang_tidy),
        ("csharpier", fuzz_csharpier),
        ("credo", fuzz_credo),
        ("cue", fuzz_cue),
        ("cue_vet", fuzz_cue_vet),
        ("deadnix", fuzz_deadnix),
        ("detekt", fuzz_detekt),
        ("djlint", fuzz_djlint),
        ("djlint_format", fuzz_djlint_format),
        ("dialyzer", fuzz_dialyzer),
        ("flang", fuzz_flang),
        ("ghc", fuzz_ghc),
        ("ldc", fuzz_ldc),
        ("erlc", fuzz_erlc),
        ("elixirc", fuzz_elixirc),
        ("elvis", fuzz_elvis),
        ("erlfmt", fuzz_erlfmt),
        ("go_analysis", fuzz_go_analysis),
        ("gotype", fuzz_gotype),
        ("eslint", fuzz_eslint),
        ("fantomas", fuzz_fantomas),
        ("flatc", fuzz_flatc),
        ("fortitude", fuzz_fortitude),
        ("fsc", fuzz_fsc),
        ("fsharplint", fuzz_fsharplint),
        ("gofumpt", fuzz_gofumpt),
        ("google_java_format", fuzz_google_java_format),
        ("graphql_eslint", fuzz_graphql_eslint),
        ("gplint", fuzz_gplint),
        ("actionlint", fuzz_actionlint),
        ("zizmor", fuzz_zizmor),
        ("hadolint", fuzz_hadolint),
        ("helm", fuzz_helm),
        ("hlint", fuzz_hlint),
        ("weeder", fuzz_weeder),
        ("jet", fuzz_jet),
        ("jsonnet_lint", fuzz_jsonnet_lint),
        ("jsonnetfmt", fuzz_jsonnetfmt),
        ("dart", fuzz_dart_format),
        ("dart_analyze", fuzz_dart_analyze),
        ("julia_format", fuzz_julia_format),
        ("julialint", fuzz_julialint),
        ("keep_sorted", fuzz_keep_sorted),
        ("keep_sorted_lint", fuzz_keep_sorted_lint),
        ("ansible_lint", fuzz_ansible_lint),
        ("capnp", fuzz_capnp),
        ("cfn_lint", fuzz_cfn_lint),
        ("check_jsonschema", fuzz_check_jsonschema),
        ("kubeconform", fuzz_kubeconform),
        ("chktex", fuzz_chktex),
        ("latexindent", fuzz_latexindent),
        ("docstrfmt", fuzz_docstrfmt),
        ("mbake", fuzz_mbake),
        ("ktfmt", fuzz_ktfmt),
        ("luals", fuzz_luals),
        ("lychee", fuzz_lychee),
        ("parse_markdown_findings", fuzz_markdown_findings),
        ("parse_notebook_outputs", fuzz_notebook_outputs),
        ("mix_format", fuzz_mix_format),
        ("modfmt", fuzz_modfmt),
        ("nixfmt", fuzz_nixfmt),
        ("msvc_syntax", fuzz_msvc_syntax),
        ("nvcc_syntax", fuzz_nvcc_syntax),
        ("ormolu", fuzz_ormolu),
        ("bicep_lint", fuzz_bicep_lint),
        ("bicep_format", fuzz_bicep_format),
        ("ocaml_compile", fuzz_ocaml_compile),
        ("opa_fmt", fuzz_opa_fmt),
        ("opa_check", fuzz_opa_check),
        ("perlcritic", fuzz_perlcritic),
        ("perltidy", fuzz_perltidy),
        ("pkl", fuzz_pkl),
        ("pkl_eval", fuzz_pkl_eval),
        ("pkl_lsp", fuzz_pkl_lsp),
        ("phpcs", fuzz_phpcs),
        ("phpstan", fuzz_phpstan),
        ("pmd", fuzz_pmd),
        ("parse_prettier_check", fuzz_prettier_check),
        ("psscriptanalyzer", fuzz_psscriptanalyzer),
        ("psscriptanalyzer_format", fuzz_psscriptanalyzer_format),
        ("pydoclint", fuzz_pydoclint),
        ("qmlformat", fuzz_qmlformat),
        ("qmllint", fuzz_qmllint),
        ("redocly", fuzz_redocly),
        ("regal", fuzz_regal),
        ("remark", fuzz_remark),
        ("csc", fuzz_csc),
        ("jvm_diagnostics", fuzz_jvm_diagnostics),
        ("roslyn", fuzz_roslyn),
        ("rubocop", fuzz_rubocop),
        ("ruff", fuzz_ruff),
        ("ruff_format", fuzz_ruff_format),
        ("clippy", fuzz_clippy),
        ("rustc", fuzz_rustc),
        ("buildifier", fuzz_buildifier),
        ("rustfmt", fuzz_rustfmt),
        ("sarif", fuzz_sarif),
        ("scalafix", fuzz_scalafix),
        ("scalafmt", fuzz_scalafmt),
        ("selene", fuzz_selene),
        ("shellcheck", fuzz_shellcheck),
        ("shfmt", fuzz_shfmt),
        ("sorbet", fuzz_sorbet),
        ("spotbugs", fuzz_spotbugs),
        ("sqlfluff", fuzz_sqlfluff),
        ("staticcheck", fuzz_staticcheck),
        ("stylelint", fuzz_stylelint),
        ("stylua", fuzz_stylua),
        ("swift_format", fuzz_swift_format),
        ("swift_lint", fuzz_swift_lint),
        ("swiftc", fuzz_swiftc),
        ("taplo_lint", fuzz_taplo_lint),
        ("taplo_format_check", fuzz_taplo_format_check),
        ("terraform", fuzz_terraform),
        ("terraform_init", fuzz_terraform_init),
        ("terraform_validate", fuzz_terraform_validate),
        ("tinymist", fuzz_tinymist),
        ("tombi", fuzz_tombi),
        ("tsc", fuzz_tsc),
        ("ty", fuzz_ty),
        ("typos", fuzz_typos),
        ("typstyle", fuzz_typstyle),
        ("vale", fuzz_vale),
        ("xml_check", fuzz_xml_check),
        ("yamlfmt", fuzz_yamlfmt),
        ("yamllint", fuzz_yamllint),
        ("zanuda", fuzz_zanuda),
        ("zig_ast_check", fuzz_zig_ast_check),
        ("zig_compile", fuzz_zig_compile),
        ("zig_fmt", fuzz_zig_fmt),
    ];

    #[test]
    fn fuzz_parsers_never_panic_on_arbitrary_bytes() {
        let mut state = 0x9E37_79B9_7F4A_7C15u64;
        for round in 0..200 {
            let seed = FUZZ_SEEDS[round % FUZZ_SEEDS.len()];
            let mut input = seed.to_vec();
            match xorshift(&mut state) % 3 {
                0 => {
                    let keep = below(&mut state, input.len() + 1);
                    input.truncate(keep);
                }
                1 => {
                    if !input.is_empty() {
                        let at = below(&mut state, input.len());
                        input[at] ^=
                            u8::try_from(xorshift(&mut state) & 0xFF).expect("masked to a byte");
                    }
                }
                _ => {
                    let extra = (xorshift(&mut state) % 32) as usize;
                    for _ in 0..extra {
                        input.push((xorshift(&mut state) & 0xFF) as u8);
                    }
                }
            }
            for (name, parse) in FUZZ_PARSERS {
                for code in [None, Some(0_i32), Some(1_i32), Some(2_i32)] {
                    if let Err(error) = parse(&input, code, FUZZ_FILES) {
                        assert!(
                            !error.to_string().is_empty(),
                            "{name} produced an empty error for {input:?}"
                        );
                    }
                }
            }
        }
    }
}
