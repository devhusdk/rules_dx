extern crate alloc;

use alloc::collections::{BTreeMap, BTreeSet};
use core::borrow::Borrow;
use core::fmt::Write as _;
use std::env;
use std::fs;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use dx_module_bazel::{Call, ModuleFile};
use serde_json::Value;

const REFRESH: &str =
    "by //core/modules:pins_data; refresh with dx run //core/modules:update_pins_data.";

const AGGREGATE: &str = "Generated from every dx_pins tag";

const ENTRY: &str = "Generated";

const QUALITY_PREFIX: &str = "dx_quality_";

const DATA_PACKAGE: &str = "//core/pins";

const PINS_OWNER: &str = "core";

const DATA_NAMES: &str = "PINS_DATA_NAMES in core/modules/BUILD.bazel";

const BINDINGS: [&str; 2] = ["dx_pins.", "dx_pins_dev."];

struct Rendered {
    data: BTreeMap<String, String>,
    main: String,
    quality: String,
}

struct Tables<'files> {
    archives: BTreeMap<String, &'files Value>,
    data: BTreeMap<String, &'files Value>,
    owners: BTreeMap<String, String>,
    pins: BTreeMap<String, &'files Value>,
    toolchains: BTreeMap<String, Value>,
}

fn quote(text: &str) -> Result<String, String> {
    serde_json::to_string(text).map_err(|error| error.to_string())
}

fn literal(out: &mut String, value: &Value, depth: usize) -> Result<(), String> {
    let inner = "    ".repeat(depth.saturating_add(1));
    let outer = "    ".repeat(depth);
    if let Some(flag) = value.as_bool() {
        out.push_str(if flag { "True" } else { "False" });
        Ok(())
    } else if value.is_null() {
        out.push_str("None");
        Ok(())
    } else if let Some(number) = value.as_number() {
        if number.is_i64() || number.is_u64() {
            out.push_str(&number.to_string());
            Ok(())
        } else {
            Err(format!("{number}: only integers are Starlark-safe"))
        }
    } else if let Some(text) = value.as_str() {
        out.push_str(&quote(text)?);
        Ok(())
    } else if let Some(items) = value.as_array() {
        if items.is_empty() {
            out.push_str("[]");
            return Ok(());
        }
        out.push_str("[\n");
        for item in items {
            out.push_str(&inner);
            literal(out, item, depth.saturating_add(1))?;
            out.push_str(",\n");
        }
        write!(out, "{outer}]").map_err(|error| error.to_string())
    } else {
        let map = value
            .as_object()
            .ok_or_else(|| format!("{value}: not a JSON value"))?;
        let mut entries: Vec<(&str, &Value)> =
            map.iter().map(|(key, item)| (key.as_str(), item)).collect();
        entries.sort_by(|left, right| left.0.cmp(right.0));
        dict_literal(out, &entries, depth)
    }
}

fn dict_literal(out: &mut String, entries: &[(&str, &Value)], depth: usize) -> Result<(), String> {
    if entries.is_empty() {
        out.push_str("{}");
        return Ok(());
    }
    let inner = "    ".repeat(depth.saturating_add(1));
    out.push_str("{\n");
    for (key, item) in entries {
        write!(out, "{inner}{}: ", quote(key)?).map_err(|error| error.to_string())?;
        literal(out, item, depth.saturating_add(1))?;
        out.push_str(",\n");
    }
    write!(out, "{}}}", "    ".repeat(depth)).map_err(|error| error.to_string())
}

fn path_of(label: &str) -> Result<String, String> {
    let rest = label
        .strip_prefix("//")
        .ok_or_else(|| format!("{label}: expected a //package:file label"))?;
    let (package, name) = rest
        .split_once(':')
        .ok_or_else(|| format!("{label}: expected a //package:file label"))?;
    Ok(if package.is_empty() {
        name.to_owned()
    } else {
        format!("{package}/{name}")
    })
}

fn required<'call>(call: &'call Call, key: &str) -> Result<&'call str, String> {
    call.str(key)
        .ok_or_else(|| format!("line {}: {} needs a literal {key}", call.line, call.name))
}

