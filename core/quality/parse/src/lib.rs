#![deny(clippy::indexing_slicing, clippy::string_slice)]

#[cfg(test)]
mod tests;

use quality_adapter::parsers::actionlint::parse_actionlint;
use quality_adapter::parsers::ansible_lint::parse_ansible_lint;
use quality_adapter::parsers::clang_format::parse_clang_format;
use quality_adapter::parsers::csharpier::parse_csharpier;
use quality_adapter::parsers::cue::parse_cue;
use quality_adapter::parsers::deadnix::parse_deadnix;
use quality_adapter::parsers::dscanner::parse_dscanner;
use quality_adapter::parsers::erlfmt::parse_erlfmt;
use quality_adapter::parsers::gersemi::parse_gersemi;
use quality_adapter::parsers::gofumpt::parse_gofumpt;
use quality_adapter::parsers::google_java_format::parse_google_java_format;
use quality_adapter::parsers::hlint::parse_hlint;
use quality_adapter::parsers::jsonnet_lint::parse_jsonnet_lint;
use quality_adapter::parsers::jsonnetfmt::parse_jsonnetfmt;
use quality_adapter::parsers::ktfmt::parse_ktfmt;
use quality_adapter::parsers::mbake::parse_mbake;
use quality_adapter::parsers::mix_format::parse_mix_format;
use quality_adapter::parsers::modfmt::parse_modfmt;
use quality_adapter::parsers::nixfmt::parse_nixfmt;
use quality_adapter::parsers::pkl::parse_pkl;
use quality_adapter::parsers::scalafmt::parse_scalafmt;
use quality_adapter::parsers::staticcheck::parse_staticcheck;
use quality_adapter::parsers::swift_lint::parse_swift_lint;
use quality_adapter::parsers::terraform::parse_terraform;
use quality_adapter::parsers::topiary::parse_topiary;
use quality_adapter::parsers::zig_fmt::parse_zig_fmt;
use quality_adapter::parsers::zizmor::parse_zizmor;
use quality_adapter::{PlacementText, place_finding_with};
use quality_exec_schema::schema::Run;
use quality_exec_schema::scratch::Scratch;
use quality_exec_schema::{Root, detokenized};
use quality_finding::common::{FileFinding, ParseError};
use quality_parsers_markup::docstrfmt::parse_docstrfmt;
use quality_parsers_markup::eslint::{parse_eslint, parse_graphql_eslint};
use quality_parsers_markup::remark::parse_remark;
use quality_parsers_markup::stylelint::parse_stylelint;
use quality_parsers_markup::typos::parse_typos;
use quality_parsers_markup::typstyle::parse_typstyle;
use quality_parsers_markup::vale::parse_vale;
use quality_parsers_markup::xml_check::parse_xml_check;
use quality_parsers_markup::yamlfmt::parse_yamlfmt;
use quality_parsers_markup::yamllint::parse_yamllint;
use quality_parsers_scripting::julia_format::parse_julia_format;
use quality_parsers_scripting::perlcritic::parse_perlcritic;
use quality_parsers_scripting::psscriptanalyzer::{
    parse_psscriptanalyzer, parse_psscriptanalyzer_format,
};
use quality_parsers_scripting::pydoclint::parse_pydoclint;
use quality_parsers_scripting::rubocop::parse_rubocop;
use quality_parsers_scripting::selene::parse_selene;
use quality_parsers_scripting::shellcheck::parse_shellcheck;
use quality_parsers_scripting::shfmt::parse_shfmt;
use quality_parsers_scripting::sorbet::parse_sorbet;
use quality_parsers_scripting::stylua::parse_stylua;
use quality_result::proto::Diagnostic;
use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Output {
    pub code: Option<i32>,
    pub stderr: Vec<u8>,
    pub stdout: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Failure {
    Execution { detail: String, tool_id: String },
    MissingFile { path: String },
    Output { detail: String, tool_id: String },
    Unplaceable { detail: String, tool_id: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Failed {
    pub failure: Failure,
    pub stderr: Vec<u8>,
}

#[inline]
#[must_use]
pub fn failure(tool_id: &str, err: ParseError) -> Failure {
    match err {
        ParseError::Incomplete { .. } => Failure::Execution {
            detail: err.to_string(),
            tool_id: tool_id.to_owned(),
        },
        other @ (ParseError::Json { .. }
        | ParseError::Shape { .. }
        | ParseError::UnknownFile { .. }
        | ParseError::ValeConfig { .. }) => Failure::Output {
            detail: other.to_string(),
            tool_id: tool_id.to_owned(),
        },
    }
}

#[inline]
pub fn parse_output(
    tool_id: &str,
    parser: &str,
    out: &Output,
    names: &[&str],
    cwd: &Path,
) -> Result<Vec<FileFinding>, Failure> {
    let found = match parser {
        "actionlint" => parse_actionlint(&out.stdout, &out.stderr, out.code, names, cwd),
        "ansible_lint" => parse_ansible_lint(&out.stdout, &out.stderr, out.code, names),
        "clang_format" => parse_clang_format(&out.stderr, out.code, names),
        "csharpier" => parse_csharpier(&out.stderr, out.code, names),
        "cue" => parse_cue(&out.stdout, &out.stderr, out.code, names, cwd),
        "deadnix" => parse_deadnix(&out.stdout, &out.stderr, out.code, names),
        "docstrfmt" => parse_docstrfmt(&out.stdout, &out.stderr, out.code, names),
        "dscanner" => parse_dscanner(&out.stdout, out.code, names),
        "erlfmt" => parse_erlfmt(&out.stdout, &out.stderr, out.code, names),
        "eslint" => parse_eslint(&out.stdout, out.code, names),
        "gersemi" => parse_gersemi(&out.stdout, &out.stderr, out.code, names),
        "gofumpt" => parse_gofumpt(&out.stdout, out.code, names),
        "google_java_format" => parse_google_java_format(&out.stdout, out.code, names),
        "graphql_eslint" => {
            if !matches!(out.code, Some(0i32 | 1i32)) {
                let code = out
                    .code
                    .map_or_else(|| "signal".to_owned(), |code| code.to_string());
                return Err(Failure::Execution {
                    detail: format!(
                        "exit {code}: {}",
                        String::from_utf8_lossy(&out.stderr).trim()
                    ),
                    tool_id: tool_id.to_owned(),
                });
            }
            parse_graphql_eslint(&out.stdout, out.code, names)
        }
        "hlint" => parse_hlint(&out.stdout, &out.stderr, out.code, names),
        "jsonnet_lint" => parse_jsonnet_lint(&out.stdout, &out.stderr, out.code, names),
        "jsonnetfmt" => parse_jsonnetfmt(&out.stdout, &out.stderr, out.code, names),
        "julia_format" => parse_julia_format(&out.stdout, &out.stderr, out.code, names),
        "ktfmt" => parse_ktfmt(&out.stdout, out.code, names),
        "mbake" => parse_mbake(&out.stdout, &out.stderr, out.code, names),
        "mix_format" => parse_mix_format(&out.stdout, &out.stderr, out.code, names, cwd),
        "modfmt" => parse_modfmt(&out.stdout, out.code, names),
        "nixfmt" => parse_nixfmt(&out.stdout, &out.stderr, out.code, names),
        "perlcritic" => parse_perlcritic(&out.stdout, out.code, names),
        "pkl" => parse_pkl(&out.stdout, &out.stderr, out.code, names),
        "psscriptanalyzer" => parse_psscriptanalyzer(&out.stdout, out.code, names),
        "psscriptanalyzer_format" => parse_psscriptanalyzer_format(&out.stdout, out.code, names),
        "pydoclint" => parse_pydoclint(&out.stderr, out.code, names),
        "remark" => parse_remark(&out.stdout, &out.stderr, out.code, names),
        "rubocop" => parse_rubocop(&out.stdout, &out.stderr, out.code, names, cwd),
        "scalafmt" => parse_scalafmt(&out.stdout, &out.stderr, out.code, names, cwd),
        "selene" => parse_selene(&out.stdout, out.code, names),
        "shellcheck" => parse_shellcheck(&out.stdout, out.code, names),
        "shfmt" => parse_shfmt(&out.stdout, out.code, names),
        "sorbet" => parse_sorbet(&out.stderr, out.code, names),
        "staticcheck" => parse_staticcheck(&out.stdout, out.code, names),
        "stylelint" => {
            let report = if out.stdout.is_empty() {
                &out.stderr
            } else {
                &out.stdout
            };
            parse_stylelint(report, out.code, names)
        }
        "stylua" => parse_stylua(&out.stdout, &out.stderr, out.code, names),
        "swift_lint" => parse_swift_lint(&out.stdout, &out.stderr, out.code, names),
        "terraform" => parse_terraform(&out.stdout, &out.stderr, out.code, names, cwd),
        "topiary" => parse_topiary(&out.stdout, out.code, names),
        "typos" => parse_typos(&out.stdout, out.code, names),
        "typstyle" => parse_typstyle(&out.stdout, &out.stderr, out.code, names, cwd),
        "vale" => parse_vale(vale_report(out), out.code, names),
        "xml_check" => parse_xml_check(&out.stdout, out.code, names),
        "yamlfmt" => parse_yamlfmt(&out.stderr, out.code, names),
        "yamllint" => parse_yamllint(&out.stdout, out.code, names),
        "zig_fmt" => parse_zig_fmt(&out.stdout, &out.stderr, out.code, names),
        "zizmor" => parse_zizmor(&out.stdout, &out.stderr, out.code, names),
        other => {
            return Err(Failure::Output {
                detail: format!("no parser named {other}"),
                tool_id: tool_id.to_owned(),
            });
        }
    };
    found.map_err(|err| failure(tool_id, err))
}

// Vale 3.26 reports a failed run (such as a missing asciidoc converter) on stderr and can leave
// an empty `{}` on stdout.
fn vale_report(out: &Output) -> &[u8] {
    let stdout_empty = out.stdout.iter().all(u8::is_ascii_whitespace)
        || (out.stdout.trim_ascii() == b"{}" && !out.stderr.iter().all(u8::is_ascii_whitespace));
    if stdout_empty {
        &out.stderr
    } else {
        &out.stdout
    }
}

#[inline]
pub fn replayed(
    tool_id: &str,
    run: &Run,
    scratch_root: &str,
    execroot: &str,
) -> Result<Output, Failure> {
    let roots = [
        Root::scratch(scratch_root),
        Root::execroot(execroot),
        Root::short_tmp(scratch_root),
    ];
    let execution = |detail: String| Failure::Execution {
        detail,
        tool_id: tool_id.to_owned(),
    };
    for (path, bytes) in &run.files {
        let target = PathBuf::from(
            String::from_utf8_lossy(&detokenized(path.as_bytes(), &roots)).into_owned(),
        );
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)
                .map_err(|err| execution(format!("create {}: {err}", parent.display())))?;
        }
        fs::write(&target, detokenized(bytes, &roots))
            .map_err(|err| execution(format!("restore {}: {err}", target.display())))?;
    }
    Ok(Output {
        code: run.code,
        stderr: detokenized(&run.stderr, &roots),
        stdout: detokenized(&run.stdout, &roots),
    })
}

#[inline]
pub fn place(
    tool_id: &str,
    found: &[FileFinding],
    pairs: &[(String, PathBuf)],
    files: &BTreeMap<String, String>,
) -> Result<Vec<Diagnostic>, Failure> {
    let unplaceable = |detail: String| Failure::Unplaceable {
        detail,
        tool_id: tool_id.to_owned(),
    };
    let mut by_absolute: HashMap<String, &str> = HashMap::new();
    let mut by_workspace: HashMap<&str, &str> = HashMap::new();
    let mut texts: HashMap<&str, PlacementText<'_>> = HashMap::new();
    for pair in pairs {
        let workspace = &pair.0;
        let absolute = &pair.1;
        let _unused_absolute =
            by_absolute.insert(absolute.to_string_lossy().into_owned(), workspace);
        let _unused_workspace = by_workspace.insert(workspace, workspace);
        if let Some(text) = files.get(workspace) {
            let placement = PlacementText::new(text)
                .map_err(|err| unplaceable(format!("{workspace}: {err}")))?;
            let _unused_text = texts.insert(workspace, placement);
        }
    }
    let mut diagnostics = Vec::with_capacity(found.len());
    for each in found {
        let workspace = *by_absolute
            .get(&each.file)
            .ok_or_else(|| unplaceable(format!("finding names unstaged file: {}", each.file)))?;
        let text = texts.get(workspace).ok_or_else(|| Failure::MissingFile {
            path: workspace.to_owned(),
        })?;
        diagnostics.push(
            place_finding_with(&each.finding, workspace, text, |file| {
                let name = by_workspace.get(file).or_else(|| by_absolute.get(file))?;
                Some(((*name).to_owned(), texts.get(name)?))
            })
            .map_err(|err| unplaceable(err.to_string()))?,
        );
    }
    Ok(diagnostics)
}

#[inline]
pub fn diagnose(
    tool_id: &str,
    parsers: &[String],
    runs: &[Run],
    files: &BTreeMap<String, String>,
    scratch: &Scratch,
    execroot: &str,
) -> Result<Vec<Diagnostic>, Failed> {
    let quiet = |failure: Failure| Failed {
        failure,
        stderr: Vec::new(),
    };
    let execution = |detail: String| {
        quiet(Failure::Execution {
            detail,
            tool_id: tool_id.to_owned(),
        })
    };
    let root = scratch.root();
    let root_text = root
        .to_str()
        .ok_or_else(|| execution(format!("scratch root is not UTF-8: {}", root.display())))?;
    let resolved = |rel: &String| {
        scratch
            .resolve(Path::new(rel))
            .map(|absolute| (rel.clone(), absolute))
            .map_err(|err| execution(format!("scratch file: {err}")))
    };
    let pairs = files.keys().map(resolved).collect::<Result<Vec<_>, _>>()?;
    let mut found = Vec::new();
    for run in runs {
        let out = replayed(tool_id, run, root_text, execroot).map_err(quiet)?;
        let parser = usize::try_from(run.step)
            .ok()
            .and_then(|step| parsers.get(step))
            .ok_or_else(|| {
                quiet(Failure::Output {
                    detail: format!(
                        "capture run {:?} has no parser for step {}",
                        run.args, run.step
                    ),
                    tool_id: tool_id.to_owned(),
                })
            })?;
        let names = run
            .batch
            .iter()
            .map(|rel| {
                pairs
                    .iter()
                    .find(|pair| pair.0 == *rel)
                    .map(|pair| pair.1.to_string_lossy().into_owned())
                    .ok_or_else(|| {
                        execution(format!(
                            "capture run {:?} checks {rel}, which is not a file of the stage",
                            run.args
                        ))
                    })
            })
            .collect::<Result<Vec<_>, _>>()?;
        let strs: Vec<&str> = names.iter().map(String::as_str).collect();
        found.extend(
            parse_output(tool_id, parser, &out, &strs, root).map_err(|failure| Failed {
                failure,
                stderr: out.stderr.clone(),
            })?,
        );
    }
    place(tool_id, &found, &pairs, files).map_err(quiet)
}
