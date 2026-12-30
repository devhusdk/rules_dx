use alloc::collections::{BTreeMap, BTreeSet};
use core::str::from_utf8;
use jsonc_parser::ParseOptions;
use serde_json::{Map, Value};

const PRIMITIVES: &[&str] = &[
    "null", "boolean", "int", "long", "float", "double", "bytes", "string",
];

#[derive(Default)]
struct Names {
    defined: BTreeSet<String>,
    used: BTreeSet<(String, String)>,
}

fn qualified(name: &str, namespace: &str) -> String {
    if name.contains('.') || namespace.is_empty() {
        name.to_owned()
    } else {
        format!("{namespace}.{name}")
    }
}

fn word<'doc>(schema: &'doc Map<String, Value>, key: &str) -> Option<&'doc str> {
    schema.get(key).and_then(Value::as_str)
}

impl Names {
    fn read(bytes: &[u8]) -> Option<Self> {
        let schema = jsonc_parser::parse_to_serde_value::<Option<Value>>(
            from_utf8(bytes).ok()?,
            &ParseOptions::default(),
        )
        .ok()??;
        let mut names = Self::default();
        names.visit(&schema, "");
        Some(names)
    }

    fn visit(&mut self, schema: &Value, namespace: &str) {
        match schema {
            Value::String(name) if !PRIMITIVES.contains(&name.as_str()) => {
                let _new = self.used.insert((name.clone(), namespace.to_owned()));
            }
            Value::Array(branches) => {
                for branch in branches {
                    self.visit(branch, namespace);
                }
            }
            Value::Object(members) => self.visit_object(members, namespace),
            _ => {}
        }
    }

    fn visit_object(&mut self, schema: &Map<String, Value>, namespace: &str) {
        match word(schema, "type") {
            Some("array") => self.visit_member(schema, "items", namespace),
            Some("map") => self.visit_member(schema, "values", namespace),
            Some("record" | "error" | "enum" | "fixed") => {
                let own = word(schema, "namespace").unwrap_or(namespace);
                let full = qualified(word(schema, "name").unwrap_or_default(), own);
                let inner = full.rsplit_once('.').map_or("", |parts| parts.0);
                for field in schema
                    .get("fields")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_object)
                {
                    self.visit_member(field, "type", inner);
                }
                let _new = self.defined.insert(full);
            }
            _ => self.visit_member(schema, "type", namespace),
        }
    }

    fn visit_member(&mut self, holder: &Map<String, Value>, key: &str, namespace: &str) {
        if let Some(schema) = holder.get(key) {
            self.visit(schema, namespace);
        }
    }
}

fn direct_needs(schemas: &[(&str, Option<&[u8]>)]) -> Vec<BTreeSet<usize>> {
    let read: Vec<Option<Names>> = schemas
        .iter()
        .map(|schema| schema.1.and_then(Names::read))
        .collect();
    let mut definers: BTreeMap<&str, BTreeSet<usize>> = BTreeMap::new();
    let mut unreadable = BTreeSet::new();
    for (at, names) in read.iter().enumerate() {
        let Some(found) = names else {
            let _new = unreadable.insert(at);
            continue;
        };
        for name in &found.defined {
            let _new = definers.entry(name).or_default().insert(at);
        }
    }
    read.iter()
        .map(|names| {
            let Some(found) = names else {
                return BTreeSet::new();
            };
            let shared = found
                .defined
                .iter()
                .filter_map(|name| definers.get(name.as_str()));
            let used = found.used.iter().map(|(name, namespace)| {
                definers
                    .get(qualified(name, namespace).as_str())
                    .or_else(|| definers.get(name.as_str()))
                    .unwrap_or(&unreadable)
            });
            shared.chain(used).flatten().copied().collect()
        })
        .collect()
}

fn visit_needs(
    at: usize,
    direct: &[BTreeSet<usize>],
    seen: &mut BTreeSet<usize>,
    ordered: &mut Vec<usize>,
) {
    if !seen.insert(at) {
        return;
    }
    for need in direct.get(at).into_iter().flatten() {
        visit_needs(*need, direct, seen, ordered);
    }
    ordered.push(at);
}

pub(super) fn needed_schemas<'name>(
    schemas: &[(&'name str, Option<&[u8]>)],
) -> BTreeMap<&'name str, Vec<&'name str>> {
    let direct = direct_needs(schemas);
    schemas
        .iter()
        .enumerate()
        .map(|(at, schema)| {
            let mut ordered = Vec::new();
            visit_needs(at, &direct, &mut BTreeSet::new(), &mut ordered);
            let needed = ordered
                .into_iter()
                .filter(|need| *need != at)
                .filter_map(|need| schemas.get(need))
                .map(|need| need.0)
                .collect();
            (schema.0, needed)
        })
        .collect()
}
