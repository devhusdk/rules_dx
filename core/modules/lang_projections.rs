extern crate alloc;

use alloc::collections::{BTreeMap, BTreeSet};
use core::fmt::Write as _;
use core::iter;
use std::env;
use std::ffi::OsString;
use std::fs;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use serde_json::{Map, Value};

const CORE_FAMILY_KEYS: [&str; 3] = ["owner", "classes", "defaults"];

const NON_LANGUAGE: [&str; 1] = ["appimage"];

const REFRESH: &str = "Generated from every <lang>/lang.json by //core/modules:lang_projections; refresh with `bazel run //core/modules:update_lang_projections`.";

const KINDS: [&str; 13] = [
    "all_languages.bzl",
    "all_languages_src",
    "conformance_quality.bzl",
    "core_aspects",
    "ecosystems_languages.json",
    "families_languages.json",
    "langs.bzl",
    "lock_registry.bzl",
    "lock_registry.json",
    "quality_members.bzl",
    "platforms.bzl",
    "platforms.rs",
    "platforms_json",
];

const TOOLCHAINS_PREFIX: &str = "toolchains/";

const PLATFORMS_REFRESH: &str = "Generated from platforms/platforms.json by //core/modules:lang_projections; refresh with `bazel run //core/modules:update_lang_projections`.";

const LOADS_BEGIN: &str = "# BEGIN GENERATED LANG ASPECT LOADS\n";
const LOADS_END: &str = "# END GENERATED LANG ASPECT LOADS\n";
const EXPORTS_BEGIN: &str = "# BEGIN GENERATED LANG ASPECT EXPORTS\n";
const EXPORTS_END: &str = "# END GENERATED LANG ASPECT EXPORTS\n";
const SHARDS_BEGIN: &str = "# BEGIN GENERATED LANG SHARD ASPECTS\n";
const SHARDS_END: &str = "# END GENERATED LANG SHARD ASPECTS\n";
const TABLES_BEGIN: &str = "# BEGIN GENERATED FAMILY TABLES\n";
const TABLES_END: &str = "# END GENERATED FAMILY TABLES\n";

const TOOLS: (&str, &str) = ("TOOLS", " | ");
const SHARD_SPECS: (&str, &str) = ("SHARD_SPECS", " | ");
const HOOKS: (&str, &str) = ("HOOKS", " | ");

type Loads = BTreeMap<String, BTreeSet<(String, String)>>;

#[derive(Debug, PartialEq)]
struct QualityMember {
    bzl: String,
    capabilities: BTreeSet<String>,
    id: String,
    member: String,
}

struct PlatformTable {
    cpu_constraints: Value,
    emulated_by: Map<String, Value>,
    host: Vec<String>,
    os_constraints: Value,
    platforms: Map<String, Value>,
    supported: Vec<String>,
}

struct ToolchainRow {
    exec: Option<Vec<String>>,
    exec_key: Option<String>,
    name: String,
    settings: Vec<String>,
    target: Option<Vec<String>>,
    target_key: Option<String>,
    toolchain: String,
    toolchain_type: String,
    variant_settings: usize,
}

struct VariantValue {
    constraints: Vec<String>,
    name: String,
    settings: Vec<String>,
}

struct VariantAxis {
    name: String,
    values: Vec<VariantValue>,
}

struct ToolchainKind {
    all_pairs: bool,
    axes: Vec<VariantAxis>,
    bare: String,
    cross: Vec<(String, String)>,
    label: String,
    libc: Vec<String>,
    os_constraints: BTreeMap<String, Vec<String>>,
    platform_constraints: BTreeMap<String, Vec<String>>,
    platforms: Option<Vec<String>>,
    prefix: String,
    settings: Vec<String>,
    side: &'static str,
    target: String,
    toolchain_type: String,
}

struct Cell<'cell> {
    exec: &'cell str,
    libc: Option<&'cell str>,
    target: &'cell str,
}

#[derive(Default)]
struct CellShape<'row> {
    derived: bool,
    exec: Option<Vec<String>>,
    exec_extra: Vec<String>,
    exec_shaped: Option<&'row Value>,
    extra_constraints: Vec<String>,
    parts: Vec<String>,
    shaped: Option<&'row Value>,
    target: Option<Vec<String>>,
}

fn read_manifest(path: &Path) -> Result<Value, String> {
    let text = fs::read_to_string(path).map_err(|error| format!("{}: {error}", path.display()))?;
    serde_json::from_str(&text).map_err(|error| format!("{}: {error}", path.display()))
}

fn manifests(paths: &[PathBuf]) -> Result<BTreeMap<String, Value>, String> {
    let mut found = BTreeMap::new();
    for path in paths {
        let dir = path
            .parent()
            .and_then(Path::file_name)
            .and_then(|name| name.to_str())
            .ok_or_else(|| format!("{}: no language directory", path.display()))?;
        if NON_LANGUAGE.contains(&dir) {
            continue;
        }
        let _previous = found.insert(dir.to_owned(), read_manifest(path)?);
    }
    Ok(found)
}

fn str_at<'text>(value: &'text Value, what: &str) -> Result<&'text str, String> {
    value
        .as_str()
        .ok_or_else(|| format!("{what} is not a string"))
}

fn pretty(value: &Value) -> Result<String, String> {
    let mut text = serde_json::to_string_pretty(value).map_err(|error| error.to_string())?;
    text.push('\n');
    Ok(text)
}

fn core_families(core: &Value) -> Result<Map<String, Value>, String> {
    let rows = core["quality"]
        .as_array()
        .ok_or("core_aspects quality is not a list")?;
    let mut families = Map::new();
    for row in rows {
        let Some(family_value) = row.get("family") else {
            if row.get("aspects").is_none_or(Value::is_null) {
                return Err(format!(
                    "core_aspects row {} names no family or aspects",
                    row["bzl"]
                ));
            }
            let marked = ["file_extensions", "file_names"].iter().any(|key| {
                row.get(key)
                    .and_then(Value::as_array)
                    .is_some_and(|marks| !marks.is_empty())
            });
            if !marked {
                return Err(format!(
                    "core_aspects row {} names no family or file marks",
                    row["bzl"]
                ));
            }
            continue;
        };
        let family = str_at(family_value, "core_aspects family")?;
        let mut entry = Map::new();
        for key in CORE_FAMILY_KEYS {
            if let Some(value) = row.get(key) {
                let _previous = entry.insert(key.to_owned(), value.clone());
            }
        }
        if !entry.contains_key("owner") || !entry.contains_key("classes") {
            return Err(format!(
                "core_aspects family {family} needs an owner and classes"
            ));
        }
        if families
            .insert(family.to_owned(), Value::Object(entry))
            .is_some()
        {
            return Err(format!("core_aspects family {family} is listed twice"));
        }
    }
    Ok(families)
}

fn json_decode_line(name: &str, value: &Value) -> Result<String, String> {
    let body = serde_json::to_string_pretty(value).map_err(|error| error.to_string())?;
    if body.contains('\\') || body.contains("\"\"\"") {
        return Err("langs.bzl cannot embed escapes or triple quotes".to_owned());
    }
    Ok(format!("{name} = json.decode(\"\"\"{body}\"\"\")\n"))
}

fn langs_bzl(manifests: &BTreeMap<String, Value>, core: &Value) -> Result<String, String> {
    let mut langs = Map::new();
    for manifest in manifests.values() {
        let mut language = manifest.clone();
        let object = language
            .as_object_mut()
            .ok_or("lang.json is not an object")?;
        let _previous_1 = object.remove("$schema");
        let name = object
            .get("name")
            .and_then(Value::as_str)
            .ok_or("lang.json has no name")?
            .to_owned();
        let _previous_2 = langs.insert(name, language);
    }
    let langs_line = json_decode_line("LANGS", &Value::Object(langs))?;
    let core_line = json_decode_line("CORE_FAMILIES", &Value::Object(core_families(core)?))?;
    Ok(format!(
        "\"\"\"{REFRESH}\"\"\"\n\nvisibility([\"//core/...\", \"//ruby/...\", \"//tools/...\"])\n\n{langs_line}\n{core_line}"
    ))
}

fn lock_registry_entries(manifests: &BTreeMap<String, Value>) -> Result<Vec<Value>, String> {
    let mut entries = BTreeMap::new();
    for manifest in manifests.values() {
        let hubs = manifest
            .get("setup")
            .and_then(|setup| setup.get("hubs"))
            .and_then(Value::as_array);
        for hub in hubs.into_iter().flatten() {
            if hub["lock"].is_null() {
                continue;
            }
            let ecosystem = str_at(&hub["ecosystem"], "setup.hubs ecosystem")?.to_owned();
            let _previous = entries.insert(
                ecosystem.clone(),
                serde_json::json!({
                    "ecosystem": ecosystem,
                    "manifest": hub["manifest"],
                    "lock": hub["lock"],
                    "hub": hub["hub"],
                    "imports": hub["imports"],
                    "state": hub["state"],
                }),
            );
        }
    }
    Ok(entries.into_values().collect())
}

fn lock_registry_bzl(entries: &[Value]) -> Result<String, String> {
    let mut text = format!(
        "\"\"\"{REFRESH}\"\"\"\n\nvisibility([\"//core/...\", \"//deploy/...\", \"//elixir/...\", \"//julia/...\", \"//python/...\", \"//tools/...\"])\n\nLOCK_REGISTRY = {{\n"
    );
    for entry in entries {
        writeln!(text, "    {}: {{", entry["ecosystem"]).map_err(|error| error.to_string())?;
        for key in ["hub", "imports", "lock", "manifest", "state"] {
            let value = if entry[key].is_null() {
                "None".to_owned()
            } else {
                entry[key].to_string()
            };
            writeln!(text, "        \"{key}\": {value},").map_err(|error| error.to_string())?;
        }
        text.push_str("    },\n");
    }
    text.push_str("}\n");
    Ok(text)
}

fn lock_registry_json(entries: &[Value]) -> Result<String, String> {
    let mut rows = entries.to_vec();
    for entry in &mut rows {
        if let Some(object) = entry.as_object_mut() {
            let _previous = object.remove("state");
        }
    }
    pretty(&Value::Array(rows))
}

fn by_name(mut rows: Vec<(String, Value)>) -> Vec<Value> {
    rows.sort_by(|left, right| left.0.cmp(&right.0));
    rows.into_iter().map(|(_, row)| row).collect()
}

fn languages_table(rows: Vec<(String, Value)>) -> Result<String, String> {
    pretty(&serde_json::json!({ "languages": by_name(rows) }))
}

