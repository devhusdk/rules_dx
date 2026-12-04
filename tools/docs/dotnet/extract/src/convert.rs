use crate::DotnetExtractError;
use crate::types::{Api, Item, SCHEMA, parse_api};
use alloc::collections::{BTreeMap, BTreeSet};
use core::fmt::Write as _;
use documentation_ir::escape_id_segment;
use documentation_ir::proto::{
    DocIr, Extension, Param, Relations, Returns, SourceRef, Symbol, SymbolKind, Visibility,
};
use documentation_ir::tool::Source;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Settings {
    pub(super) config: String,
    pub(super) language: String,
    pub(super) package: String,
    pub(super) sources: Vec<Source>,
}

pub(super) fn convert(json: &str, settings: &Settings) -> Result<DocIr, DotnetExtractError> {
    let api = parse_api(json)?;
    if api.language != settings.language {
        return Err(DotnetExtractError::LanguageMismatch {
            found: api.language,
            expected: settings.language.clone(),
        });
    }
    if api.items.is_empty() {
        return Err(DotnetExtractError::NoItems);
    }
    let ids = assign_ids(&api, settings)?;
    let mut symbols = Vec::with_capacity(api.items.len());
    for item in &api.items {
        symbols.push(symbol(&api, item, &ids, settings)?);
    }
    symbols.sort_by(|left, right| left.id.cmp(&right.id));
    let shard = DocIr {
        language: settings.language.clone(),
        package: settings.package.clone(),
        symbols,
    };
    documentation_ir::validate_shard(&shard).map_err(DotnetExtractError::InvalidIr)?;
    Ok(shard)
}

fn assign_ids(
    api: &Api,
    settings: &Settings,
) -> Result<BTreeMap<String, String>, DotnetExtractError> {
    let by_doc_id: BTreeMap<&str, &Item> = {
        let mut map = BTreeMap::new();
        for item in &api.items {
            if map.insert(item.doc_id.as_str(), item).is_some() {
                return Err(DotnetExtractError::DuplicateDocId {
                    doc_id: item.doc_id.clone(),
                });
            }
        }
        map
    };
    let mut siblings: BTreeMap<(Option<&str>, &str), usize> = BTreeMap::new();
    for item in &api.items {
        let count = siblings
            .entry((item.parent_doc_id.as_deref(), item.name.as_str()))
            .or_default();
        *count = count.saturating_add(1);
    }
    let mut ids = BTreeMap::new();
    let mut folded: BTreeMap<String, String> = BTreeMap::new();
    for item in &api.items {
        let mut segments = Vec::new();
        let mut current = item;
        for _ in 0..=api.items.len() {
            let overloaded = siblings
                .get(&(current.parent_doc_id.as_deref(), current.name.as_str()))
                .is_some_and(|count| *count > 1);
            segments.push(segment_group(current, overloaded)?);
            match current.parent_doc_id.as_deref() {
                None => break,
                Some(parent) => {
                    current = by_doc_id.get(parent).copied().ok_or_else(|| {
                        DotnetExtractError::UnknownParent {
                            doc_id: current.doc_id.clone(),
                            parent: parent.to_owned(),
                        }
                    })?;
                }
            }
        }
        if current.parent_doc_id.is_some() {
            return Err(DotnetExtractError::ParentCycle {
                doc_id: item.doc_id.clone(),
            });
        }
        segments.reverse();
        let id = format!(
            "{}:{}:{}",
            settings.language,
            settings.package,
            segments.join(".")
        );
        if let Some(other) = folded.insert(id.to_ascii_lowercase(), item.doc_id.clone()) {
            return Err(DotnetExtractError::IdCollision {
                other,
                doc_id: item.doc_id.clone(),
                id,
            });
        }
        ids.extend([(item.doc_id.clone(), id)]);
    }
    Ok(ids)
}

fn segment_group(item: &Item, overloaded: bool) -> Result<String, DotnetExtractError> {
    if item.name.is_empty() {
        return Err(DotnetExtractError::EmptyName {
            doc_id: item.doc_id.clone(),
        });
    }
    if item.kind == "namespace" {
        return Ok(item
            .name
            .split('.')
            .map(escape_id_segment)
            .collect::<Vec<_>>()
            .join("."));
    }
    let mut segment = escape_id_segment(&item.name);
    if overloaded {
        let hex: String = dx_digest::sha256_hex(item.doc_id.as_bytes())
            .chars()
            .take(8)
            .collect();
        segment.push_str("~~");
        segment.push_str(&hex);
    }
    Ok(segment)
}

