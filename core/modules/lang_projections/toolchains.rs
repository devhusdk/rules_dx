use crate::manifests::str_at;
use crate::platforms::{PlatformTable, constraint_call, label_list, platform_table};
use alloc::collections::BTreeMap;
use core::fmt::Write as _;
use core::iter;
use serde_json::Value;

pub(super) struct ToolchainRow {
    pub(super) exec: Option<Vec<String>>,
    exec_key: Option<String>,
    pub(super) name: String,
    pub(super) settings: Vec<String>,
    pub(super) target: Option<Vec<String>>,
    target_key: Option<String>,
    pub(super) toolchain: String,
    pub(super) toolchain_type: String,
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
            Some(own) if own.is_empty() && main.is_some() => None,
            Some(own) if own.is_empty() => {
                return Err(format!("{lang}: toolchains platforms is empty"));
            }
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

pub(super) fn toolchain_rows(
    lang: &str,
    manifest: &Value,
    platform_rows: &PlatformTable,
) -> Result<Vec<ToolchainRow>, String> {
    let spec = manifest
        .get("toolchains")
        .ok_or_else(|| format!("{lang} has no toolchains block"))?;
    let mut kinds = vec![toolchain_kind(lang, spec, None, None)?];
    for extra in spec["extra"].as_array().into_iter().flatten() {
        let name = str_at(&extra["name"], "toolchains extra name")?;
        kinds.push(toolchain_kind(lang, extra, Some(name), kinds.first())?);
    }
    let mut rows = Vec::new();
    for kind in &kinds {
        rows.extend(kind_rows(lang, kind, platform_rows)?);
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
    Ok(rows)
}

pub(super) fn build_header(lang: &str) -> String {
    format!(
        "# gazelle:ignore\n# Generated from {lang}/lang.json and platforms/platforms.json by //core/modules:lang_projections; refresh with `bazel run //core/modules:update_lang_projections`.\n\nexports_files(\n    [\"BUILD.bazel\"],\n    visibility = [\n        \"//:__pkg__\",\n        \"//core/modules:__pkg__\",\n    ],\n)\n\nfilegroup(\n    name = \"module_srcs\",\n    srcs = [\"BUILD.bazel\"],\n    visibility = [\"//:__pkg__\"],\n)\n"
    )
}

pub(super) fn toolchains_build(
    lang: &str,
    manifest: &Value,
    table: &Value,
) -> Result<String, String> {
    let platform_rows = platform_table(table)?;
    let rows = toolchain_rows(lang, manifest, &platform_rows)?;
    let mut text = build_header(lang);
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