fn ecosystems_languages_json(manifests: &BTreeMap<String, Value>) -> Result<String, String> {
    let mut rows = Vec::new();
    for manifest in manifests.values() {
        if manifest["depcheck"].is_null() {
            continue;
        }
        rows.push((
            str_at(&manifest["name"], "name")?.to_owned(),
            serde_json::json!({
                "name": manifest["name"],
                "depcheck": manifest["depcheck"],
                "semver": manifest["semver"],
                "ecosystems": manifest["ecosystems"],
            }),
        ));
    }
    languages_table(rows)
}

fn core_manifests(core: &Value) -> Result<Vec<Value>, String> {
    let mut found = Vec::new();
    for key in ["quality", "docs"] {
        let rows = core[key]
            .as_array()
            .ok_or_else(|| format!("core_aspects {key} is not a list"))?;
        found.extend(rows.iter().map(|row| serde_json::json!({ key: row })));
    }
    Ok(found)
}

fn families_languages_json(
    manifests: &BTreeMap<String, Value>,
    core: &Value,
) -> Result<String, String> {
    let mut rows = Vec::new();
    for manifest in manifests.values() {
        let mut row = Map::new();
        let _previous_1 = row.insert("name".to_owned(), manifest["name"].clone());
        for key in ["quality", "docs", "setup", "commands"] {
            if !manifest[key].is_null() {
                let _previous_2 = row.insert(key.to_owned(), manifest[key].clone());
            }
        }
        if row.len() > 1 {
            for key in ["platforms", "manifests", "lockfiles", "pins"] {
                if !manifest[key].is_null() {
                    let _previous_3 = row.insert(key.to_owned(), manifest[key].clone());
                }
            }
            rows.push((
                str_at(&manifest["name"], "name")?.to_owned(),
                Value::Object(row),
            ));
        }
    }
    pretty(&serde_json::json!({ "core": core, "languages": by_name(rows) }))
}

fn aspect_names(value: &Value) -> Result<Vec<String>, String> {
    let items: Vec<&Value> = value.as_array().map_or_else(
        || {
            value.as_object().map_or_else(Vec::new, |groups| {
                groups
                    .values()
                    .flat_map(|group| group.as_array().into_iter().flatten())
                    .collect()
            })
        },
        |listed| listed.iter().collect(),
    );
    items
        .into_iter()
        .map(|name| str_at(name, "aspect").map(str::to_owned))
        .collect()
}

