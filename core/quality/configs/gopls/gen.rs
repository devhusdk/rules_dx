//! The crate.
extern crate alloc;

use alloc::collections::BTreeMap;
use std::env;
use std::fs;
use std::io::{self, Write as _};

fn quoted_names(path: &str) -> Result<Vec<String>, String> {
    let text = fs::read_to_string(path).map_err(|error| format!("read {path}: {error}"))?;
    Ok(text
        .lines()
        .filter_map(|line| line.trim().strip_prefix('"'))
        .filter_map(|rest| rest.split('"').next())
        .map(str::to_owned)
        .collect())
}

fn main() -> Result<(), String> {
    let args: Vec<String> = env::args().skip(1).collect();
    let (Some(govet), Some(staticcheck), None) = (args.first(), args.get(1), args.get(2)) else {
        return Err("usage: gen <govet config> <staticcheck config>".to_owned());
    };
    let mut analyses = BTreeMap::new();
    for name in quoted_names(govet)?
        .into_iter()
        .chain(quoted_names(staticcheck)?)
    {
        let _unused1 = match name.strip_prefix('-') {
            Some(off) => analyses.insert(off.to_owned(), false),
            None => analyses.insert(name, true),
        };
    }
    let entries: Vec<String> = analyses
        .iter()
        .map(|entry| format!("    \"{}\": {}", entry.0, entry.1))
        .collect();
    let document = format!(
        "{{\n  \"ui.diagnostic.staticcheck\": true,\n  \"ui.diagnostic.analyses\": {{\n{}\n  }}\n}}\n",
        entries.join(",\n")
    );
    io::stdout()
        .write_all(document.as_bytes())
        .map_err(|error| format!("write stdout: {error}"))
}
