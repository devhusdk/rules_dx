use crate::manifests::str_at;
use crate::registries::core_manifests;
use alloc::collections::{BTreeMap, BTreeSet};
use serde_json::Value;

fn rules_dx_label(bzl: &str) -> String {
    format!("@rules_dx//{bzl}")
}

pub(super) const LOADS_BEGIN: &str = "# BEGIN GENERATED LANG ASPECT LOADS\n";

pub(super) const LOADS_END: &str = "# END GENERATED LANG ASPECT LOADS\n";

pub(super) const EXPORTS_BEGIN: &str = "# BEGIN GENERATED DOCS ASPECT EXPORTS\n";

pub(super) const EXPORTS_END: &str = "# END GENERATED DOCS ASPECT EXPORTS\n";

pub(super) const TABLES_BEGIN: &str = "# BEGIN GENERATED FAMILY TABLES\n";

pub(super) const TABLES_END: &str = "# END GENERATED FAMILY TABLES\n";

pub(super) const MEMBER: &str = "MEMBER";

type Loads = BTreeMap<String, BTreeSet<(String, String)>>;

fn docs_aspects(manifest: &Value) -> Result<Vec<(String, String)>, String> {
    let Some(docs) = manifest.get("docs") else {
        return Ok(Vec::new());
    };
    let label = str_at(&docs["bzl"], "docs.bzl")?;
    docs["aspects"]
        .as_array()
        .ok_or_else(|| format!("{label}: docs.aspects is not a list of aspect names"))?
        .iter()
        .map(|name| Ok((label.to_owned(), str_at(name, "docs aspect")?.to_owned())))
        .collect()
}

fn split_block<'text>(
    text: &'text str,
    begin: &str,
    end: &str,
) -> Result<(&'text str, &'text str, &'text str), String> {
    let start = text
        .find(begin)
        .ok_or_else(|| format!("missing {begin:?}"))?
        .saturating_add(begin.len());
    let stop = text.find(end).ok_or_else(|| format!("missing {end:?}"))?;
    match (text.get(..start), text.get(start..stop), text.get(stop..)) {
        (Some(head), Some(block), Some(tail)) => Ok((head, block, tail)),
        _ => Err(format!("{begin:?} must come before {end:?}")),
    }
}

pub(super) fn splice(text: &str, begin: &str, end: &str, body: &str) -> Result<String, String> {
    let (head, _, tail) = split_block(text, begin, end)?;
    Ok(format!("{head}{body}{tail}"))
}

fn table_files<'manifest>(
    manifests: impl IntoIterator<Item = &'manifest Value>,
) -> Result<BTreeSet<String>, String> {
    let mut found = BTreeSet::new();
    for manifest in manifests {
        if let Some(quality) = manifest.get("quality") {
            let _previous = found.insert(str_at(&quality["bzl"], "quality.bzl")?.to_owned());
        }
    }
    Ok(found)
}

fn table_prefix(label: &str) -> Result<String, String> {
    let stem = label
        .rsplit(['/', ':'])
        .next()
        .and_then(|file| file.strip_suffix(".bzl"))
        .ok_or_else(|| format!("{label}: quality.bzl is not a .bzl file"))?;
    Ok(format!("_{}_", stem.to_uppercase()))
}

pub(super) fn table_symbols(files: &BTreeSet<String>) -> Result<Loads, String> {
    let mut found = BTreeMap::new();
    let mut owners: BTreeMap<String, &str> = BTreeMap::new();
    for label in files {
        let prefix = table_prefix(label)?;
        if let Some(other) = owners.insert(prefix.clone(), label) {
            return Err(format!(
                "{other} and {label} share the table prefix {prefix}"
            ));
        }
        let symbols = BTreeSet::from([(format!("{prefix}{MEMBER}"), MEMBER.to_owned())]);
        let _previous = found.insert(label.clone(), symbols);
    }
    Ok(found)
}

fn family_members(files: &BTreeSet<String>) -> Result<String, String> {
    let members = files
        .iter()
        .map(|label| {
            table_prefix(label)
                .map(|prefix| format!("    \"{}\": {prefix}{MEMBER},\n", rules_dx_label(label)))
        })
        .collect::<Result<Vec<_>, _>>()?;
    if members.is_empty() {
        return Err(format!("no quality file exports {MEMBER}"));
    }
    Ok(format!("FAMILY_MEMBERS = {{\n{}}}\n", members.concat()))
}