fn symbol_kind(kind: &str) -> Result<SymbolKind, DotnetExtractError> {
    Ok(match kind {
        "class" | "struct" | "record" => SymbolKind::Class,
        "interface" => SymbolKind::Interface,
        "enum" | "union" => SymbolKind::Enum,
        "enum_field" | "union_case" => SymbolKind::EnumVariant,
        "method" | "constructor" | "operator" => SymbolKind::Method,
        "property" | "indexer" | "event" => SymbolKind::Property,
        "field" => SymbolKind::Field,
        "const" => SymbolKind::Constant,
        "delegate" | "abbreviation" => SymbolKind::TypeAlias,
        "namespace" | "module" => SymbolKind::Module,
        "function" => SymbolKind::Function,
        other => {
            return Err(DotnetExtractError::UnknownKind {
                kind: other.to_owned(),
            });
        }
    })
}

fn normalize(path: &str) -> String {
    let slashed = path.replace('\\', "/");
    slashed.strip_prefix("./").unwrap_or(&slashed).to_owned()
}

fn source_ref(item: &Item, settings: &Settings) -> Result<Option<SourceRef>, DotnetExtractError> {
    if item.file.is_empty() {
        return Ok(None);
    }
    let file = normalize(&item.file);
    let found = settings.sources.iter().find(|source| {
        let exec = normalize(&source.exec_path);
        file == exec || file.ends_with(&format!("/{exec}"))
    });
    let Some(source) = found else {
        return Err(DotnetExtractError::UndeclaredSource {
            doc_id: item.doc_id.clone(),
            file: item.file.clone(),
        });
    };
    Ok(Some(SourceRef {
        file: source.rel.clone(),
        line: item.line,
        generated: source.generated,
    }))
}

fn join_docs(item: &Item) -> String {
    [item.summary.trim(), item.remarks.trim()]
        .into_iter()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("\n\n")
}

fn symbol(
    api: &Api,
    item: &Item,
    ids: &BTreeMap<String, String>,
    settings: &Settings,
) -> Result<Symbol, DotnetExtractError> {
    let lang = &settings.language;
    let id = ids
        .get(&item.doc_id)
        .cloned()
        .ok_or_else(|| DotnetExtractError::NoId {
            doc_id: item.doc_id.clone(),
        })?;
    let mut config = format!("assembly={};api={SCHEMA}", api.assembly);
    if !settings.config.is_empty() {
        write!(config, ";config={}", settings.config).unwrap_or_default();
    }
    let mut missing: BTreeSet<String> = item.incomplete.iter().cloned().collect();
    if item.summary.trim().is_empty() {
        missing.extend(["summary".to_owned()]);
    }
    let mut extensions = vec![Extension {
        key: format!("{lang}.config"),
        value: config.into_bytes(),
    }];
    extensions.push(Extension {
        key: format!("{lang}.incomplete"),
        value: missing
            .into_iter()
            .collect::<Vec<_>>()
            .join(";")
            .into_bytes(),
    });
    extensions.sort_by(|left, right| left.key.cmp(&right.key));
    let member_of = item
        .parent_doc_id
        .iter()
        .filter_map(|parent| ids.get(parent).cloned())
        .collect();
    let mut implements: Vec<String> = item
        .implements
        .iter()
        .filter_map(|target| ids.get(target).cloned())
        .collect();
    implements.sort();
    implements.dedup();
    let relations = Relations {
        member_of,
        implements,
        reexported_as: Vec::new(),
    };
    Ok(Symbol {
        id,
        kind: i32::from(symbol_kind(&item.kind)?),
        signature_text: item.signature.clone(),
        doc_markdown: join_docs(item),
        params: item
            .params
            .iter()
            .map(|param| Param {
                name: param.name.clone(),
                r#type: param.type_name.clone(),
                doc: param.doc.trim().to_owned(),
            })
            .collect(),
        returns: item.returns.as_ref().map(|returns| Returns {
            r#type: returns.type_name.clone(),
            doc: returns.doc.trim().to_owned(),
        }),
        examples: item.examples.clone(),
        source: source_ref(item, settings)?,
        visibility: i32::from(Visibility::Public),
        relations: Some(relations),
        extensions,
        display_name: item.display_name.clone(),
    })
}