fn is_shard(name: &str) -> bool {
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

fn splice(text: &str, begin: &str, end: &str, body: &str) -> Result<String, String> {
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

fn table_symbols(files: &BTreeSet<String>, tables: &[(&str, &str)]) -> Result<Loads, String> {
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

fn load_lines(loads: &Loads) -> String {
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

fn parse_loads(block: &str) -> Result<Loads, String> {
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

fn all_languages_bzl(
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

fn conformance_quality_bzl(manifests: &BTreeMap<String, Value>) -> Result<String, String> {
    let mut loads: BTreeMap<(String, String), BTreeSet<String>> = BTreeMap::new();
    let mut subjects = Vec::new();
    for (lang, manifest) in manifests {
        let quality = &manifest["quality"];
        let mut kinds = Vec::new();
        for kind in ["format", "lint"] {
            let Some(listed) = quality
                .get("aspects")
                .and_then(|aspects| aspects.get(kind))
                .filter(|names| names.is_array())
            else {
                continue;
            };
            let names: Vec<String> = aspect_names(listed)?
                .into_iter()
                .filter(|n| is_shard(n))
                .collect();
            if names.is_empty() {
                continue;
            }
            let label = str_at(&quality["bzl"], "quality.bzl")?;
            let (package, file) = label
                .split_once(':')
                .ok_or_else(|| format!("{label}: quality.bzl is not package:file"))?;
            loads
                .entry((package.to_owned(), file.to_owned()))
                .or_default()
                .extend(names.iter().cloned());
            kinds.push((kind, names));
        }
        if !kinds.is_empty() {
            subjects.push((lang, kinds));
        }
    }
    let _previous = loads
        .entry((
            "core/quality/testdata".to_owned(),
            "config_subject.bzl".to_owned(),
        ))
        .or_default()
        .insert("config_subject_rule".to_owned());
    let mut text = format!("\"\"\"{REFRESH}\"\"\"\n\n");
    for (key, symbols) in &loads {
        let quoted: Vec<String> = symbols.iter().map(|name| format!("\"{name}\"")).collect();
        writeln!(
            text,
            "load(\"//{}:{}\", {})",
            key.0,
            key.1,
            quoted.join(", ")
        )
        .map_err(|error| error.to_string())?;
    }
    for subject in &subjects {
        let lang = subject.0;
        for entry in &subject.1 {
            let kind = entry.0;
            write!(
                text,
                "\n{lang}_{kind}_subject = config_subject_rule([{}])\n",
                entry.1.join(", ")
            )
            .map_err(|error| error.to_string())?;
        }
    }
    text.push_str("\nQUALITY_SUBJECTS = {\n");
    for subject in &subjects {
        let lang = subject.0;
        writeln!(text, "    \"{lang}\": {{").map_err(|error| error.to_string())?;
        for entry in &subject.1 {
            let kind = entry.0;
            writeln!(text, "        \"{kind}\": {lang}_{kind}_subject,")
                .map_err(|error| error.to_string())?;
        }
        text.push_str("    },\n");
    }
    text.push_str("}\n");
    Ok(text)
}

fn rules_dx_label(bzl: &str) -> String {
    format!("@rules_dx//{bzl}")
}

fn quality_rows(
    manifests: &BTreeMap<String, Value>,
    core: &Value,
) -> Result<Vec<QualityMember>, String> {
    let mut rows = Vec::new();
    for manifest in manifests.values() {
        let quality = &manifest["quality"];
        if quality.is_null() {
            continue;
        }
        let name = str_at(&manifest["name"], "name")?;
        let mut ids = vec![name];
        if !quality["family"].is_null() {
            ids.push(str_at(&quality["family"], "quality family")?);
        }
        for id in ids {
            rows.push((id.to_owned(), quality));
        }
    }
    let core_rows = core["quality"]
        .as_array()
        .ok_or("core_aspects quality is not a list")?;
    let mut tool_members = Vec::new();
    for row in core_rows {
        if !row["family"].is_null() {
            rows.push((
                str_at(&row["family"], "core_aspects family")?.to_owned(),
                row,
            ));
            continue;
        }
        if let Some(tool) = row_tool(row)? {
            tool_members.push(QualityMember {
                member: format!("{}_MEMBER", tool.to_uppercase()),
                id: tool,
                bzl: rules_dx_label(str_at(&row["bzl"], "bzl")?),
                capabilities: shard_capabilities(row)?,
            });
        }
    }
    let mut capabilities: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for manifest in manifests.values() {
        add_capabilities(&mut capabilities, &manifest["quality"])?;
    }
    for row in core_rows {
        if row["family"].is_null() && row_tool(row)?.is_some() {
            continue;
        }
        add_capabilities(&mut capabilities, row)?;
    }
    let mut members = rows
        .into_iter()
        .map(|(id, row)| {
            let bzl = rules_dx_label(str_at(&row["bzl"], "bzl")?);
            let bzl_capabilities = capabilities.get(&bzl).cloned().unwrap_or_default();
            Ok(QualityMember {
                id,
                bzl,
                member: "MEMBER".to_owned(),
                capabilities: bzl_capabilities,
            })
        })
        .collect::<Result<Vec<_>, String>>()?;
    members.extend(tool_members);
    Ok(members)
}

fn row_tool(row: &Value) -> Result<Option<String>, String> {
    let tools = row["tools"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default();
    if tools.len() > 1 {
        return Err(format!(
            "core_aspects row {} names more than one tool",
            row["bzl"]
        ));
    }
    tools
        .first()
        .map(|tool| str_at(tool, "core_aspects tool").map(str::to_owned))
        .transpose()
}

fn shard_capabilities(row: &Value) -> Result<BTreeSet<String>, String> {
    let mut capabilities = BTreeMap::new();
    add_capabilities(&mut capabilities, row)?;
    Ok(capabilities.into_values().flatten().collect())
}

fn add_capabilities(
    capabilities: &mut BTreeMap<String, BTreeSet<String>>,
    row: &Value,
) -> Result<(), String> {
    if row.is_null() {
        return Ok(());
    }
    let entry = capabilities
        .entry(rules_dx_label(str_at(&row["bzl"], "bzl")?))
        .or_default();
    if let Some(groups) = row["aspects"].as_object() {
        for (capability, names) in groups {
            if aspect_names(names)?.iter().any(|name| is_shard(name)) {
                let _previous = entry.insert(capability.clone());
            }
        }
    }
    Ok(())
}

fn quality_members_bzl(
    manifests: &BTreeMap<String, Value>,
    core: &Value,
) -> Result<String, String> {
    let mut members: BTreeMap<String, QualityMember> = BTreeMap::new();
    for member in quality_rows(manifests, core)? {
        if let Some(other) = members.get(&member.id)
            && (&other.bzl, &other.member) != (&member.bzl, &member.member)
        {
            return Err(format!(
                "quality family {} names both {} and {}",
                member.id, other.bzl, member.bzl
            ));
        }
        let _previous = members.insert(member.id.clone(), member);
    }
    let mut text =
        format!("\"\"\"{REFRESH}\"\"\"\n\nvisibility([\"//core/...\"])\n\nQUALITY_MEMBERS = {{\n");
    for (id, member) in &members {
        let caps: Vec<String> = member
            .capabilities
            .iter()
            .map(|cap| format!("\"{cap}\""))
            .collect();
        let symbol = if member.member == "MEMBER" {
            String::new()
        } else {
            format!(", \"member\": \"{}\"", member.member)
        };
        writeln!(
            text,
            "    \"{id}\": {{\"bzl\": \"{}\", \"capabilities\": [{}]{symbol}}},",
            member.bzl,
            caps.join(", ")
        )
        .map_err(|error| error.to_string())?;
    }
    text.push_str("}\n");
    Ok(text)
}

fn platform_constraints(name: &str, row: &Value, table: &Value) -> Result<Vec<Value>, String> {
    let os = str_at(row.get("os").unwrap_or(&Value::Null), &format!("{name} os"))?;
    let cpu = str_at(
        row.get("cpu").unwrap_or(&Value::Null),
        &format!("{name} cpu"),
    )?;
    let mut constraints = table
        .get("os")
        .and_then(|os_table| os_table.get(os))
        .and_then(Value::as_array)
        .ok_or_else(|| format!("{name}: os {os} is not in the os table"))?
        .clone();
    let cpu_constraint = table
        .get("cpu")
        .and_then(|cpu_table| cpu_table.get(cpu))
        .filter(|constraint| constraint.is_string())
        .ok_or_else(|| format!("{name}: cpu {cpu} is not in the cpu table"))?;
    if !constraints.contains(cpu_constraint) {
        constraints.push(cpu_constraint.clone());
    }
    Ok(constraints)
}

fn platform_table(table: &Value) -> Result<PlatformTable, String> {
    let rows = table["platforms"]
        .as_object()
        .ok_or("platforms.json platforms is not an object")?;
    let mut found = PlatformTable {
        platforms: Map::new(),
        os_constraints: table["os"].clone(),
        cpu_constraints: table["cpu"].clone(),
        host: Vec::new(),
        supported: Vec::new(),
        emulated_by: Map::new(),
    };
    for (name, row) in rows {
        let mut entry = row
            .as_object()
            .ok_or_else(|| format!("{name} is not an object"))?
            .clone();
        for key in ["owner", "rust", "c"] {
            let _checked_key = str_at(&row[key], &format!("{name} {key}"))?;
        }
        if let Some(listed) = row.get("names") {
            let names = listed
                .as_object()
                .ok_or_else(|| format!("{name} names is not an object"))?;
            for (scheme, value) in names {
                let _checked_name = str_at(value, &format!("{name} names {scheme}"))?;
            }
        }
        if let Some(declared) = row.get("emulated_by") {
            let emulator = str_at(declared, &format!("{name} emulated_by"))?;
            if emulator == name
                || rows.get(emulator).and_then(|other| other["host"].as_bool()) != Some(true)
            {
                return Err(format!(
                    "{name} is emulated_by {emulator}, which is not another host platform"
                ));
            }
            let _previous_3 = found
                .emulated_by
                .insert(name.clone(), Value::String(emulator.to_owned()));
        }
        let host = row["host"]
            .as_bool()
            .ok_or_else(|| format!("{name} host is not a boolean"))?;
        let supported = row["supported"]
            .as_bool()
            .ok_or_else(|| format!("{name} supported is not a boolean"))?;
        if supported && !host {
            return Err(format!("{name} is supported but not a host"));
        }
        if host {
            found.host.push(name.clone());
        }
        if supported {
            found.supported.push(name.clone());
        }
        let _previous_4 = entry.insert(
            "constraints".to_owned(),
            Value::Array(platform_constraints(name, row, table)?),
        );
        let _previous_5 = entry
            .entry("libc")
            .or_insert_with(|| Value::Object(Map::new()));
        let _previous_6 = found.platforms.insert(name.clone(), Value::Object(entry));
    }
    Ok(found)
}

fn toolchain_target(
    template: &str,
    slug: &str,
    platform: Option<&Value>,
    exec: Option<&Value>,
    axes: &[(&str, &str)],
) -> Result<String, String> {
    let platform_key = "platform";
    let mut target = template.replace(&format!("{{{platform_key}}}"), slug);
    for (candidate, prefix) in [(platform, ""), (exec, "exec_")] {
        let Some(row) = candidate else { continue };
        for axis in ["os", "cpu"] {
            let value = str_at(&row[axis], axis)?;
            target = target.replace(&format!("{{{prefix}{axis}}}"), value);
        }
        if let Some(names) = row["names"].as_object() {
            for (scheme, entry) in names {
                let value = str_at(entry, &format!("{slug} names {scheme}"))?;
                target = target.replace(&format!("{{{prefix}{scheme}}}"), value);
            }
        }
    }
    for entry in axes {
        let (name, replacement) = *entry;
        target = target.replace(&format!("{{{name}}}"), replacement);
    }
    if (platform.is_some() || !axes.is_empty())
        && let Some((_, rest)) = target.split_once('{')
    {
        let placeholder = rest.split_once('}').map_or(rest, |(head, _)| head);
        return Err(format!(
            "{slug}: target {template} uses {{{placeholder}}} which is not in its os, cpu, names or variants"
        ));
    }
    Ok(target)
}

fn toolchain_side(lang: &str, side: &Value) -> Result<&'static str, String> {
    match side.as_str().unwrap_or("exec") {
        "exec" => Ok("exec"),
        "target" => Ok("target"),
        "both" => Ok("both"),
        other => Err(format!(
            "{lang}: toolchains side {other} is not exec, target or both"
        )),
    }
}

fn string_list(value: &Value, what: &str) -> Result<Vec<String>, String> {
    value
        .as_array()
        .into_iter()
        .flatten()
        .map(|item| str_at(item, what).map(str::to_owned))
        .collect()
}

fn optional_list(value: &Value, what: &str) -> Result<Option<Vec<String>>, String> {
    if value.is_null() {
        Ok(None)
    } else {
        string_list(value, what).map(Some)
    }
}

fn constraint_map(value: &Value, what: &str) -> Result<BTreeMap<String, Vec<String>>, String> {
    let Some(map) = value.as_object() else {
        return Ok(BTreeMap::new());
    };
    map.iter()
        .map(|(key, labels)| Ok((key.clone(), string_list(labels, what)?)))
        .collect()
}

fn toolchain_kind(
    lang: &str,
    spec: &Value,
    extra: Option<&str>,
    main: Option<&ToolchainKind>,
) -> Result<ToolchainKind, String> {
    let side = toolchain_side(lang, &spec["side"])?;
    let prefix = extra.map_or_else(|| side.to_owned(), |name| format!("{side}_{name}"));
    let all_pairs = match spec["pairs"].as_str() {
        None if spec["pairs"].is_null() => false,
        Some("same") => false,
        Some("all") => true,
        _ => return Err(format!("{lang}: toolchains pairs is not same or all")),
    };
    let mut cross = Vec::new();
    for pair in spec["cross"].as_array().into_iter().flatten() {
        let entries = pair.as_array().map(Vec::as_slice).unwrap_or_default();
        let (Some(exec), Some(target), 2) = (entries.first(), entries.get(1), entries.len()) else {
            return Err(format!(
                "{lang}: toolchains cross entries are [exec, target]"
            ));
        };
        cross.push((
            str_at(exec, "toolchains cross exec")?.to_owned(),
            str_at(target, "toolchains cross target")?.to_owned(),
        ));
    }
    let mut axes = Vec::new();
    for (axis, values) in spec["variants"].as_object().into_iter().flatten() {
        let choices = values
            .as_object()
            .ok_or_else(|| format!("{lang}: toolchains variants {axis} is not an object"))?;
        axes.push(VariantAxis {
            name: axis.clone(),
            values: choices
                .iter()
                .map(|(name, value)| {
                    Ok(VariantValue {
                        name: name.clone(),
                        constraints: string_list(&value["constraints"], "variant constraints")?,
                        settings: string_list(
                            &value["target_settings"],
                            "variant target_settings",
                        )?,
                    })
                })
                .collect::<Result<_, String>>()?,
        });
    }
    let kind = ToolchainKind {
        label: extra.unwrap_or_default().to_owned(),
        bare: if extra.is_some() {
            prefix.clone()
        } else {
            lang.to_owned()
        },
        prefix,
        side,
        toolchain_type: str_at(&spec["type"], "toolchains type")?.to_owned(),
        target: str_at(&spec["target"], "toolchains target")?.to_owned(),
        settings: optional_list(&spec["target_settings"], "toolchains target_settings")?
            .or_else(|| main.map(|primary| primary.settings.clone()))
            .unwrap_or_default(),
        platforms: match optional_list(&spec["platforms"], "toolchains platform")? {
            Some(own) if own.is_empty() => None,
            Some(own) => Some(own),
            None => main.and_then(|primary| primary.platforms.clone()),
        },
        all_pairs,
        cross,
        libc: string_list(&spec["libc"], "toolchains libc")?,
        axes,
        os_constraints: constraint_map(
            spec["constraints"].get("os").unwrap_or(&Value::Null),
            "toolchains os constraints",
        )?,
        platform_constraints: constraint_map(
            spec["constraints"].get("platform").unwrap_or(&Value::Null),
            "toolchains platform constraints",
        )?,
    };
    if kind.platforms.is_none() {
        for (used, what) in [
            (kind.all_pairs || !kind.cross.is_empty(), "pairs or cross"),
            (!kind.libc.is_empty(), "libc"),
            (
                !kind.os_constraints.is_empty() || !kind.platform_constraints.is_empty(),
                "constraints",
            ),
        ] {
            if used {
                return Err(format!("{lang}: toolchains {what} needs platforms"));
            }
        }
    }
    if kind.side != "both" && (kind.all_pairs || !kind.cross.is_empty()) {
        return Err(format!("{lang}: toolchains pairs and cross need side both"));
    }
    Ok(kind)
}

fn push_unique(list: &mut Vec<String>, labels: &[String]) {
    for label in labels {
        if !list.contains(label) {
            list.push(label.clone());
        }
    }
}

fn kind_cells<'kind>(kind: &'kind ToolchainKind, table: &PlatformTable) -> Vec<Cell<'kind>> {
    let mut cells = Vec::new();
    let platforms = kind.platforms.as_deref().unwrap_or_default();
    for name in platforms {
        cells.push(Cell {
            exec: name,
            target: name,
            libc: None,
        });
        for libc in &kind.libc {
            if table
                .platforms
                .get(name.as_str())
                .is_some_and(|row| row["libc"].get(libc).is_some())
            {
                cells.push(Cell {
                    exec: name,
                    target: name,
                    libc: Some(libc),
                });
            }
        }
    }
    if kind.all_pairs {
        for exec in platforms {
            for target in platforms.iter().filter(|target| *target != exec) {
                cells.push(Cell {
                    exec,
                    target,
                    libc: None,
                });
            }
        }
    }
    for pair in &kind.cross {
        cells.push(Cell {
            exec: &pair.0,
            target: &pair.1,
            libc: None,
        });
    }
    cells
}

fn variant_combinations(axes: &[VariantAxis]) -> Vec<Vec<(&str, &VariantValue)>> {
    let mut combos = vec![Vec::new()];
    for axis in axes {
        combos = combos
            .into_iter()
            .flat_map(|combo| {
                axis.values.iter().map(move |value| {
                    let mut next = combo.clone();
                    next.push((axis.name.as_str(), value));
                    next
                })
            })
            .collect();
    }
    combos
}

fn platform_row<'table>(
    lang: &str,
    table: &'table PlatformTable,
    name: &str,
) -> Result<&'table Value, String> {
    table
        .platforms
        .get(name)
        .ok_or_else(|| format!("{lang}: toolchains platform {name} is not in platforms.json"))
}

fn cell_shape<'table>(
    lang: &str,
    kind: &ToolchainKind,
    table: &'table PlatformTable,
    cell: &Cell<'_>,
) -> Result<CellShape<'table>, String> {
    let has_exec = matches!(kind.side, "exec" | "both");
    let has_target = matches!(kind.side, "target" | "both");
    let exec_row = platform_row(lang, table, cell.exec)?;
    let target_row = platform_row(lang, table, cell.target)?;
    let mut parts = vec![cell.exec.to_owned()];
    if cell.exec != cell.target {
        parts.extend(["to".to_owned(), cell.target.to_owned()]);
    }
    if let Some(libc) = cell.libc {
        parts.push(libc.to_owned());
    }
    let derived = cell.exec != cell.target || cell.libc.is_some();
    let mut target_list = string_list(&target_row["constraints"], "platform constraints")?;
    if let Some(libc) = cell.libc {
        let labels = string_list(
            target_row["libc"]
                .get(libc)
                .and_then(|row| row.get("constraints"))
                .unwrap_or(&Value::Null),
            "libc constraints",
        )?;
        push_unique(&mut target_list, &labels);
    }
    let exec = has_exec
        .then(|| string_list(&exec_row["constraints"], "platform constraints"))
        .transpose()?;
    let target = has_target.then_some(target_list);
    let mut exec_extra = Vec::new();
    let mut extra_constraints = Vec::new();
    for (wanted, (name, row), sink) in [
        (has_exec, (cell.exec, exec_row), &mut exec_extra),
        (
            has_target,
            (cell.target, target_row),
            &mut extra_constraints,
        ),
    ] {
        if !wanted {
            continue;
        }
        if let Some(labels) = kind.os_constraints.get(str_at(&row["os"], "os")?) {
            push_unique(sink, labels);
        }
        if let Some(labels) = kind.platform_constraints.get(name) {
            push_unique(sink, labels);
        }
    }
    Ok(CellShape {
        derived,
        exec,
        exec_extra,
        exec_shaped: Some(exec_row),
        extra_constraints,
        parts,
        shaped: Some(if has_target { target_row } else { exec_row }),
        target,
    })
}

