use crate::manifests::str_at;
use crate::registries::core_manifests;
use alloc::collections::{BTreeMap, BTreeSet};
use core::fmt::Write as _;
use serde_json::Value;

pub(super) const LOADS_BEGIN: &str = "# BEGIN GENERATED LANG ASPECT LOADS\n";

pub(super) const LOADS_END: &str = "# END GENERATED LANG ASPECT LOADS\n";

pub(super) const EXPORTS_BEGIN: &str = "# BEGIN GENERATED LANG ASPECT EXPORTS\n";

pub(super) const EXPORTS_END: &str = "# END GENERATED LANG ASPECT EXPORTS\n";

pub(super) const SHARDS_BEGIN: &str = "# BEGIN GENERATED LANG SHARD ASPECTS\n";

pub(super) const SHARDS_END: &str = "# END GENERATED LANG SHARD ASPECTS\n";

pub(super) const TABLES_BEGIN: &str = "# BEGIN GENERATED FAMILY TABLES\n";

pub(super) const TABLES_END: &str = "# END GENERATED FAMILY TABLES\n";

pub(super) const TOOLS: (&str, &str) = ("TOOLS", " | ");

pub(super) const SHARD_SPECS: (&str, &str) = ("SHARD_SPECS", " | ");

pub(super) const HOOKS: (&str, &str) = ("HOOKS", " | ");

type Loads = BTreeMap<String, BTreeSet<(String, String)>>;

/// Lists the aspect names of a manifest `aspects` value: a list of names, or an
/// object of capability groups that each hold a list. An absent value (null)
/// lists nothing; any other shape is a manifest error, not an empty list.
pub(super) fn aspect_names(value: &Value) -> Result<Vec<String>, String> {
    let mut names = Vec::new();
    match value {
        Value::Null => {}
        Value::Array(listed) => push_names(&mut names, listed)?,
        Value::Object(groups) => {
            for (group, listed) in groups {
                let listed = listed
                    .as_array()
                    .ok_or_else(|| format!("aspects.{group} is not a list of aspect names"))?;
                push_names(&mut names, listed)?;
            }
        }
        Value::Bool(_) | Value::Number(_) | Value::String(_) => {
            return Err(format!(
                "aspects is {value}, not a list of aspect names or an object of lists"
            ));
        }
    }
    Ok(names)
}

fn push_names(names: &mut Vec<String>, listed: &[Value]) -> Result<(), String> {
    for name in listed {
        names.push(str_at(name, "aspect")?.to_owned());
    }
    Ok(())
}

pub(super) fn is_shard(name: &str) -> bool {
    name.starts_with("real_")
}

fn lang_aspects(manifest: &Value) -> Result<Vec<(String, String)>, String> {
    let mut found = Vec::new();
    for table_key in ["quality", "docs"] {
        let Some(table) = manifest.get(table_key) else {
            continue;
        };
        let label = str_at(&table["bzl"], "bzl")?;
        for name in aspect_names(&table["aspects"])? {
            found.push((label.to_owned(), name));
        }
    }
    Ok(found)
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
        let Some(quality) = manifest.get("quality") else {
            continue;
        };
        if quality
            .get("aspects")
            .is_some_and(|aspects| !aspects.is_null())
        {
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

pub(super) fn table_symbols(
    files: &BTreeSet<String>,
    tables: &[(&str, &str)],
) -> Result<Loads, String> {
    let mut found = BTreeMap::new();
    let mut owners: BTreeMap<String, &str> = BTreeMap::new();
    for label in files {
        let prefix = table_prefix(label)?;
        if let Some(other) = owners.insert(prefix.clone(), label) {
            return Err(format!(
                "{other} and {label} share the table prefix {prefix}"
            ));
        }
        let symbols = tables
            .iter()
            .map(|entry| (format!("{prefix}{}", entry.0), entry.0.to_owned()))
            .collect();
        let _previous = found.insert(label.clone(), symbols);
    }
    Ok(found)
}

fn table_unions(files: &BTreeSet<String>, tables: &[(&str, &str)]) -> Result<String, String> {
    let mut text = String::new();
    for entry in tables {
        let (table, join) = *entry;
        let parts = files
            .iter()
            .map(|label| table_prefix(label).map(|prefix| format!("{prefix}{table}")))
            .collect::<Result<Vec<_>, _>>()?;
        if parts.is_empty() {
            return Err(format!("no quality file exports {table}"));
        }
        writeln!(text, "_FAMILY_{table} = {}", parts.join(join))
            .map_err(|error| error.to_string())?;
    }
    Ok(text)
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

fn generated_symbol(
    label: &str,
    symbol: &(String, String),
    tables: &[(&str, &str)],
) -> Result<bool, String> {
    let (local, exported) = (&symbol.0, &symbol.1);
    if exported.ends_with("_aspect") && local.strip_prefix('_') == Some(exported.as_str()) {
        return Ok(true);
    }
    if tables.iter().any(|entry| entry.0 == exported) {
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
    let tables = [TOOLS, SHARD_SPECS, HOOKS];
    let files = table_files(manifests.values().chain(&core_rows))?;
    let mut table_loads = table_symbols(&files, &tables)?;
    let mut aspects = BTreeSet::new();
    let mut shard_aspects = BTreeSet::new();
    for manifest in manifests.values().chain(&core_rows) {
        aspects.extend(lang_aspects(manifest)?);
        if let Some(groups) = manifest
            .get("quality")
            .and_then(|quality| quality.get("aspects"))
            .filter(|groups| groups.is_object())
        {
            shard_aspects.extend(aspect_names(groups)?.into_iter().filter(|n| is_shard(n)));
        }
    }
    let mut by_label: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for aspect in &aspects {
        by_label.entry(&aspect.0).or_default().push(&aspect.1);
    }
    let (_, current_loads, _) = split_block(current, LOADS_BEGIN, LOADS_END)?;
    let mut loads = Loads::new();
    for (label, symbols) in parse_loads(current_loads)? {
        for symbol in symbols {
            if !generated_symbol(&label, &symbol, &tables)? {
                let _previous = loads.entry(label.clone()).or_default().insert(symbol);
            }
        }
    }
    for (label, names) in &by_label {
        let symbols = loads.entry((*label).to_owned()).or_default();
        symbols.extend(table_loads.remove(*label).unwrap_or_default());
        symbols.extend(names.iter().map(|n| (format!("_{n}"), (*n).to_owned())));
    }
    if let Some(label) = table_loads.keys().next() {
        return Err(format!("{label} names no aspect"));
    }
    let load_text = load_lines(&loads);
    let export_lines: Vec<String> = aspects
        .iter()
        .map(|aspect| format!("{0} = _{0}", aspect.1))
        .collect();
    let exports = format!("{}\n", export_lines.join("\n\n"));
    let mut shards = String::from("_SHARD_ASPECTS = {\n");
    for name in &shard_aspects {
        let shard = name
            .strip_suffix("_aspect")
            .ok_or_else(|| format!("{name}: aspect names end in _aspect"))?;
        writeln!(shards, "    \"{shard}\": _{name},").map_err(|error| error.to_string())?;
    }
    shards.push_str("}\n");
    let with_loads = splice(current, LOADS_BEGIN, LOADS_END, &load_text)?;
    let with_exports = splice(&with_loads, EXPORTS_BEGIN, EXPORTS_END, &exports)?;
    let with_tables = splice(
        &with_exports,
        TABLES_BEGIN,
        TABLES_END,
        &table_unions(&files, &tables)?,
    )?;
    splice(&with_tables, SHARDS_BEGIN, SHARDS_END, &shards)
}
