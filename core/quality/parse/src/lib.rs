#![deny(clippy::indexing_slicing, clippy::string_slice)]

#[cfg(test)]
mod tests;

use quality_adapter::parsers::actionlint::parse_actionlint;
use quality_adapter::parsers::ansible_lint::parse_ansible_lint;
use quality_adapter::parsers::cue::parse_cue;
use quality_adapter::parsers::deadnix::parse_deadnix;
use quality_adapter::parsers::hlint::parse_hlint;
use quality_adapter::parsers::jsonnet_lint::parse_jsonnet_lint;
use quality_adapter::parsers::jsonnetfmt::parse_jsonnetfmt;
use quality_adapter::parsers::modfmt::parse_modfmt;
use quality_adapter::parsers::nixfmt::parse_nixfmt;
use quality_adapter::parsers::pkl::parse_pkl;
use quality_adapter::parsers::terraform::parse_terraform;
use quality_adapter::parsers::topiary::parse_topiary;
use quality_adapter::parsers::zizmor::parse_zizmor;
use quality_adapter::{PlacementText, place_finding_with};
use quality_exec_schema::schema::Run;
use quality_exec_schema::scratch::Scratch;
use quality_exec_schema::{Root, detokenized};
use quality_finding::common::{FileFinding, ParseError};
use quality_parsers_markup::typos::parse_typos;
use quality_parsers_markup::typstyle::parse_typstyle;
use quality_parsers_markup::xml_check::parse_xml_check;
use quality_parsers_markup::yamlfmt::parse_yamlfmt;
use quality_parsers_scripting::perlcritic::parse_perlcritic;
use quality_parsers_scripting::psscriptanalyzer::{
    parse_psscriptanalyzer, parse_psscriptanalyzer_format,
};
use quality_parsers_scripting::shfmt::parse_shfmt;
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
        "cue" => parse_cue(&out.stdout, &out.stderr, out.code, names, cwd),
        "deadnix" => parse_deadnix(&out.stdout, &out.stderr, out.code, names),
        "hlint" => parse_hlint(&out.stdout, &out.stderr, out.code, names),
        "jsonnet_lint" => parse_jsonnet_lint(&out.stdout, &out.stderr, out.code, names),
        "jsonnetfmt" => parse_jsonnetfmt(&out.stdout, &out.stderr, out.code, names),
        "modfmt" => parse_modfmt(&out.stdout, out.code, names),
        "nixfmt" => parse_nixfmt(&out.stdout, &out.stderr, out.code, names),
        "perlcritic" => parse_perlcritic(&out.stdout, out.code, names),
        "pkl" => parse_pkl(&out.stdout, &out.stderr, out.code, names),
        "psscriptanalyzer" => parse_psscriptanalyzer(&out.stdout, out.code, names),
        "psscriptanalyzer_format" => parse_psscriptanalyzer_format(&out.stdout, out.code, names),
        "shfmt" => parse_shfmt(&out.stdout, out.code, names),
        "terraform" => parse_terraform(&out.stdout, &out.stderr, out.code, names, cwd),
        "topiary" => parse_topiary(&out.stdout, out.code, names),
        "typos" => parse_typos(&out.stdout, out.code, names),
        "typstyle" => parse_typstyle(&out.stdout, &out.stderr, out.code, names, cwd),
        "xml_check" => parse_xml_check(&out.stdout, out.code, names),
        "yamlfmt" => parse_yamlfmt(&out.stderr, out.code, names),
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