fn kind_rows(
    lang: &str,
    kind: &ToolchainKind,
    table: &PlatformTable,
) -> Result<Vec<ToolchainRow>, String> {
    let has_exec = matches!(kind.side, "exec" | "both");
    let has_target = matches!(kind.side, "target" | "both");
    let cells: Vec<Option<Cell<'_>>> = if kind.platforms.is_some() {
        kind_cells(kind, table).into_iter().map(Some).collect()
    } else {
        vec![None]
    };
    let mut rows = Vec::new();
    for cell in &cells {
        for combo in variant_combinations(&kind.axes) {
            let shape = cell.as_ref().map_or_else(
                || Ok(CellShape::default()),
                |known| cell_shape(lang, kind, table, known),
            )?;
            let CellShape {
                derived,
                mut exec,
                mut exec_extra,
                exec_shaped,
                mut extra_constraints,
                mut parts,
                shaped,
                mut target,
            } = shape;
            let mut settings = kind.settings.clone();
            let base_settings = settings.len();
            for entry in &combo {
                parts.push(entry.1.name.clone());
                push_unique(&mut extra_constraints, &entry.1.constraints);
                push_unique(&mut settings, &entry.1.settings);
            }
            if has_target {
                if !extra_constraints.is_empty() {
                    push_unique(target.get_or_insert_with(Vec::new), &extra_constraints);
                }
            } else {
                push_unique(&mut exec_extra, &extra_constraints);
            }
            if !exec_extra.is_empty() {
                push_unique(exec.get_or_insert_with(Vec::new), &exec_extra);
            }
            let name = if cell.is_none() {
                iter::once(kind.bare.clone())
                    .chain(parts.iter().cloned())
                    .collect::<Vec<_>>()
            } else if derived {
                Some(kind.label.clone())
                    .filter(|label| !label.is_empty())
                    .into_iter()
                    .chain(parts.iter().cloned())
                    .collect()
            } else {
                iter::once(kind.prefix.clone())
                    .chain(parts.iter().cloned())
                    .collect()
            };
            let axes: Vec<(&str, &str)> = combo
                .iter()
                .map(|entry| (entry.0, entry.1.name.as_str()))
                .collect();
            let variant_settings = settings.len().saturating_sub(base_settings);
            rows.push(ToolchainRow {
                name: name.join("_"),
                exec,
                exec_key: cell
                    .as_ref()
                    .filter(|_| has_exec)
                    .map(|known| known.exec.to_owned()),
                target,
                target_key: cell
                    .as_ref()
                    .filter(|_| has_target)
                    .map(|known| known.target.to_owned()),
                settings,
                toolchain: toolchain_target(
                    &kind.target,
                    &parts.join("_"),
                    shaped,
                    exec_shaped,
                    &axes,
                )?,
                toolchain_type: kind.toolchain_type.clone(),
                variant_settings,
            });
        }
    }
    Ok(rows)
}

fn toolchains_build(lang: &str, manifest: &Value, table: &Value) -> Result<String, String> {
    let spec = manifest
        .get("toolchains")
        .ok_or_else(|| format!("{lang} has no toolchains block"))?;
    let platform_rows = platform_table(table)?;
    let mut kinds = vec![toolchain_kind(lang, spec, None, None)?];
    for extra in spec["extra"].as_array().into_iter().flatten() {
        let name = str_at(&extra["name"], "toolchains extra name")?;
        kinds.push(toolchain_kind(lang, extra, Some(name), kinds.first())?);
    }
    let mut rows = Vec::new();
    for kind in &kinds {
        rows.extend(kind_rows(lang, kind, &platform_rows)?);
    }
    let depth = |row: &ToolchainRow| {
        row.exec
            .iter()
            .chain(&row.target)
            .map(Vec::len)
            .max()
            .unwrap_or(0)
            .saturating_add(row.variant_settings)
    };
    for row in &mut rows {
        row.name = format!("r{:02}_{}", 99usize.saturating_sub(depth(row)), row.name);
    }
    rows.sort_by(|left, right| left.name.cmp(&right.name));
    if let Some(name) = rows.windows(2).find_map(|pair| match *pair {
        [ref left, ref right] if left.name == right.name => Some(&left.name),
        _ => None,
    }) {
        return Err(format!("{lang}: two toolchains are named {name}"));
    }
    let mut text = format!(
        "# gazelle:ignore\n# Generated from {lang}/lang.json and platforms/platforms.json by //core/modules:lang_projections; refresh with `bazel run //core/modules:update_lang_projections`.\n\nexports_files([\"BUILD.bazel\"], visibility = [\"//core/modules:__pkg__\"])\n\nfilegroup(\n    name = \"module_srcs\",\n    srcs = [\"BUILD.bazel\"],\n    visibility = [\"//:__pkg__\"],\n)\n"
    );
    let mut uses_platform_constraints = false;
    for row in rows {
        write!(text, "\ntoolchain(\n    name = \"{}\",\n", row.name)
            .map_err(|error| error.to_string())?;
        for (attr, list, key) in [
            ("exec_compatible_with", &row.exec, &row.exec_key),
            ("target_compatible_with", &row.target, &row.target_key),
        ] {
            if let Some(labels) = list.as_ref() {
                let base = key
                    .as_ref()
                    .and_then(|name| platform_rows.platforms.get(name).map(|entry| (name, entry)))
                    .map(|(name, entry)| {
                        string_list(&entry["constraints"], "platform constraints")
                            .map(|constraints| (name, constraints))
                    })
                    .transpose()?
                    .filter(|(_, constraints)| labels.starts_with(constraints));
                if let Some((name, constraints)) = base {
                    uses_platform_constraints = true;
                    let extra = labels.get(constraints.len()..).unwrap_or_default();
                    constraint_call(&mut text, attr, name, extra)?;
                } else {
                    label_list(&mut text, attr, labels)?;
                }
            }
        }
        if !row.settings.is_empty() {
            label_list(&mut text, "target_settings", &row.settings)?;
        }
        write!(
            text,
            "    toolchain = \"{}\",\n    toolchain_type = \"{}\",\n)\n",
            row.toolchain, row.toolchain_type
        )
        .map_err(|error| error.to_string())?;
    }
    if uses_platform_constraints {
        text.insert_str(
            0,
            "load(\"//core:platform_key.bzl\", \"platform_constraints\")\n\n",
        );
    }
    Ok(text)
}

fn constraint_call(
    text: &mut String,
    attr: &str,
    key: &str,
    extra: &[String],
) -> Result<(), String> {
    write!(text, "    {attr} = platform_constraints(\"{key}\")")
        .map_err(|error| error.to_string())?;
    if !extra.is_empty() {
        let quoted = extra
            .iter()
            .map(|label| format!("\"{label}\""))
            .collect::<Vec<_>>();
        write!(text, " + [{}]", quoted.join(", ")).map_err(|error| error.to_string())?;
    }
    text.push_str(",\n");
    Ok(())
}

fn label_list(text: &mut String, attr: &str, labels: &[String]) -> Result<(), String> {
    writeln!(text, "    {attr} = [").map_err(|error| error.to_string())?;
    for label in labels {
        writeln!(text, "        \"{label}\",").map_err(|error| error.to_string())?;
    }
    text.push_str("    ],\n");
    Ok(())
}

fn platforms_bzl(table: &Value) -> Result<String, String> {
    let parsed = platform_table(table)?;
    let platforms = json_decode_line("PLATFORMS", &Value::Object(parsed.platforms))?;
    let os = json_decode_line("OS_CONSTRAINTS", &parsed.os_constraints)?;
    let cpu = json_decode_line("CPU_CONSTRAINTS", &parsed.cpu_constraints)?;
    let emulated_by = json_decode_line("EMULATED_BY", &Value::Object(parsed.emulated_by))?;
    let host = name_list(&parsed.host)?;
    let supported = name_list(&parsed.supported)?;
    Ok(format!(
        "\"\"\"{PLATFORMS_REFRESH}\"\"\"\n\nvisibility(\"public\")\n\n{platforms}\n{os}\n{cpu}\n{emulated_by}\nHOST_PLATFORMS = {host}\n\nSUPPORTED_PLATFORMS = {supported}\n"
    ))
}

fn name_list(names: &[String]) -> Result<String, String> {
    let quoted = names
        .iter()
        .map(|name| serde_json::to_string(name).map_err(|error| error.to_string()))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(format!("[{}]", quoted.join(", ")))
}

