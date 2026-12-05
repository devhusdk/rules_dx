//! Checks the quality results a conformance subject produced.

use std::{env, fs, path::Path};

/// One diagnostic reported by a quality run.
struct Finding {
    /// Path of the file the diagnostic is about.
    path: String,
    /// Rule that produced the diagnostic.
    rule: String,
    /// Byte offset of the diagnostic within the file.
    start: Option<u64>,
}

/// Checks the `.pb` quality results listed in `key` against `mode`.
///
/// # Errors
///
/// Returns a message when a result cannot be read or decoded, when `key`
/// lists no result, or when the findings do not match what `mode` expects.
#[inline]
pub fn check(mode: &str, key: &str, text: &str) -> Result<(), String> {
    let mut findings = Vec::new();
    let mut changed = Vec::new();
    let mut saw_result = false;
    for entry in key.split(' ').filter(|entry| {
        Path::new(entry)
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("pb"))
    }) {
        let path = dx_testing::rlocation(entry)
            .map_err(|error| format!("result {entry} must resolve from runfiles: {error}"))?;
        let bytes = fs::read(&path)
            .map_err(|error| format!("result {} must be readable: {error}", path.display()))?;
        let result = quality_result::decode_validated(&bytes)
            .map_err(|error| format!("result {} must decode: {error}", path.display()))?;
        saw_result = true;
        for diagnostic in result
            .initial_diagnostics
            .iter()
            .chain(&result.terminal_diagnostics)
        {
            findings.push(Finding {
                path: diagnostic.path.clone(),
                rule: diagnostic.rule_id.clone(),
                start: diagnostic.start_byte,
            });
        }
        for original in &result.original_snapshot {
            let same = result.terminal_snapshot.iter().any(|terminal| {
                terminal.path == original.path && terminal.digest == original.digest
            });
            if !same {
                changed.push(original.path.clone());
            }
        }
    }
    if !saw_result {
        return Err(format!("no result file in {key}"));
    }
    let report = || {
        findings
            .iter()
            .map(|finding| format!("{} {} {:?}", finding.rule, finding.path, finding.start))
            .chain(changed.iter().map(|path| format!("changed {path}")))
            .collect::<Vec<_>>()
            .join("\n")
    };
    match mode {
        "lint" | "format" => {
            if findings.is_empty() && changed.is_empty() {
                Ok(())
            } else {
                Err(format!("clean fixture reported:\n{}", report()))
            }
        }
        "lint_error" => lint_error(&findings, text, &report),
        "format_error" => {
            let source = source_file()?;
            let file = source.strip_prefix("_main/").unwrap_or(&source);
            if changed.iter().any(|path| path == file)
                || findings.iter().any(|finding| finding.path == file)
            {
                Ok(())
            } else {
                Err(format!("unformatted {file} not reported in:\n{}", report()))
            }
        }
        other => Err(format!("unknown quality mode {other}")),
    }
}

/// Requires a finding for the `<rule> <line>` pair in `text`.
fn lint_error(findings: &[Finding], text: &str, report: &dyn Fn() -> String) -> Result<(), String> {
    let source = source_file()?;
    let fields: Vec<&str> = text.split(' ').collect();
    let &[rule, line_text] = fields.as_slice() else {
        return Err(format!(
            "DX_CONFORMANCE_TEXT must be '<rule> <line>', got {text:?}"
        ));
    };
    let line: usize = line_text
        .parse()
        .map_err(|error| format!("line {line_text:?} must be a number: {error}"))?;
    let source_path = dx_testing::rlocation(&source)
        .map_err(|error| format!("source {source} must resolve: {error}"))?;
    let bytes = fs::read(&source_path)
        .map_err(|error| format!("source {} must be readable: {error}", source_path.display()))?;
    let file = source.strip_prefix("_main/").unwrap_or(&source);
    let found = findings.iter().any(|finding| {
        finding.rule == rule
            && finding.path == file
            && finding.start.is_some_and(|start| {
                let end = usize::try_from(start)
                    .unwrap_or(usize::MAX)
                    .min(bytes.len());
                bytes
                    .get(..end)
                    .is_some_and(|head| head.split(|byte| *byte == b'\n').count() == line)
            })
    });
    if found {
        Ok(())
    } else {
        Err(format!("missing {rule} at {file}:{line} in:\n{}", report()))
    }
}

fn source_file() -> Result<String, String> {
    env::var("DX_CONFORMANCE_SOURCE")
        .map_err(|error| format!("DX_CONFORMANCE_SOURCE must be set: {error}"))
}
