use std::collections::BTreeMap;
use std::fs;

fn quoted_names(path: &str) -> Result<Vec<String>, String> {
    let text = fs::read_to_string(path).map_err(|e| format!("read {path}: {e}"))?;
    Ok(text
        .lines()
        .filter_map(|line| line.trim().strip_prefix('"'))
        .filter_map(|rest| rest.split('"').next())
        .map(str::to_owned)
        .collect())
}

fn main() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [govet, staticcheck, govet_all, staticcheck_all] = args.as_slice() else {
        return Err(
            "usage: gen <govet tier> <staticcheck tier> <govet strict> <staticcheck strict>"
                .to_owned(),
        );
    };
    let mut analyses = BTreeMap::new();
    for name in quoted_names(govet_all)?
        .into_iter()
        .chain(quoted_names(staticcheck_all)?)
    {
        analyses.insert(name.trim_start_matches('-').to_owned(), false);
    }
    // A "-NAME" entry turns a check off; gopls must say so, since its
    // staticcheck switch otherwise turns on every check.
    for name in quoted_names(govet)?
        .into_iter()
        .chain(quoted_names(staticcheck)?)
    {
        match name.strip_prefix('-') {
            Some(off) => analyses.insert(off.to_owned(), false),
            None => analyses.insert(name, true),
        };
    }
    let tier_names = quoted_names(govet)?.len() + quoted_names(staticcheck)?.len();
    // A tier that lists nothing is the tool default, which gopls already runs.
    if tier_names == 0 {
        println!("{{}}");
        return Ok(());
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