fn rust_names(name: &str, doc: &str, names: &[String]) -> Result<String, String> {
    Ok(format!(
        "/// {doc}\npub const {name}: [&str; {}] = {};\n",
        names.len(),
        name_list(names)?
    ))
}

fn platforms_rs(table: &Value) -> Result<String, String> {
    let parsed = platform_table(table)?;
    let mut triples = BTreeSet::new();
    for (name, row) in &parsed.platforms {
        let _new = triples.insert(str_at(&row["rust"], &format!("{name} rust"))?.to_owned());
        for (libc, variant) in row["libc"].as_object().into_iter().flatten() {
            let triple = str_at(&variant["rust"], &format!("{name} libc {libc} rust"))?;
            let _new_libc = triples.insert(triple.to_owned());
        }
    }
    Ok(format!(
        "//! Platforms the rules support and the ones that can host the toolchain.\n\n{}{}{}",
        rust_names(
            "HOST_PLATFORMS",
            "Platforms that can host the toolchain.",
            &parsed.host
        )?,
        rust_names(
            "SUPPORTED_PLATFORMS",
            "Platforms the rules support.",
            &parsed.supported
        )?,
        rust_names(
            "RUST_TRIPLES",
            "Rust target triples of every platform and libc variant, sorted.",
            &triples.into_iter().collect::<Vec<_>>()
        )?
    ))
}

fn parse(args: &[OsString]) -> Result<(BTreeMap<&str, PathBuf>, Vec<PathBuf>), String> {
    let mut named = BTreeMap::new();
    let mut rest = args.iter();
    for arg in rest.by_ref() {
        let text = arg
            .to_str()
            .ok_or_else(|| format!("{}: not UTF-8", arg.to_string_lossy()))?;
        if text == "--" {
            break;
        }
        let (kind, path) = text
            .split_once('=')
            .and_then(|(kind, path)| {
                KINDS
                    .iter()
                    .find(|known| **known == kind)
                    .map(|known| (*known, path))
                    .or_else(|| kind.starts_with(TOOLCHAINS_PREFIX).then_some((kind, path)))
            })
            .ok_or_else(|| {
                format!(
                    "{text}: expected <kind>=<path>, kind one of {} or {TOOLCHAINS_PREFIX}<lang>",
                    KINDS.join(", ")
                )
            })?;
        if named.insert(kind, PathBuf::from(path)).is_some() {
            return Err(format!("{kind} given twice"));
        }
    }
    Ok((named, rest.map(PathBuf::from).collect()))
}

fn render(
    kind: &str,
    manifests: &BTreeMap<String, Value>,
    core: &Value,
    named: &BTreeMap<&str, PathBuf>,
) -> Result<String, String> {
    match kind {
        "all_languages.bzl" => {
            let src = named
                .get("all_languages_src")
                .ok_or("all_languages.bzl needs all_languages_src=<path>")?;
            let current =
                fs::read_to_string(src).map_err(|error| format!("{}: {error}", src.display()))?;
            all_languages_bzl(manifests, core, &current)
        }
        "conformance_quality.bzl" => conformance_quality_bzl(manifests),
        "ecosystems_languages.json" => ecosystems_languages_json(manifests),
        "families_languages.json" => families_languages_json(manifests, core),
        "langs.bzl" => langs_bzl(manifests, core),
        "lock_registry.bzl" => lock_registry_bzl(&lock_registry_entries(manifests)?),
        "lock_registry.json" => lock_registry_json(&lock_registry_entries(manifests)?),
        "quality_members.bzl" => quality_members_bzl(manifests, core),
        "platforms.bzl" | "platforms.rs" => {
            let table = read_manifest(
                named
                    .get("platforms_json")
                    .ok_or("platforms outputs need platforms_json=<platforms.json>")?,
            )?;
            if kind == "platforms.bzl" {
                platforms_bzl(&table)
            } else {
                platforms_rs(&table)
            }
        }
        _ => {
            let Some(lang) = kind.strip_prefix(TOOLCHAINS_PREFIX) else {
                return Err(format!("{kind}: not an output"));
            };
            let manifest = manifests
                .get(lang)
                .ok_or_else(|| format!("{kind}: no lang.json for {lang}"))?;
            let table = read_manifest(
                named
                    .get("platforms_json")
                    .ok_or("toolchains outputs need platforms_json=<platforms.json>")?,
            )?;
            toolchains_build(lang, manifest, &table)
        }
    }
}

fn run(args: &[OsString]) -> Result<(), String> {
    let (named, inputs) = parse(args)?;
    if inputs.is_empty() {
        return Err("usage: lang_projections <kind>=<path>... -- <lang.json>...".to_owned());
    }
    let manifests = manifests(&inputs)?;
    let core = read_manifest(
        named
            .get("core_aspects")
            .ok_or("needs core_aspects=<core_aspects.json>")?,
    )?;
    for (kind, path) in &named {
        if matches!(
            *kind,
            "all_languages_src" | "core_aspects" | "platforms_json"
        ) {
            continue;
        }
        let text = render(kind, &manifests, &core, &named)?;
        fs::write(path, text).map_err(|error| format!("{}: {error}", path.display()))?;
    }
    Ok(())
}