pub(super) fn load_lines(loads: &Loads) -> String {
    let mut rows: Vec<_> = loads.iter().collect();
    rows.sort_by(|left, right| left.0.split_once(':').cmp(&right.0.split_once(':')));
    rows.into_iter()
        .map(|(label, symbols)| {
            let (plain, aliased): (Vec<_>, Vec<_>) =
                symbols.iter().partition(|symbol| symbol.0 == symbol.1);
            let names: Vec<String> = plain
                .iter()
                .map(|symbol| format!("\"{}\"", symbol.0))
                .chain(
                    aliased
                        .iter()
                        .map(|symbol| format!("{} = \"{}\"", symbol.0, symbol.1)),
                )
                .collect();
            format!("load(\"//{label}\", {})\n", names.join(", "))
        })
        .collect::<Vec<_>>()
        .concat()
}

pub(super) fn parse_loads(block: &str) -> Result<Loads, String> {
    let mut loads = Loads::new();
    for line in block.lines() {
        let (label, args) = line
            .strip_prefix("load(\"//")
            .and_then(|rest| rest.strip_suffix(')'))
            .and_then(|rest| rest.split_once("\", "))
            .ok_or_else(|| format!("{line:?} is not a one-line load of a //label"))?;
        let symbols = loads.entry(label.to_owned()).or_default();
        for arg in args.split(", ") {
            let (local, quoted) = match arg.split_once(" = ") {
                Some((local, quoted)) => (Some(local), quoted),
                None => (None, arg),
            };
            let exported = quoted
                .strip_prefix('"')
                .and_then(|name| name.strip_suffix('"'))
                .ok_or_else(|| format!("{line:?}: {arg:?} is not a load symbol"))?;
            let _previous =
                symbols.insert((local.unwrap_or(exported).to_owned(), exported.to_owned()));
        }
    }
    Ok(loads)
}

fn generated_symbol(label: &str, symbol: &(String, String)) -> Result<bool, String> {
    let (local, exported) = (&symbol.0, &symbol.1);
    if exported.ends_with("_docs_aspect") && local.strip_prefix('_') == Some(exported.as_str()) {
        return Ok(true);
    }
    if exported == MEMBER {
        return Ok(*local == format!("{}{exported}", table_prefix(label)?));
    }
    Ok(false)
}

pub(super) fn all_languages_bzl(
    manifests: &BTreeMap<String, Value>,
    core: &Value,
    current: &str,
) -> Result<String, String> {
    let core_rows = core_manifests(core)?;
    let files = table_files(manifests.values().chain(&core_rows))?;
    let mut aspects = BTreeSet::new();
    for manifest in manifests.values().chain(&core_rows) {
        aspects.extend(docs_aspects(manifest)?);
    }
    let (_, current_loads, _) = split_block(current, LOADS_BEGIN, LOADS_END)?;
    let mut loads = Loads::new();
    for (label, symbols) in parse_loads(current_loads)? {
        for symbol in symbols {
            if !generated_symbol(&label, &symbol)? {
                let _previous = loads.entry(label.clone()).or_default().insert(symbol);
            }
        }
    }
    for (label, symbols) in table_symbols(&files)? {
        loads.entry(label).or_default().extend(symbols);
    }
    for aspect in &aspects {
        let _previous = loads
            .entry(aspect.0.clone())
            .or_default()
            .insert((format!("_{}", aspect.1), aspect.1.clone()));
    }
    let export_lines: Vec<String> = aspects
        .iter()
        .map(|aspect| format!("{0} = _{0}", aspect.1))
        .collect();
    let exports = format!("{}\n", export_lines.join("\n\n"));
    let with_loads = splice(current, LOADS_BEGIN, LOADS_END, &load_lines(&loads))?;
    let with_exports = splice(&with_loads, EXPORTS_BEGIN, EXPORTS_END, &exports)?;
    splice(
        &with_exports,
        TABLES_BEGIN,
        TABLES_END,
        &family_members(&files)?,
    )
}
