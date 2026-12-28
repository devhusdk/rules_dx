use alloc::collections::BTreeMap;
use core::fmt::Write as _;
use md5::{Digest as _, Md5};
use serde_json::{Deserializer, Value};

const RELEVANT: [&str; 11] = [
    "conflict",
    "extra",
    "minimum-stability",
    "name",
    "prefer-stable",
    "provide",
    "replace",
    "repositories",
    "require",
    "require-dev",
    "version",
];

pub(super) fn content_hash(manifest: &str) -> String {
    let members = members(manifest);
    let mut content: BTreeMap<&str, String> = members
        .iter()
        .filter(|member| RELEVANT.contains(&member.0.as_str()))
        .map(|member| (member.0.as_str(), php_json(member.1)))
        .collect();
    let platform = members
        .iter()
        .find(|member| member.0 == "config")
        .and_then(|config| {
            self::members(config.1)
                .into_iter()
                .find(|member| member.0 == "platform" && member.1 != "null")
        });
    if let Some((key, value)) = platform {
        drop(content.insert("config", php_object([(key.as_str(), php_json(value))])));
    }
    let digest = Md5::digest(php_object(content).as_bytes());
    digest.iter().fold(String::new(), |mut hex, byte| {
        write!(hex, "{byte:02x}").unwrap_or_default();
        hex
    })
}

// Why: Composer hashes what PHP's json_encode writes, with the members in the order of the file. serde_json's Map sorts them.
pub(super) fn members(object: &str) -> Vec<(String, &str)> {
    let mut found: Vec<(String, &str)> = Vec::new();
    let mut values = values(object);
    while let (Some(key), Some(value)) = (values.next(), values.next()) {
        let Ok(name) = serde_json::from_str::<String>(key) else {
            break;
        };
        match found.iter_mut().find(|member| member.0 == name) {
            Some(member) => member.1 = value,
            None => found.push((name, value)),
        }
    }
    found
}

fn php_json(json: &str) -> String {
    match json.as_bytes().first() {
        Some(b'{') => {
            let members = members(json);
            if members.is_empty() {
                return "[]".to_owned();
            }
            php_object(
                members
                    .iter()
                    .map(|member| (member.0.as_str(), php_json(member.1))),
            )
        }
        Some(b'[') => {
            let items: Vec<String> = values(json).map(php_json).collect();
            format!("[{}]", items.join(","))
        }
        Some(b'"') => php_string(&serde_json::from_str::<String>(json).unwrap_or_default()),
        _ => json.to_owned(),
    }
}

fn php_object<'name>(members: impl IntoIterator<Item = (&'name str, String)>) -> String {
    let members: Vec<String> = members
        .into_iter()
        .map(|(name, value)| format!("{}:{value}", php_string(name)))
        .collect();
    format!("{{{}}}", members.join(","))
}

fn php_string(text: &str) -> String {
    let quoted = Value::from(text).to_string().replace('/', "\\/");
    let mut out = String::with_capacity(quoted.len());
    for letter in quoted.chars() {
        if letter.is_ascii() {
            out.push(letter);
            continue;
        }
        for unit in letter.encode_utf16(&mut [0; 2]) {
            write!(out, "\\u{unit:04x}").unwrap_or_default();
        }
    }
    out
}

pub(super) fn values(json: &str) -> impl Iterator<Item = &str> {
    let mut rest = json.trim_start().get(1..).unwrap_or_default();
    core::iter::from_fn(move || {
        rest = rest.trim_start_matches([' ', '\t', '\r', '\n', ',', ':']);
        let mut stream = Deserializer::from_str(rest).into_iter::<Value>();
        drop(stream.next()?.ok()?);
        let (value, after) = rest.split_at_checked(stream.byte_offset())?;
        rest = after;
        Some(value)
    })
}