fn main() -> ExitCode {
    let args: Vec<OsString> = env::args_os().skip(1).collect();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            let _written = writeln!(io::stderr(), "lang_projections: {error}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> BTreeMap<String, Value> {
        let mut found = BTreeMap::new();
        let _unused = found.insert(
            "py".to_owned(),
            serde_json::json!({
                "$schema": "../core/modules/lang.schema.json",
                "name": "py",
                "depcheck": "python",
                "semver": "pep440",
                "ecosystems": ["pip"],
                "platforms": ["linux_x86_64"],
                "manifests": ["pyproject.toml"],
                "lockfiles": ["uv.lock"],
                "pins": ["pins.json"],
                "quality": {
                    "bzl": "py/private/quality:py.bzl",
                    "aspects": {"format": ["real_py_format_aspect"], "lint": ["real_py_lint_aspect"]},
                },
                "docs": {"bzl": "py/private/docs:docs.bzl", "aspects": ["real_py_docs_aspect"]},
                "commands": {"python_interpreter": "@rules_dx//py:python"},
                "setup": {"hubs": [
                    {"ecosystem": "pip", "manifest": "req.in", "lock": "req.txt", "hub": "pypi", "imports": "provides", "state": null},
                    {"ecosystem": "nolock", "manifest": "x", "lock": null, "hub": "h", "imports": "provides", "state": null},
                ]},
            }),
        );
        let _unused1 = found.insert("bare".to_owned(), serde_json::json!({"name": "bare"}));
        found
    }

    fn no_core() -> Value {
        serde_json::json!({"quality": [], "docs": []})
    }

    #[test]
    fn langs_bzl_drops_the_schema_key() {
        let text = langs_bzl(&sample(), &no_core()).unwrap();
        assert!(text.contains("\"py\": {"), "{text}");
        assert!(!text.contains("$schema"), "{text}");
        assert!(text.contains("bazel run //core/modules:update_lang_projections"));
    }

    #[test]
    fn langs_bzl_writes_the_core_families() {
        let core = serde_json::json!({"quality": [
            {"bzl": "core/quality:families/core.bzl", "family": "core", "owner": "other",
             "classes": ["github_workflow"], "file_extensions": [".yml"],
             "aspects": {"lint": ["real_lint_aspect"]}},
            {"bzl": "core/quality:families/core.bzl", "family": "toml", "owner": "other",
             "classes": ["toml"], "defaults": {"lint": ["taplo"]}},
        ], "docs": []});
        let families = core_families(&core).unwrap();
        assert_eq!(
            Value::Object(families),
            serde_json::json!({
                "core": {"owner": "other", "classes": ["github_workflow"]},
                "toml": {"owner": "other", "classes": ["toml"], "defaults": {"lint": ["taplo"]}},
            })
        );
        let text = langs_bzl(&sample(), &core).unwrap();
        assert!(
            text.contains("\nCORE_FAMILIES = json.decode(\"\"\"{\n  \"core\": {"),
            "{text}"
        );
        assert!(!text.contains("file_extensions"), "{text}");
    }

    #[test]
    fn core_families_need_an_owner_and_classes_once() {
        let row = |family: &str, owner: Option<&str>| {
            let mut row = serde_json::json!({"bzl": "core/quality:families/core.bzl", "family": family, "classes": ["x"]});
            if let Some(owner) = owner {
                row["owner"] = Value::from(owner);
            }
            row
        };
        let core = |rows: Vec<Value>| serde_json::json!({"quality": rows, "docs": []});
        assert_eq!(
            core_families(&core(vec![row("x", None)])).unwrap_err(),
            "core_aspects family x needs an owner and classes"
        );
        assert_eq!(
            core_families(&core(vec![
                row("x", Some("other")),
                row("x", Some("other"))
            ]))
            .unwrap_err(),
            "core_aspects family x is listed twice"
        );
        let empty = serde_json::json!({"bzl": "core/quality:families/core.bzl"});
        assert_eq!(
            core_families(&core(vec![empty])).unwrap_err(),
            "core_aspects row \"core/quality:families/core.bzl\" names no family or aspects"
        );
        let unmarked = serde_json::json!({"bzl": "core/quality:families/core.bzl", "aspects": {"lint": ["real_x_lint_aspect"]}});
        assert_eq!(
            core_families(&core(vec![unmarked])).unwrap_err(),
            "core_aspects row \"core/quality:families/core.bzl\" names no family or file marks"
        );
    }

    #[test]
    fn quality_members_name_each_family_with_its_bzl_and_capabilities() {
        let core = serde_json::json!({"quality": [
            {"bzl": "core/quality:families/core.bzl", "family": "core",
             "aspects": {"format": ["real_format_aspect"], "lint": ["real_lint_aspect"]}},
            {"bzl": "core/quality:families/core.bzl", "family": "toml"},
            {"bzl": "core/quality:families/core.bzl",
             "aspects": {"typecheck": ["real_x_typecheck_aspect"]}},
        ], "docs": []});
        let text = quality_members_bzl(&sample(), &core).unwrap();
        assert!(text.contains("QUALITY_MEMBERS = {\n"), "{text}");
        assert!(
            text.contains("    \"core\": {\"bzl\": \"@rules_dx//core/quality:families/core.bzl\", \"capabilities\": [\"format\", \"lint\", \"typecheck\"]},\n"),
            "{text}"
        );
        assert!(
            text.contains("    \"toml\": {\"bzl\": \"@rules_dx//core/quality:families/core.bzl\", \"capabilities\": [\"format\", \"lint\", \"typecheck\"]},\n"),
            "{text}"
        );
        assert!(
            text.contains("    \"py\": {\"bzl\": \"@rules_dx//py/private/quality:py.bzl\", \"capabilities\": [\"format\", \"lint\"]},\n"),
            "{text}"
        );
        assert!(!text.contains("\"bzl\": \"//"), "{text}");
        assert!(!text.contains("bare"), "{text}");
    }

    #[test]
    fn a_core_tool_row_is_a_member_of_its_own() {
        let core = serde_json::json!({"quality": [
            {"bzl": "core/quality:families/core.bzl", "family": "core",
             "aspects": {"lint": ["real_lint_aspect"]}},
            {"bzl": "core/quality:families/core.bzl", "tools": ["biome"],
             "aspects": {"format": ["real_biome_format_aspect"], "lint": ["real_biome_lint_aspect"]}},
        ], "docs": []});
        let bzl = "@rules_dx//core/quality:families/core.bzl".to_owned();
        let caps = |names: &[&str]| names.iter().map(|name| (*name).to_owned()).collect();
        assert_eq!(
            quality_rows(&BTreeMap::new(), &core).unwrap(),
            [
                QualityMember {
                    id: "core".to_owned(),
                    bzl: bzl.clone(),
                    member: "MEMBER".to_owned(),
                    capabilities: caps(&["lint"]),
                },
                QualityMember {
                    id: "biome".to_owned(),
                    bzl,
                    member: "BIOME_MEMBER".to_owned(),
                    capabilities: caps(&["format", "lint"]),
                },
            ]
        );
    }

    #[test]
    fn quality_members_list_a_family_override_beside_the_language_name() {
        let mut manifests = BTreeMap::new();
        let _unused = manifests.insert(
            "qt".to_owned(),
            serde_json::json!({"name": "qt", "quality": {
                "bzl": "cc/private/quality:cc.bzl", "family": "qml",
                "aspects": {"lint": ["real_cc_lint_aspect"]}}}),
        );
        let text = quality_members_bzl(&manifests, &no_core()).unwrap();
        assert!(text.contains("    \"qml\": {"), "{text}");
        assert!(text.contains("    \"qt\": {"), "{text}");
    }

    #[test]
    fn quality_members_count_only_shard_aspects_as_capabilities() {
        let mut manifests = BTreeMap::new();
        let _unused = manifests.insert(
            "sdk".to_owned(),
            serde_json::json!({"name": "sdk", "quality": {
                "bzl": "sdk/private/quality:sdk.bzl",
                "aspects": {"lint": ["sdk_aspect", "real_sdk_lint_aspect"], "typecheck": ["sdk_aspect"]}}}),
        );
        let text = quality_members_bzl(&manifests, &no_core()).unwrap();
        assert!(text.contains("\"capabilities\": [\"lint\"]"), "{text}");
    }

    #[test]
    fn quality_members_reject_a_family_in_two_bzl_files() {
        let core = serde_json::json!({"quality": [
            {"bzl": "core/quality:families/a.bzl", "family": "py"},
        ], "docs": []});
        assert_eq!(
            quality_members_bzl(&sample(), &core).unwrap_err(),
            "quality family py names both @rules_dx//py/private/quality:py.bzl and @rules_dx//core/quality:families/a.bzl"
        );
    }

    #[test]
    fn lock_registry_skips_hubs_without_a_lock() {
        let entries = lock_registry_entries(&sample()).unwrap();
        assert_eq!(entries.len(), 1);
        let bzl = lock_registry_bzl(&entries).unwrap();
        assert!(
            bzl.contains("    \"pip\": {\n        \"hub\": \"pypi\","),
            "{bzl}"
        );
        assert!(bzl.contains("\"state\": None,"), "{bzl}");
        let json = lock_registry_json(&entries).unwrap();
        assert!(!json.contains("state"), "{json}");
        assert!(!json.contains("nolock"), "{json}");
    }

    #[test]
    fn manifests_skip_non_language_dirs() {
        let found = manifests(&[PathBuf::from("appimage/lang.json")]).unwrap();
        assert!(found.is_empty());
    }

    #[test]
    fn languages_tables_keep_only_languages_with_entries() {
        let ecosystems = ecosystems_languages_json(&sample()).unwrap();
        assert!(
            ecosystems.contains("\"depcheck\": \"python\""),
            "{ecosystems}"
        );
        assert!(!ecosystems.contains("bare"), "{ecosystems}");
        let families = families_languages_json(&sample(), &no_core()).unwrap();
        assert!(families.contains("\"quality\": {"), "{families}");
        let table: Value = serde_json::from_str(&families).unwrap();
        assert_eq!(
            table["languages"][0]["platforms"],
            serde_json::json!(["linux_x86_64"])
        );
        assert!(
            families.contains("\"python_interpreter\": \"@rules_dx//py:python\""),
            "{families}"
        );
        for key in ["manifests", "lockfiles", "pins"] {
            assert!(table["languages"][0][key].is_array(), "{key}: {families}");
        }
        assert!(!families.contains("bare"), "{families}");
        assert!(!families.contains("depcheck"), "{families}");
    }

    #[test]
    fn all_languages_bzl_rewrites_only_the_generated_blocks() {
        let current = format!(
            "\"\"\"Hand header.\"\"\"\n\n{LOADS_BEGIN}\
             load(\"//gone/private/quality:gone.bzl\", _GONE_TOOLS = \"TOOLS\", _real_gone_lint_aspect = \"real_gone_lint_aspect\")\n\
             load(\"//py/private/quality:py.bzl\", _PY_RECOGNIZER = \"RECOGNIZER\", _real_py_stale_aspect = \"real_py_stale_aspect\")\n\
             load(\"//core/quality:real_core.bzl\", _real_skip = \"real_skip\", \"real_config\")\n\
             {LOADS_END}\nkeep = 1\n\n{EXPORTS_BEGIN}{EXPORTS_END}\n{TABLES_BEGIN}{TABLES_END}\n{SHARDS_BEGIN}{SHARDS_END}"
        );
        let text = all_languages_bzl(&sample(), &no_core(), &current).unwrap();
        assert!(text.starts_with("\"\"\"Hand header.\"\"\""), "{text}");
        assert!(text.contains("keep = 1"), "{text}");
        assert!(
            text.contains(&format!(
                "{LOADS_BEGIN}\
                 load(\"//core/quality:real_core.bzl\", \"real_config\", _real_skip = \"real_skip\")\n\
                 load(\"//py/private/docs:docs.bzl\", _real_py_docs_aspect = \"real_py_docs_aspect\")\n\
                 load(\"//py/private/quality:py.bzl\", _PY_HOOKS = \"HOOKS\", _PY_RECOGNIZER = \"RECOGNIZER\", _PY_SHARD_SPECS = \"SHARD_SPECS\", _PY_TOOLS = \"TOOLS\", _real_py_format_aspect = \"real_py_format_aspect\", _real_py_lint_aspect = \"real_py_lint_aspect\")\n\
                 {LOADS_END}"
            )),
            "{text}"
        );
        assert!(
            text.contains("real_py_docs_aspect = _real_py_docs_aspect"),
            "{text}"
        );
        assert!(
            text.contains("    \"real_py_lint\": _real_py_lint_aspect,"),
            "{text}"
        );
    }

    #[test]
    fn helper_aspects_get_no_shard_and_no_conformance_subject() {
        let mut manifests = BTreeMap::new();
        let _unused = manifests.insert(
            "sdk".to_owned(),
            serde_json::json!({
                "name": "sdk",
                "quality": {
                    "bzl": "sdk/private/quality:sdk.bzl",
                    "file_extensions": [],
                    "licenses": ["sdk-eula"],
                    "aspects": {"lint": ["sdk_aspect"], "typecheck": ["sdk_aspect"]}
                }
            }),
        );
        let current = format!(
            "{LOADS_BEGIN}{LOADS_END}{EXPORTS_BEGIN}{EXPORTS_END}{TABLES_BEGIN}{TABLES_END}{SHARDS_BEGIN}{SHARDS_END}"
        );
        let text = all_languages_bzl(&manifests, &no_core(), &current).unwrap();
        assert!(text.contains("sdk_aspect = _sdk_aspect"), "{text}");
        assert!(!text.contains("\"sdk\": _sdk_aspect"), "{text}");
        let conformance = conformance_quality_bzl(&manifests).unwrap();
        assert!(!conformance.contains("sdk"), "{conformance}");
    }

    #[test]
    fn core_rows_join_the_generated_blocks() {
        let core = serde_json::json!({
            "quality": [
                {"bzl": "core/quality:families/core.bzl", "aspects": {"lint": ["real_lint_aspect"]}},
            ],
            "docs": [{"bzl": "tools/docs:aspect.bzl", "aspects": ["real_docs_aspect"]}],
        });
        let current = format!(
            "{LOADS_BEGIN}{LOADS_END}{EXPORTS_BEGIN}{EXPORTS_END}{TABLES_BEGIN}{TABLES_END}{SHARDS_BEGIN}{SHARDS_END}"
        );
        let text = all_languages_bzl(&sample(), &core, &current).unwrap();
        for expected in [
            "load(\"//core/quality:families/core.bzl\", _CORE_HOOKS = \"HOOKS\", _CORE_SHARD_SPECS = \"SHARD_SPECS\", _CORE_TOOLS = \"TOOLS\", _real_lint_aspect = \"real_lint_aspect\")",
            "_FAMILY_TOOLS = _CORE_TOOLS | _PY_TOOLS\n",
            "_FAMILY_HOOKS = _CORE_HOOKS | _PY_HOOKS\n",
            "load(\"//tools/docs:aspect.bzl\", _real_docs_aspect = \"real_docs_aspect\")",
            "real_docs_aspect = _real_docs_aspect",
            "_SHARD_ASPECTS = {\n",
            "    \"real_lint\": _real_lint_aspect,",
            "    \"real_py_lint\": _real_py_lint_aspect,",
        ] {
            assert!(text.contains(expected), "{expected} not in {text}");
        }
        let families = families_languages_json(&sample(), &core).unwrap();
        let families: Value = serde_json::from_str(&families).unwrap();
        assert_eq!(families["core"], core);
        assert_eq!(families["languages"][0]["name"], "py");
    }

    #[test]
    fn table_files_with_one_stem_fail() {
        let files: BTreeSet<String> = ["a/private/quality:x.bzl", "b/private/quality:x.bzl"]
            .map(str::to_owned)
            .into();
        let error = table_symbols(&files, &[TOOLS]).unwrap_err();
        assert!(error.contains("share the table prefix _X_"), "{error}");
    }

    #[test]
    fn load_lines_sort_by_package_then_file() {
        let loads = parse_loads(
            "load(\"//tools/docs/zig:aspect.bzl\", \"z\")\n\
             load(\"//tools/docs:z/aspect.bzl\", \"y\")\n\
             load(\"//tools/docs:aspect.bzl\", \"x\")\n",
        )
        .unwrap();
        assert_eq!(
            load_lines(&loads),
            "load(\"//tools/docs:aspect.bzl\", \"x\")\n\
             load(\"//tools/docs:z/aspect.bzl\", \"y\")\n\
             load(\"//tools/docs/zig:aspect.bzl\", \"z\")\n"
        );
    }

    fn row_at(text: &str, name: &str) -> Option<usize> {
        text.find(&format!("_{name}\",\n"))
    }

    #[test]
    fn toolchains_build_loads_platform_constraints_and_puts_most_constrained_first() {
        let manifest = serde_json::json!({"toolchains": {
            "type": "@rules_dx//x:toolchain_type",
            "platforms": ["linux_arm64", "web_wasm32"],
            "target": "@hub//:{cpu}_{gnu}"
        }});
        let mut table = sample_platforms();
        table["os"]["web"] = serde_json::json!(["@platforms//os:none", "@x//:extra"]);
        let text = toolchains_build("x", &manifest, &table).unwrap();
        assert!(text.starts_with(
            "load(\"//core:platform_key.bzl\", \"platform_constraints\")\n\n# gazelle:ignore\n"
        ));
        assert!(row_at(&text, "exec_web_wasm32") < row_at(&text, "exec_linux_arm64"));
        assert!(text.contains("toolchain = \"@hub//:arm64_gnu\""));
        assert!(
            text.contains("    exec_compatible_with = platform_constraints(\"linux_arm64\"),\n")
        );
        assert!(!text.contains("@platforms//cpu:aarch64"));
        let boot_manifest = serde_json::json!({"toolchains": {
            "type": "@l//:a",
            "platforms": ["linux_arm64", "web_wasm32"],
            "target": "@h//:{triple}",
            "extra": [{"name": "boot", "type": "@l//:b", "target": "@b//:{triple}"}]
        }});
        let boot_text = toolchains_build("x", &boot_manifest, &sample_platforms()).unwrap();
        assert!(boot_text.contains("toolchain = \"@h//:aarch64-mac\""));
        assert!(boot_text.contains("toolchain = \"@h//:arm64-gnu\""));
        assert!(row_at(&boot_text, "exec_boot_linux_arm64").is_some());
        assert!(boot_text.contains("toolchain = \"@b//:aarch64-mac\""));
        assert!(boot_text.contains("toolchain_type = \"@l//:b\""));
        let side_manifest = serde_json::json!({"toolchains": {
            "type": "@l//:a",
            "platforms": ["linux_arm64"],
            "target": "@h_{platform}//:toolchain",
            "side": "both"
        }});
        let side_text = toolchains_build("x", &side_manifest, &sample_platforms()).unwrap();
        assert!(side_text.contains("toolchain = \"@h_linux_arm64//:toolchain\""));
        assert!(
            side_text.contains("    exec_compatible_with = platform_constraints(\"linux_arm64\"),")
        );
        assert!(
            side_text
                .contains("    target_compatible_with = platform_constraints(\"linux_arm64\"),")
        );
        let run_manifest = serde_json::json!({"toolchains": {
            "type": "@l//:a",
            "platforms": ["linux_arm64"],
            "target": "@h_{platform}//:toolchain",
            "side": "target",
            "extra": [{"name": "run", "type": "@l//:b", "target": "@h_{platform}//:toolchain", "side": "exec"}]
        }});
        let run_text = toolchains_build("x", &run_manifest, &sample_platforms()).unwrap();
        assert!(row_at(&run_text, "target_linux_arm64").is_some());
        assert!(row_at(&run_text, "exec_run_linux_arm64").is_some());
        assert!(!run_text.contains("target_compatible_with = platform_constraints(\"linux_arm64\"),\n    toolchain = \"@h_linux_arm64//:toolchain\",\n    toolchain_type = \"@l//:b\""));
        let settings_manifest = serde_json::json!({"toolchains": {
            "type": "@l//:a",
            "target": "@l//:one",
            "target_settings": ["@l//:on"]
        }});
        let settings_text = toolchains_build("x", &settings_manifest, &sample_platforms()).unwrap();
        assert!(row_at(&settings_text, "x").is_some());
        assert!(!settings_text.contains("_compatible_with"));
        assert!(settings_text.contains("    target_settings = [\n        \"@l//:on\",\n    ],\n"));
        let mut libc_table = sample_platforms();
        libc_table["platforms"]["linux_arm64"]["libc"] =
            serde_json::json!({"musl": {"rust": "r", "c": "c", "constraints": ["@l//:musl"]}});
        let libc_manifest = serde_json::json!({"toolchains": {
            "type": "@l//:a",
            "platforms": ["linux_arm64"],
            "target": "@h_{platform}//:t",
            "side": "both",
            "target_settings": ["@l//:on"],
            "libc": ["musl"],
            "extra": [
                {"name": "cc", "type": "@l//:c", "target": "@h_{platform}//:cc", "platforms": ["linux_arm64"], "target_settings": ["@l//:on", "@l//:cc"]},
                {"name": "plain", "type": "@l//:p", "target": "@h_{platform}//:p"}
            ]
        }});
        let libc_text = toolchains_build("x", &libc_manifest, &libc_table).unwrap();
        assert!(row_at(&libc_text, "linux_arm64_musl") < row_at(&libc_text, "both_linux_arm64"));
        assert!(libc_text.contains("toolchain = \"@h_linux_arm64_musl//:t\""));
        assert!(libc_text.contains(" + [\"@l//:musl\"],\n    target_settings"));
        assert!(libc_text.contains("_exec_cc_linux_arm64\",\n    exec_compatible_with"));
        assert!(libc_text.contains("        \"@l//:cc\",\n"));
        assert_eq!(libc_text.matches("        \"@l//:on\",\n").count(), 4);
        let missing =
            serde_json::json!({"toolchains": {"type": "t", "platforms": ["beos"], "target": "t"}});
        let _unused = toolchains_build("x", &missing, &table).unwrap_err();
    }

    #[test]
    fn parse_loads_rejects_other_statements() {
        let error = parse_loads("x = 1\n").unwrap_err();
        assert_eq!(error, "\"x = 1\" is not a one-line load of a //label");
    }

    #[test]
    fn splice_fails_without_markers() {
        let _unused = splice("no markers", LOADS_BEGIN, LOADS_END, "").unwrap_err();
    }

    #[test]
    fn conformance_quality_bzl_lists_format_and_lint_subjects() {
        let text = conformance_quality_bzl(&sample()).unwrap();
        assert!(
            text.contains("bazel run //core/modules:update_lang_projections"),
            "{text}"
        );
        assert!(
            text.contains("py_lint_subject = config_subject_rule([real_py_lint_aspect])"),
            "{text}"
        );
        assert!(
            text.contains(
                "load(\"//core/quality/testdata:config_subject.bzl\", \"config_subject_rule\")"
            ),
            "{text}"
        );
        assert!(text.contains("    \"py\": {\n        \"format\": py_format_subject,\n        \"lint\": py_lint_subject,\n    },"), "{text}");
        assert!(!text.contains("bare"), "{text}");
    }

    #[test]
    fn parse_rejects_unknown_kinds() {
        let args: Vec<OsString> = ["nope=x", "--", "a/lang.json"].map(OsString::from).to_vec();
        let error = parse(&args).unwrap_err();
        assert!(error.ends_with(" or toolchains/<lang>"), "{error}");
        let langs_args: Vec<OsString> = ["langs.bzl=out", "--", "a/lang.json"]
            .map(OsString::from)
            .to_vec();
        let (named, inputs) = parse(&langs_args).unwrap();
        assert_eq!(named.get("langs.bzl"), Some(&PathBuf::from("out")));
        assert_eq!(inputs, vec![PathBuf::from("a/lang.json")]);
    }
    fn sample_platforms() -> Value {
        serde_json::json!({
            "os": {"linux": ["@platforms//os:linux"], "web": ["@platforms//os:none", "@platforms//cpu:wasm32"]},
            "cpu": {"arm64": "@platforms//cpu:aarch64", "wasm32": "@platforms//cpu:wasm32"},
            "platforms": {
                "linux_arm64": {"os": "linux", "cpu": "arm64", "owner": "core", "host": true, "supported": true, "rust": "aarch64-unknown-linux-gnu", "c": "aarch64-unknown-linux-gnu", "names": {"gnu": "gnu", "triple": "arm64-gnu"}},
                "web_wasm32": {"os": "web", "cpu": "wasm32", "owner": "core", "host": false, "supported": false, "rust": "wasm32-unknown-unknown", "c": "wasm32-unknown-unknown", "names": {"gnu": "mac", "triple": "aarch64-mac"}}
            }
        })
    }

    #[test]
    fn platforms_bzl_resolves_constraints_once_and_lists_hosts() {
        let text = platforms_bzl(&sample_platforms()).unwrap();
        let table = platform_table(&sample_platforms()).unwrap();
        assert_eq!(
            table.platforms["linux_arm64"]["constraints"],
            serde_json::json!(["@platforms//os:linux", "@platforms//cpu:aarch64"])
        );
        assert_eq!(
            table.platforms["web_wasm32"]["constraints"],
            serde_json::json!(["@platforms//os:none", "@platforms//cpu:wasm32"])
        );
        assert!(
            text.contains("HOST_PLATFORMS = [\"linux_arm64\"]\n"),
            "{text}"
        );
        assert!(text.contains("visibility(\"public\")"), "{text}");
        assert_eq!(
            platforms_rs(&sample_platforms()).unwrap(),
            "//! Platforms the rules support and the ones that can host the toolchain.\n\n/// Platforms that can host the toolchain.\npub const HOST_PLATFORMS: [&str; 1] = [\"linux_arm64\"];\n/// Platforms the rules support.\npub const SUPPORTED_PLATFORMS: [&str; 1] = [\"linux_arm64\"];\n/// Rust target triples of every platform and libc variant, sorted.\npub const RUST_TRIPLES: [&str; 2] = [\"aarch64-unknown-linux-gnu\", \"wasm32-unknown-unknown\"];\n"
        );
    }

    #[test]
    fn rust_triples_include_libc_variants() {
        let text = platforms_rs(&two_platforms()).unwrap();
        assert!(
            text.contains("pub const RUST_TRIPLES: [&str; 3] = [\"aarch64-unknown-linux-gnu\", \"r\", \"wasm32-unknown-unknown\"];\n"),
            "{text}"
        );
    }

    #[test]
    fn platform_table_rejects_unknown_cpus_and_guest_support() {
        let mut table = sample_platforms();
        table["platforms"]["linux_arm64"]["cpu"] = serde_json::json!("riscv64");
        let error = platform_table(&table).err().unwrap();
        assert_eq!(error, "linux_arm64: cpu riscv64 is not in the cpu table");
        let mut guest_table = sample_platforms();
        guest_table["platforms"]["web_wasm32"]["supported"] = serde_json::json!(true);
        let guest_error = platform_table(&guest_table).err().unwrap();
        assert_eq!(guest_error, "web_wasm32 is supported but not a host");
    }

    #[test]
    fn platform_table_checks_names_and_emulators() {
        let mut table = sample_platforms();
        table["platforms"]["linux_arm64"]["emulated_by"] = serde_json::json!("web_wasm32");
        let error = platform_table(&table).err().unwrap();
        assert_eq!(
            error,
            "linux_arm64 is emulated_by web_wasm32, which is not another host platform"
        );
        let mut names_table = sample_platforms();
        names_table["platforms"]["linux_arm64"]["names"]["gnu"] = serde_json::json!(3i32);
        let names_error = platform_table(&names_table).err().unwrap();
        assert_eq!(names_error, "linux_arm64 names gnu is not a string");
        let manifest = serde_json::json!({"toolchains": {
            "type": "@l//:a",
            "platforms": ["linux_arm64"],
            "target": "@h//:{missing}"
        }});
        let missing_error = toolchains_build("x", &manifest, &sample_platforms())
            .err()
            .unwrap();
        assert!(missing_error.contains("{missing}"), "{missing_error}");
    }

    fn two_platforms() -> Value {
        let mut table = sample_platforms();
        table["cpu"]["x86_64"] = serde_json::json!("@platforms//cpu:x86_64");
        let mut second = table["platforms"]["linux_arm64"].clone();
        second["cpu"] = serde_json::json!("x86_64");
        table["platforms"]["linux_x86_64"] = second;
        table["platforms"]["linux_arm64"]["libc"] =
            serde_json::json!({"musl": {"rust": "r", "c": "c", "constraints": ["@l//:musl"]}});
        table
    }

    fn names_of(text: &str) -> Vec<&str> {
        text.lines()
            .filter_map(|line| line.strip_prefix("    name = \""))
            .filter_map(|rest| rest.strip_suffix("\","))
            .filter(|name| *name != "module_srcs")
            .collect()
    }

    #[test]
    fn zig_shape_is_platforms_by_an_abi_axis_with_zig_target_labels() {
        let manifest = serde_json::json!({"toolchains": {
            "type": "@rules_dx//zig:target_toolchain_type",
            "platforms": ["linux_arm64", "linux_x86_64"],
            "target": "@zig_{abi}_{platform}//:toolchain",
            "side": "target",
            "variants": {"abi": {
                "gnu": {"target_settings": ["@rules_dx//zig:abi_gnu"], "constraints": ["@rules_zig//zig/target:gnu"]},
                "musl": {"target_settings": ["@rules_dx//zig:abi_musl"], "constraints": ["@rules_zig//zig/target:musl"]}
            }},
            "constraints": {"platform": {"linux_arm64": ["@rules_zig//zig/target:arm64_only"]}},
            "extra": [{"name": "run", "type": "@rules_dx//zig:toolchain_type", "target": "@zig_{platform}//:exec"}]
        }});
        let text = toolchains_build("zig", &manifest, &two_platforms()).unwrap();
        assert_eq!(
            names_of(&text),
            [
                "r94_target_linux_arm64_gnu",
                "r94_target_linux_arm64_musl",
                "r95_target_linux_x86_64_gnu",
                "r95_target_linux_x86_64_musl",
                "r97_exec_run_linux_arm64",
                "r97_exec_run_linux_x86_64",
            ]
        );
        assert!(text.contains("toolchain = \"@zig_musl_linux_arm64_musl//:toolchain\""));
        assert!(text.contains("\"@rules_dx//zig:abi_musl\""));
        assert!(text.contains("\"@rules_zig//zig/target:arm64_only\""));
        assert_eq!(text.matches("arm64_only").count(), 2);
    }

    #[test]
    fn an_extra_with_empty_platforms_is_one_platformless_cell_beside_a_platform_main() {
        let manifest = serde_json::json!({"toolchains": {
            "type": "@l//:a",
            "platforms": ["linux_arm64"],
            "target": "@h_{platform}//:toolchain",
            "extra": [{
                "name": "odd",
                "type": "@l//:b",
                "side": "target",
                "platforms": [],
                "target": "@t//:{triple}",
                "variants": {"triple": {"x86_32-linux": {"constraints": ["@platforms//cpu:x86_32"]}}}
            }]
        }});
        let text = toolchains_build("x", &manifest, &two_platforms()).unwrap();
        assert_eq!(
            names_of(&text),
            ["r97_exec_linux_arm64", "r98_target_odd_x86_32-linux"]
        );
        assert!(text.contains("toolchain = \"@t//:x86_32-linux\""));
    }

    #[test]
    fn swift_shape_is_every_exec_by_target_pair_plus_a_libc_axis() {
        let manifest = serde_json::json!({"toolchains": {
            "type": "@rules_dx//swift:toolchain_type",
            "platforms": ["linux_arm64", "linux_x86_64"],
            "target": "@swift_{platform}//:toolchain",
            "side": "both",
            "pairs": "all",
            "libc": ["musl"]
        }});
        let text = toolchains_build("swift", &manifest, &two_platforms()).unwrap();
        assert_eq!(
            names_of(&text),
            [
                "r96_linux_arm64_musl",
                "r97_both_linux_arm64",
                "r97_both_linux_x86_64",
                "r97_linux_arm64_to_linux_x86_64",
                "r97_linux_x86_64_to_linux_arm64",
            ]
        );
        assert!(text.contains("toolchain = \"@swift_linux_x86_64_to_linux_arm64//:toolchain\""));
    }

    #[test]
    fn a_target_names_the_exec_platform_of_a_cross_pair_with_exec_placeholders() {
        let mut table = two_platforms();
        table["platforms"]["linux_arm64"]["names"]["cpu_name"] = serde_json::json!("aarch64");
        table["platforms"]["linux_x86_64"]["names"]["cpu_name"] = serde_json::json!("x86_64");
        let manifest = serde_json::json!({"toolchains": {
            "type": "@rules_dx//swift:toolchain_type",
            "platforms": ["linux_arm64", "linux_x86_64"],
            "target": "@impl//:tc_{exec_cpu_name}_{cpu_name}_{exec_os}",
            "side": "both",
            "pairs": "all"
        }});
        let text = toolchains_build("swift", &manifest, &table).unwrap();
        assert!(text.contains("toolchain = \"@impl//:tc_x86_64_aarch64_linux\""));
        assert!(text.contains("toolchain = \"@impl//:tc_aarch64_aarch64_linux\""));
        let unknown = serde_json::json!({"toolchains": {
            "type": "t", "platforms": ["linux_arm64"], "target": "@h//:{exec_nope}"
        }});
        assert!(
            toolchains_build("x", &unknown, &table)
                .unwrap_err()
                .contains("{exec_nope}")
        );
    }

    #[test]
    fn constraints_apply_to_the_side_of_the_platform_they_name() {
        let table = two_platforms();
        let manifest = serde_json::json!({"toolchains": {
            "type": "t", "target": "@h_{platform}//:t", "side": "both",
            "platforms": ["linux_arm64", "linux_x86_64"],
            "cross": [["linux_arm64", "linux_x86_64"]],
            "constraints": {"platform": {"linux_arm64": ["@l//:abi"]}}
        }});
        let text = toolchains_build("x", &manifest, &table).unwrap();
        let cross = text
            .split("toolchain(")
            .find(|block| block.contains("@h_linux_arm64_to_linux_x86_64//:t"))
            .unwrap();
        assert_eq!(cross.matches("@l//:abi").count(), 1);
        assert!(
            cross
                .split("target_compatible_with")
                .next()
                .unwrap()
                .contains("@l//:abi")
        );
        let same = text
            .split("toolchain(")
            .find(|block| block.contains("@h_linux_arm64//:t"))
            .unwrap();
        assert_eq!(same.matches("@l//:abi").count(), 2);
    }

    #[test]
    fn a_variant_setting_makes_a_row_more_specific() {
        let manifest = serde_json::json!({"toolchains": {
            "type": "t", "target": "@h_{flavor}//:t", "platforms": ["linux_arm64"],
            "variants": {"flavor": {
                "plain": {},
                "gated": {"target_settings": ["@s//:on"]}
            }}
        }});
        let text = toolchains_build("x", &manifest, &sample_platforms()).unwrap();
        assert!(row_at(&text, "exec_linux_arm64_gated") < row_at(&text, "exec_linux_arm64_plain"));
    }

    #[test]
    fn cross_pairs_and_os_constraints_are_checked() {
        let table = two_platforms();
        let build = |toolchains: Value| {
            toolchains_build("x", &serde_json::json!({"toolchains": toolchains}), &table)
        };
        let base = serde_json::json!({"type": "t", "target": "@h_{platform}//:t", "platforms": ["linux_arm64"]});
        let with = |key: &str, value: Value| {
            let mut spec = base.clone();
            spec[key] = value;
            spec
        };
        assert!(
            build(with("pairs", serde_json::json!("all")))
                .unwrap_err()
                .contains("side both")
        );
        assert!(
            build(with("pairs", serde_json::json!("some")))
                .unwrap_err()
                .contains("same or all")
        );
        let mut lone = with("libc", serde_json::json!(["musl"]));
        let _unused = lone.as_object_mut().unwrap().remove("platforms");
        assert!(build(lone).unwrap_err().contains("needs platforms"));
        let text = build(with(
            "constraints",
            serde_json::json!({"os": {"linux": ["@l//:os"]}}),
        ))
        .unwrap();
        assert!(
            text.contains(
                "platform_constraints(\"linux_arm64\") + [\"@l//:os\"],\n    toolchain = "
            )
        );
        let duplicate = serde_json::json!({
            "type": "t", "target": "@h//:t", "platforms": ["linux_arm64"],
            "extra": [{"name": "x", "type": "u", "target": "@h//:u", "side": "exec"}, {"name": "x", "type": "v", "target": "@h//:v"}]
        });
        assert!(
            build(duplicate)
                .unwrap_err()
                .contains("two toolchains are named")
        );
    }
}