fn tables<'files>(
    module: &ModuleFile,
    files: &'files BTreeMap<String, Value>,
) -> Result<Tables<'files>, String> {
    let mut tables = Tables {
        archives: BTreeMap::new(),
        data: BTreeMap::new(),
        owners: BTreeMap::new(),
        pins: BTreeMap::new(),
        toolchains: BTreeMap::new(),
    };
    for call in module.calls() {
        let Some(kind) = BINDINGS
            .iter()
            .find_map(|prefix| call.name.strip_prefix(prefix))
        else {
            continue;
        };
        let name = required(call, "name")?.to_owned();
        let label = required(call, "pins")?;
        let path = path_of(label)?;
        let pins = files
            .get(&path)
            .ok_or_else(|| format!("{label}: add {path} to the pins_data inputs"))?;
        let table = match kind {
            "pin" => &mut tables.pins,
            "data" => &mut tables.data,
            "archive" => &mut tables.archives,
            _ => return Err(format!("line {}: dx_pins has no tag {kind}", call.line)),
        };
        let value = if kind == "archive" {
            let key = call.str("key").unwrap_or(&name);
            pins.get("archives")
                .and_then(|archives| archives.get(key))
                .ok_or_else(|| format!("{label}: no archives entry {key}"))?
        } else {
            pins
        };
        if table.insert(name.clone(), value).is_some() {
            return Err(format!(
                "line {}: dx_pins.{kind} {name} is declared twice",
                call.line
            ));
        }
        if kind == "data" {
            let owner = path.split('/').next().unwrap_or(&path);
            let _previous = tables.owners.insert(name.clone(), owner.to_owned());
        }
        if kind == "pin"
            && call.arg("build").is_some()
            && let Some(toolchain_type) = call.str("toolchain_type")
        {
            let compatible_with = call.str("compatible_with").unwrap_or("exec");
            let _previous = tables.toolchains.insert(
                name,
                serde_json::json!({
                    "compatible_with": compatible_with,
                    "toolchain_type": toolchain_type,
                }),
            );
        }
    }
    Ok(tables)
}

fn header(source: &str) -> String {
    format!("\"\"\"{source} {REFRESH}\"\"\"\n")
}

fn visibility(packages: &[&str]) -> String {
    let quoted: Vec<String> = packages
        .iter()
        .map(|package| format!("\"{package}\""))
        .collect();
    format!("\nvisibility([{}])\n", quoted.join(", "))
}

fn owner_visibility(owner: &str) -> String {
    let trees: BTreeSet<String> = [PINS_OWNER, owner]
        .into_iter()
        .map(|top| format!("//{top}/..."))
        .collect();
    visibility(&trees.iter().map(String::as_str).collect::<Vec<_>>())
}

fn render_value(out: &mut String, name: &str, value: &Value) -> Result<(), String> {
    write!(out, "\n{name} = ").map_err(|error| error.to_string())?;
    literal(out, value, 0)?;
    out.push('\n');
    Ok(())
}

fn render_decoded(
    out: &mut String,
    name: &str,
    table: &BTreeMap<&str, &Value>,
) -> Result<(), String> {
    let json = serde_json::to_string_pretty(table).map_err(|error| error.to_string())?;
    if json.contains("\"\"\"") {
        return Err(format!("{name}: a value holds three quotes in a row"));
    }
    write!(out, "\n{name} = json.decode(r\"\"\"\n{json}\n\"\"\")\n")
        .map_err(|error| error.to_string())
}

fn render_table<V: Borrow<Value>>(
    out: &mut String,
    name: &str,
    table: &BTreeMap<String, V>,
) -> Result<(), String> {
    let entries: Vec<(&str, &Value)> = table
        .iter()
        .map(|(key, value)| (key.as_str(), value.borrow()))
        .collect();
    write!(out, "\n{name} = ").map_err(|error| error.to_string())?;
    dict_literal(out, &entries, 0)?;
    out.push('\n');
    Ok(())
}

