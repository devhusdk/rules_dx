use alloc::collections::{BTreeMap, BTreeSet};

use dx_error::{DxError, Location};
use dx_module_bazel::MODULE_BAZEL;

use crate::settings_table_gen::{DEFAULTS, OVERLAPS, SUPPORTED, TAGS, TOOLS};
use crate::table::FamilyTools;
use crate::tags::{Tag, failure};
use crate::values::misfit;
use crate::{CoverageMinimums, FamilySelection, Settings, choices, language_ids};

fn row<'table>(table: &'table [FamilyTools], language: &str) -> Option<&'table FamilyTools> {
    table.iter().find(|row| row.id == language)
}

fn owned(tools: &[&str]) -> Vec<String> {
    tools.iter().map(|tool| (*tool).to_owned()).collect()
}

fn pick(
    language: &str,
    capability: &str,
    entries: Option<&[String]>,
    base: &[&str],
    supported: &[&str],
) -> Result<Vec<String>, String> {
    let Some(entries) = entries else {
        return Ok(owned(base));
    };
    let is_edit = |entry: &&String| entry.starts_with(['+', '-']);
    let edits = entries.iter().any(|entry| is_edit(&entry));
    if edits && !entries.iter().all(|entry| is_edit(&entry)) {
        return Err(format!(
            "language `{language}` mixes `+`/`-` entries with plain tool names in `{capability}`; \
             use either a full list or only `+tool` and `-tool` entries"
        ));
    }
    let mut picked = if edits { owned(base) } else { Vec::new() };
    for entry in entries {
        let tool = entry.strip_prefix(['+', '-']).unwrap_or(entry);
        if !supported.contains(&tool) {
            return Err(format!(
                "language `{language}` has no `{capability}` tool `{tool}`; {}",
                choices(supported.iter().copied())
            ));
        }
        if edits {
            picked.retain(|kept| kept != tool);
        }
        if !entry.starts_with('-') && !picked.iter().any(|kept| kept == tool) {
            picked.push(tool.to_owned());
        }
    }
    Ok(picked)
}

fn select(language: &str, tag: &Tag) -> Result<FamilySelection, String> {
    let base = row(DEFAULTS, language);
    let supported = row(SUPPORTED, language);
    let tools = |capability: &str, of: fn(&FamilyTools) -> &'static [&'static str]| {
        pick(
            language,
            capability,
            tag.list(capability),
            base.map(of).unwrap_or_default(),
            supported.map(of).unwrap_or_default(),
        )
    };
    let lint = tools("lint", |row| row.lint)?;
    let typecheck = tools("typecheck", |row| row.typecheck)?;
    let format = tools("format", |row| row.format)?;
    Ok(FamilySelection {
        format,
        lint,
        typecheck,
    })
}

fn overlap(families: &BTreeMap<String, FamilySelection>) -> Option<(&'static str, String)> {
    OVERLAPS.iter().find_map(|overlap| {
        let family = families.get(overlap.family)?;
        let [first, second] = overlap.tools;
        let selected = |(tool, capability): (&str, &str)| {
            family
                .capabilities()
                .into_iter()
                .any(|(name, tools)| name == capability && tools.iter().any(|kept| kept == tool))
        };
        (selected(first) && selected(second)).then(|| {
            let message = format!(
                "language `{}` gives class `{}` two owners for `{}`: `{}` and `{}`; select one of them",
                overlap.family, overlap.class, overlap.concern, first.0, second.0
            );
            (overlap.family, message)
        })
    })
}

fn workspace_tag(tags: &[Tag]) -> Result<Option<&Tag>, DxError> {
    let mut found = tags.iter().filter(|tag| tag.name == "settings");
    let Some(settings) = found.next() else {
        return Ok(None);
    };
    if let Some(second) = found.next() {
        return Err(failure(
            &second.place,
            "the workspace has more than one `settings` tag; merge them into one",
        ));
    }
    for spec in TAGS.iter().filter(|spec| spec.name == settings.name) {
        for attr in spec.attrs {
            let value = settings.attrs.get(attr.name);
            if let Some(part) = value.and_then(|value| misfit(attr, value)) {
                return Err(failure(
                    &settings.place,
                    &format!(
                        "`{}` of `dx.settings` must be {}, not `{part}`",
                        attr.name, attr.wanted
                    ),
                ));
            }
        }
    }
    Ok(Some(settings))
}

fn skipped_tools(settings: Option<&Tag>) -> Result<&[String], DxError> {
    let Some(settings) = settings else {
        return Ok(&[]);
    };
    let skipped = settings.list("skip_tools").unwrap_or_default();
    match skipped.iter().find(|tool| !TOOLS.contains(&tool.as_str())) {
        Some(tool) => Err(failure(
            &settings.place,
            &format!(
                "`skip_tools` names the unknown tool `{tool}`; {}",
                choices(TOOLS.iter().copied())
            ),
        )),
        None => Ok(skipped),
    }
}

pub(crate) fn resolve(tags: &[Tag]) -> Result<Settings, DxError> {
    let settings = workspace_tag(tags)?;
    let skipped = skipped_tools(settings)?;
    let known = language_ids();
    let mut named: BTreeMap<&str, &Location> = BTreeMap::new();
    let mut disabled = BTreeSet::new();
    let mut families: BTreeMap<String, FamilySelection> = DEFAULTS
        .iter()
        .map(|row| {
            let tools = FamilySelection {
                format: owned(row.format),
                lint: owned(row.lint),
                typecheck: owned(row.typecheck),
            };
            (row.id.to_owned(), tools)
        })
        .collect();
    for tag in tags.iter().filter(|tag| tag.name == "tools") {
        let language = tag.text("language");
        let fail = |message: &str| failure(&tag.place, message);
        if !known.contains(language) {
            return Err(fail(&format!(
                "unknown language `{language}`; {}",
                choices(known.iter().copied())
            )));
        }
        if named.insert(language, &tag.place).is_some() {
            return Err(fail(&format!(
                "language `{language}` has more than one `tools` tag; merge them into one"
            )));
        }
        let tools = select(language, tag).map_err(|message| fail(&message))?;
        if tag.flag("disabled") {
            let _default = families.remove(language);
            let _new = disabled.insert(language.to_owned());
        } else {
            let _default = families.insert(language.to_owned(), tools);
        }
    }
    for family in families.values_mut() {
        for tools in [&mut family.format, &mut family.lint, &mut family.typecheck] {
            tools.retain(|tool| !skipped.contains(tool));
        }
    }
    if let Some((language, message)) = overlap(&families) {
        let module = Location::new(MODULE_BAZEL);
        return Err(failure(
            named.get(language).copied().unwrap_or(&module),
            &message,
        ));
    }
    let items = |key: &str| settings.map(|tag| tag.items(key)).unwrap_or_default();
    let percent = |key: &str| settings?.percent(key);
    let text = |key: &str| settings.map_or("", |tag| tag.text(key));
    let header = text("cache_key_header");
    Ok(Settings {
        allowed_large_files: items("allowed_large_files"),
        cache_key_header: (!header.is_empty()).then(|| header.to_owned()),
        conventional_commits: text("commits") == "conventional",
        coverage: CoverageMinimums {
            min: percent("coverage_min"),
            min_changed_lines: percent("coverage_min_changed_lines"),
        },
        disabled,
        families,
        generate_targets: items("generate_targets"),
        named: named.into_keys().map(str::to_owned).collect(),
    })
}
