//! The crate.
use std::collections::BTreeMap;
use std::env;
use std::fs;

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
    let [govet, staticcheck] = args.as_slice() else {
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
    println!("{{");
    println!("  \"ui.diagnostic.staticcheck\": true,");
    println!("  \"ui.diagnostic.analyses\": {{");
    let last = analyses.len() - 1;
    for (i, (name, on)) in analyses.iter().enumerate() {
        let comma = if i == last { "" } else { "," };
        println!("    \"{name}\": {on}{comma}");
    }
    println!("  }}");
    println!("}}");
    Ok(())
}