fn render(tables: &Tables<'_>) -> Result<Rendered, String> {
    let (quality, data): (BTreeMap<&str, &Value>, BTreeMap<&str, &Value>) = tables
        .data
        .iter()
        .map(|(name, value)| (name.as_str(), *value))
        .partition(|entry| entry.0.starts_with(QUALITY_PREFIX));
    let mut main = header(AGGREGATE);
    if !data.is_empty() {
        main.push('\n');
    }
    for name in data.keys() {
        writeln!(
            main,
            "load(\"{DATA_PACKAGE}:{name}.bzl\", _{name} = \"DATA\")"
        )
        .map_err(|error| error.to_string())?;
    }
    main.push_str(&visibility(&["//..."]));
    render_table(&mut main, "PINS", &tables.pins)?;
    main.push_str("\nDATA = {");
    for name in data.keys() {
        write!(main, "\n    \"{name}\": _{name},").map_err(|error| error.to_string())?;
    }
    main.push_str(if data.is_empty() { "}\n" } else { "\n}\n" });
    render_table(&mut main, "ARCHIVES", &tables.archives)?;
    render_table(&mut main, "TOOLCHAINS", &tables.toolchains)?;
    let mut quality_text = header(AGGREGATE);
    quality_text.push_str(&visibility(&["//core/..."]));
    render_decoded(&mut quality_text, "QUALITY_DATA", &quality)?;
    let mut files = BTreeMap::new();
    for (name, value) in data {
        let owner = tables.owners.get(name).map_or(PINS_OWNER, String::as_str);
        let mut text = header(ENTRY);
        text.push_str(&owner_visibility(owner));
        render_value(&mut text, "DATA", value)?;
        let _previous = files.insert(name.to_owned(), text);
    }
    Ok(Rendered {
        data: files,
        main,
        quality: quality_text,
    })
}

fn data_name(path: &str) -> Result<&str, String> {
    Path::new(path)
        .file_name()
        .and_then(|name| name.to_str())
        .and_then(|name| name.strip_suffix(".bzl"))
        .ok_or_else(|| format!("{path}: expected a <name>.bzl data output"))
}

fn write_data(rendered: &Rendered, outs: &[String]) -> Result<(), String> {
    let mut named = BTreeMap::new();
    for out in outs {
        let _previous = named.insert(data_name(out)?, out);
    }
    if let Some(missing) = rendered
        .data
        .keys()
        .find(|name| !named.contains_key(name.as_str()))
    {
        return Err(format!("dx_pins.data {missing}: add it to {DATA_NAMES}"));
    }
    if let Some(extra) = named
        .keys()
        .find(|name| !rendered.data.contains_key(**name))
    {
        return Err(format!(
            "{extra} is no dx_pins.data tag: drop it from {DATA_NAMES}"
        ));
    }
    for (name, text) in &rendered.data {
        if let Some(out) = named.get(name.as_str()) {
            fs::write(out, text).map_err(|error| format!("{out}: {error}"))?;
        }
    }
    Ok(())
}

fn read_json(path: &Path) -> Result<Value, String> {
    dx_atomic_fs::json::read_json(path).map_err(|error| error.to_string())
}

