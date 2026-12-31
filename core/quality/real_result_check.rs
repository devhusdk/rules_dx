use std::process::ExitCode;

use dx_testing::{contains_bytes, resolve_runfiles};
use quality_result::decode_validated;
use quality_result::proto::{Capability, QualityResult};
use std::collections::BTreeSet;
use std::env;
use std::ffi::OsStr;
use std::fs;
use std::io::{self, Write as _};
use std::path::Path;

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    let split = args
        .iter()
        .position(|arg| arg.starts_with(['+', '-', '=', '@', '%', '!']))
        .unwrap_or(args.len());
    let (names, wants) = args.split_at(split);
    let mut files: Vec<(String, Vec<u8>)> = Vec::with_capacity(names.len());
    for rel in names {
        let path = resolve_runfiles(rel);
        match fs::read(&path) {
            Ok(bytes) => files.push((rel.clone(), bytes)),
            Err(error) => {
                writeln!(io::stderr().lock(), "read {}: {error}", path.display())
                    .unwrap_or_default();
                return ExitCode::FAILURE;
            }
        }
    }
    let mut out = io::stdout().lock();
    for want in wants {
        let mut chars = want.chars();
        let sign = chars.next();
        let text = chars.as_str();
        if sign == Some('=') {
            match has_diagnostic(&files, text) {
                Ok(true) => continue,
                Ok(false) => writeln!(out, "missing diagnostic: {text}").unwrap_or_default(),
                Err(error) => writeln!(out, "{error}").unwrap_or_default(),
            }
            return ExitCode::FAILURE;
        }
        if sign == Some('%') {
            match tools_without_findings(&files, text) {
                Ok(None) => continue,
                Ok(Some(tools)) => {
                    writeln!(out, "want a run without findings: {text}, got: {tools:?}")
                        .unwrap_or_default();
                }
                Err(error) => writeln!(out, "{error}").unwrap_or_default(),
            }
            return ExitCode::FAILURE;
        }
        if sign == Some('!') {
            match findings_on(&files, text) {
                Ok(0) => continue,
                Ok(count) => {
                    writeln!(out, "want no findings: {text}, got: {count}").unwrap_or_default();
                }
                Err(error) => writeln!(out, "{error}").unwrap_or_default(),
            }
            return ExitCode::FAILURE;
        }
        if sign == Some('@') {
            match reported_paths(&files, wants, text) {
                Ok(None) => continue,
                Ok(Some(paths)) => {
                    writeln!(out, "want findings on: {text}, got: {paths:?}").unwrap_or_default();
                }
                Err(error) => writeln!(out, "{error}").unwrap_or_default(),
            }
            return ExitCode::FAILURE;
        }
        let found = files
            .iter()
            .any(|entry| contains_bytes(&entry.1, text.as_bytes()));
        if sign == Some('+') && !found {
            writeln!(out, "missing: {text}").unwrap_or_default();
            for entry in &files {
                writeln!(out, "== {}", entry.0).unwrap_or_default();
                let bytes = &entry.1;
                let head = bytes.get(..bytes.len().min(4000)).unwrap_or(bytes);
                writeln!(out, "{}", String::from_utf8_lossy(head)).unwrap_or_default();
            }
            return ExitCode::FAILURE;
        }
        if sign == Some('-') && found {
            writeln!(out, "unexpected: {text}").unwrap_or_default();
            for entry in &files {
                writeln!(out, "== {}", entry.0).unwrap_or_default();
                let lines = String::from_utf8_lossy(&entry.1);
                for (number, line) in lines
                    .lines()
                    .enumerate()
                    .filter(|&(_, line)| line.contains(text))
                    .take(20)
                {
                    writeln!(out, "{}:{line}", number.saturating_add(1)).unwrap_or_default();
                }
            }
            return ExitCode::FAILURE;
        }
    }
    ExitCode::SUCCESS
}

fn has_diagnostic(files: &[(String, Vec<u8>)], want: &str) -> Result<bool, String> {
    let (tool_id, path, start) = want
        .split_once(':')
        .and_then(|(tool_id, rest)| {
            rest.rsplit_once(':')
                .map(|(path, start)| (tool_id, path, start))
        })
        .ok_or_else(|| format!("want {want} is not tool:path:start_byte"))?;
    let start_byte: u64 = start
        .parse()
        .map_err(|error| format!("want {want}: start byte {start}: {error}"))?;
    for entry in result_files(files) {
        let result =
            decode_validated(&entry.1).map_err(|error| format!("decode {}: {error}", entry.0))?;
        if result.terminal_diagnostics.iter().any(|diagnostic| {
            diagnostic.tool_id == tool_id
                && diagnostic.path == path
                && diagnostic.start_byte == Some(start_byte)
        }) {
            return Ok(true);
        }
    }
    Ok(false)
}

