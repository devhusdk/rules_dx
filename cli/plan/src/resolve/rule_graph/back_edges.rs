use super::QUERY_FLAGS;
use crate::resolve::QueryRunner;
use crate::resolve::query::quote_set;
use crate::resolve::types::KEEP_GOING_PARTIAL;
use alloc::collections::BTreeSet;
use serde::Deserialize;
use std::collections::HashSet;
use std::io::{self, Write as _};
use std::path::Path;

#[derive(Deserialize)]
struct Line {
    rule: Option<RuleLine>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RuleLine {
    name: String,
    #[serde(default)]
    rule_input: Vec<String>,
}

fn rules(stdout: &[u8]) -> impl Iterator<Item = RuleLine> {
    core::str::from_utf8(stdout)
        .unwrap_or_default()
        .lines()
        .filter_map(|line| serde_json::from_str::<Line>(line).ok())
        .filter_map(|line| line.rule)
}

pub(crate) fn back_path_expression(external: &[String]) -> String {
    format!(
        "let x = deps(set({})) in kind('rule', rdeps($x, $x intersect //...) except //...)",
        quote_set(external)
    )
}

pub(crate) fn with_back_edges(
    runner: &dyn QueryRunner,
    argv: &[String],
    cwd: &Path,
    stdout: &mut Vec<u8>,
) -> io::Result<bool> {
    let mut known = HashSet::new();
    let mut external = BTreeSet::new();
    for rule in rules(stdout) {
        external.extend(
            rule.rule_input
                .into_iter()
                .filter(|input| input.starts_with('@')),
        );
        let _fresh = known.insert(rule.name);
    }
    let external: Vec<String> = external
        .into_iter()
        .filter(|label| !known.contains(label))
        .collect();
    if external.is_empty() {
        return Ok(true);
    }
    let mut file = tempfile::NamedTempFile::new()?;
    file.write_all(back_path_expression(&external).as_bytes())?;
    let mut query = argv
        .len()
        .checked_sub(QUERY_FLAGS.len().saturating_add(1))
        .and_then(|end| argv.get(..end))
        .unwrap_or_default()
        .to_vec();
    query.extend(
        QUERY_FLAGS
            .iter()
            .filter(|flag| **flag != "--")
            .map(|flag| (*flag).to_owned()),
    );
    query.push(format!("--query_file={}", file.path().display()));
    let result = runner.run_query(&query, cwd)?;
    if !matches!(result.code, Some(0i32 | KEEP_GOING_PARTIAL)) {
        return Err(io::Error::other(format!(
            "bazel query of external rules that depend on main-repository targets exited with {}: {}",
            result
                .code
                .map_or_else(|| "a signal".to_owned(), |code| code.to_string()),
            String::from_utf8_lossy(&result.stderr).trim()
        )));
    }
    if !stdout.is_empty() && !stdout.ends_with(b"\n") {
        stdout.push(b'\n');
    }
    stdout.extend_from_slice(&result.stdout);
    Ok(result.code == Some(0i32))
}