fn run(args: &[String]) -> Result<(), String> {
    let usage = || {
        "usage: pins_data <out.bzl> <quality_out.bzl> <MODULE.bazel> -- <pins.json>... -- <data/name.bzl>..."
            .to_owned()
    };
    let Some((head, rest)) = args.split_first_chunk::<4>() else {
        return Err(usage());
    };
    let [out, quality_out, module_path, separator] = head.each_ref();
    if separator != "--" {
        return Err(usage());
    }
    let mut parts = rest.splitn(2, |arg| arg == "--");
    let inputs = parts.next().unwrap_or_default();
    let data_outs = parts.next().ok_or_else(usage)?;
    let source =
        fs::read_to_string(module_path).map_err(|error| format!("{module_path}: {error}"))?;
    let module = ModuleFile::parse(&source).map_err(|error| format!("MODULE.bazel: {error}"))?;
    let mut files = BTreeMap::new();
    for path in inputs {
        let _previous = files.insert(path.clone(), read_json(&PathBuf::from(path))?);
    }
    let rendered = render(&tables(&module, &files)?)?;
    write_data(&rendered, data_outs)?;
    fs::write(out, &rendered.main).map_err(|error| format!("{out}: {error}"))?;
    fs::write(quality_out, &rendered.quality).map_err(|error| format!("{quality_out}: {error}"))
}

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            let _written = writeln!(io::stderr(), "pins_data: {error}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MODULE: &str = r#"
dx_pins = use_extension("//core:extensions.bzl", "dx_pins")
dx_pins.pin(name = "dx_tool", build = "//a:b", pins = "//a:pins.json", toolchain_type = "//a:type")
dx_pins.data(name = "dx_data", pins = "//a:pins.json")
dx_pins.data(name = "dx_quality_big", pins = "//a:pins.json")
dx_pins.archive(name = "dx_arch", key = "one", pins = "//a:pins.json")
"#;

    fn files() -> BTreeMap<String, Value> {
        BTreeMap::from([(
            "a/pins.json".to_owned(),
            serde_json::json!({"version": "1", "archives": {"one": {"sha256": "x", "n": 2}}}),
        )])
    }

    fn rendered() -> Rendered {
        let module = ModuleFile::parse(MODULE).expect("parse");
        render(&tables(&module, &files()).expect("tables")).expect("render")
    }

    #[test]
    fn renders_every_table_by_tag_name() {
        let text = rendered().main;
        assert!(text.contains("PINS = {\n    \"dx_tool\": {\n"));
        assert!(text.contains("DATA = {\n    \"dx_data\": _dx_data,\n}\n"));
        assert!(text.contains("ARCHIVES = {\n    \"dx_arch\": {\n        \"n\": 2,\n"));
        assert!(
            text.contains(
                "\"compatible_with\": \"exec\",\n        \"toolchain_type\": \"//a:type\""
            )
        );
    }

    #[test]
    fn each_data_entry_lives_in_its_own_file() {
        let rendered = rendered();
        assert!(
            rendered
                .main
                .contains("load(\"//core/pins:dx_data.bzl\", _dx_data = \"DATA\")\n")
        );
        assert_eq!(rendered.data.keys().collect::<Vec<_>>(), ["dx_data"]);
        let data = rendered.data.get("dx_data").expect("dx_data file");
        assert!(data.contains("DATA = {\n    \"archives\": {\n"), "{data}");
        assert!(
            data.contains("\nvisibility([\"//a/...\", \"//core/...\"])\n\nDATA = "),
            "{data}"
        );
        assert!(!data.contains("load("), "{data}");
        assert!(!data.contains(AGGREGATE), "{data}");
        assert!(rendered.main.starts_with("\"\"\"Generated from every "));
        assert!(rendered.quality.starts_with("\"\"\"Generated from every "));
    }

    #[test]
    fn data_pinned_under_the_owner_names_one_tree() {
        assert_eq!(owner_visibility("core"), "\nvisibility([\"//core/...\"])\n");
    }

    #[test]
    fn data_outputs_must_match_the_data_tags() {
        let rendered = rendered();
        let missing = write_data(&rendered, &[]).expect_err("error");
        assert!(
            missing.contains("dx_pins.data dx_data: add it to"),
            "{missing}"
        );
        let extra = write_data(
            &rendered,
            &["out/dx_data.bzl".to_owned(), "out/dx_gone.bzl".to_owned()],
        )
        .expect_err("error");
        assert!(extra.contains("dx_gone is no dx_pins.data tag"), "{extra}");
    }

    #[test]
    fn quality_data_lives_only_in_the_quality_file() {
        let rendered = rendered();
        assert!(
            rendered
                .quality
                .contains("QUALITY_DATA = json.decode(r\"\"\"\n{\n  \"dx_quality_big\": {\n")
        );
        assert!(!rendered.quality.contains("dx_data"));
        assert!(!rendered.main.contains("dx_quality_big"));
        assert!(!rendered.data.contains_key("dx_quality_big"));
    }

    #[test]
    fn a_pins_file_outside_the_inputs_is_named() {
        let module = ModuleFile::parse(MODULE).expect("parse");
        let error = tables(&module, &BTreeMap::new()).err().expect("error");
        assert!(error.contains("add a/pins.json"), "{error}");
    }

    #[test]
    fn a_repeated_tag_names_its_line() {
        let source =
            format!("{MODULE}dx_pins.data(name = \"dx_data\", pins = \"//a:pins.json\")\n");
        let module = ModuleFile::parse(&source).expect("parse");
        let line = module.calls().last().expect("repeated call").line;
        let error = tables(&module, &files()).err().expect("error");
        assert_eq!(
            error,
            format!("line {line}: dx_pins.data dx_data is declared twice")
        );
    }

    #[test]
    fn a_borrowed_table_renders_like_the_same_object() {
        let one = serde_json::json!({"b": [1, true], "a": null});
        let two = serde_json::json!({});
        let table = BTreeMap::from([("z".to_owned(), &one), ("m".to_owned(), &two)]);
        let mut borrowed = String::new();
        render_table(&mut borrowed, "T", &table).expect("table");
        let mut owned = String::new();
        let object = serde_json::json!({"z": one.clone(), "m": two.clone()});
        render_value(&mut owned, "T", &object).expect("value");
        assert_eq!(borrowed, owned);
        assert!(
            borrowed.starts_with("\nT = {\n    \"m\": {},\n    \"z\": {\n"),
            "{borrowed}"
        );
    }

    #[test]
    fn floats_are_refused() {
        let mut out = String::new();
        assert!(literal(&mut out, &serde_json::json!(1.5f64), 0).is_err());
    }
}