fn findings_on(files: &[(String, Vec<u8>)], want: &str) -> Result<usize, String> {
    let (tool_id, path) = want
        .split_once(':')
        .ok_or_else(|| format!("want {want} is not tool:path"))?;
    let mut count = 0_usize;
    for entry in result_files(files) {
        let result =
            decode_validated(&entry.1).map_err(|error| format!("decode {}: {error}", entry.0))?;
        let found = result
            .terminal_diagnostics
            .iter()
            .filter(|diagnostic| diagnostic.tool_id == tool_id && diagnostic.path == path)
            .count();
        count = count.saturating_add(found);
    }
    Ok(count)
}

fn reported_paths(
    files: &[(String, Vec<u8>)],
    wants: &[String],
    want: &str,
) -> Result<Option<BTreeSet<String>>, String> {
    let (scope, _) = want
        .split_once(':')
        .ok_or_else(|| format!("want {want} is not tool:path"))?;
    let (tool_id, capability) = tool_and_capability(scope);
    let wanted: BTreeSet<&str> = wants
        .iter()
        .filter_map(|other| other.strip_prefix('@')?.split_once(':'))
        .filter(|&(other, _)| other == scope)
        .map(|(_, path)| path)
        .collect();
    let mut paths = BTreeSet::new();
    for entry in result_files(files) {
        let result =
            decode_validated(&entry.1).map_err(|error| format!("decode {}: {error}", entry.0))?;
        if !in_scope(&result, capability) {
            continue;
        }
        paths.extend(
            result
                .initial_diagnostics
                .into_iter()
                .filter(|diagnostic| diagnostic.tool_id == tool_id)
                .map(|diagnostic| diagnostic.path),
        );
    }
    let only_wanted = paths.iter().map(String::as_str).eq(wanted);
    Ok((!only_wanted).then_some(paths))
}

fn tools_without_findings(
    files: &[(String, Vec<u8>)],
    want: &str,
) -> Result<Option<BTreeSet<String>>, String> {
    let (scope, path) = want
        .split_once(':')
        .ok_or_else(|| format!("want {want} is not tool:path"))?;
    let (tool_id, capability) = tool_and_capability(scope);
    let mut tools = BTreeSet::new();
    for entry in result_files(files) {
        let result =
            decode_validated(&entry.1).map_err(|error| format!("decode {}: {error}", entry.0))?;
        if !in_scope(&result, capability) {
            continue;
        }
        let found: BTreeSet<&str> = result
            .initial_diagnostics
            .iter()
            .filter(|diagnostic| diagnostic.path == path)
            .map(|diagnostic| diagnostic.tool_id.as_str())
            .collect();
        let changed = result.replacements.iter().any(|edits| edits.path == path);
        tools.extend(
            result
                .stages
                .iter()
                .filter(|stage| {
                    !changed
                        && !found.contains(stage.tool_id.as_str())
                        && stage.source_paths.iter().any(|source| source == path)
                })
                .map(|stage| stage.tool_id.clone()),
        );
    }
    Ok((!tools.contains(tool_id)).then_some(tools))
}

fn tool_and_capability(scope: &str) -> (&str, Option<&str>) {
    scope
        .split_once('/')
        .map_or((scope, None), |(tool_id, capability)| {
            (tool_id, Some(capability))
        })
}

fn in_scope(result: &QualityResult, capability: Option<&str>) -> bool {
    capability.is_none_or(|wanted| {
        Capability::try_from(result.capability).is_ok_and(|ran| {
            ran.as_str_name()
                .strip_prefix("CAPABILITY_")
                .is_some_and(|name| name.eq_ignore_ascii_case(wanted))
        })
    })
}

fn result_files(files: &[(String, Vec<u8>)]) -> impl Iterator<Item = &(String, Vec<u8>)> {
    files
        .iter()
        .filter(|entry| Path::new(&entry.0).extension() == Some(OsStr::new("pb")))
}
