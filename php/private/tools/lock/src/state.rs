use super::{NOTIFICATION_URL, Version, is_platform};
use crate::content_hash::{content_hash, members, values};
use alloc::collections::BTreeMap;
use serde_json::Value;

const README: [&str; 3] = [
    "This file locks the dependencies of your project to a known state",
    "Read more about it at https://getcomposer.org/doc/01-basic-usage.md#installing-dependencies",
    "This file is @generated automatically",
];

const PLUGIN_API: &str = "2.6.0";

const PUBLISHED_TIME_SINCE: &str = "2.11.0";

const PACKAGE_FIELDS: [&str; 32] = [
    "name",
    "version",
    "target-dir",
    "source",
    "dist",
    "require",
    "conflict",
    "provide",
    "replace",
    "require-dev",
    "suggest",
    "default-branch",
    "bin",
    "type",
    "extra",
    "autoload",
    "autoload-dev",
    "notification-url",
    "include-path",
    "php-ext",
    "archive",
    "scripts",
    "license",
    "authors",
    "description",
    "homepage",
    "keywords",
    "support",
    "funding",
    "abandoned",
    "time",
    "published-time",
];

const SOURCE_FIELDS: [&str; 5] = ["type", "url", "reference", "shasum", "mirrors"];

pub(super) enum Json {
    List(Vec<Self>),
    Object(Vec<(String, Self)>),
    Scalar(String),
}

pub(super) struct State {
    pub(super) dev: BTreeMap<String, Json>,
    pub(super) packages: BTreeMap<String, Json>,
    plugin_api: String,
}

impl Json {
    fn read(text: &str) -> Self {
        match text.as_bytes().first() {
            Some(b'{') => {
                let found = members(text);
                if found.is_empty() {
                    return Self::List(Vec::new());
                }
                Self::Object(
                    found
                        .into_iter()
                        .map(|(name, value)| (name, Self::read(value)))
                        .collect(),
                )
            }
            Some(b'[') => Self::List(values(text).map(Self::read).collect()),
            Some(b'"') => Self::string(&serde_json::from_str::<String>(text).unwrap_or_default()),
            _ => Self::Scalar(text.to_owned()),
        }
    }

    fn string(text: &str) -> Self {
        Self::Scalar(quoted(text))
    }

    fn is_absent(&self) -> bool {
        match self {
            Self::List(items) => items.is_empty(),
            Self::Object(found) => found.is_empty(),
            Self::Scalar(text) => matches!(text.as_str(), "null" | "false" | "\"\""),
        }
    }

    fn write(&self, depth: usize, out: &mut String) {
        let (open, close, items): (_, _, Vec<(Option<&str>, &Self)>) = match self {
            Self::Scalar(text) => return out.push_str(text),
            Self::List(items) => ('[', ']', items.iter().map(|item| (None, item)).collect()),
            Self::Object(found) => (
                '{',
                '}',
                found
                    .iter()
                    .map(|(name, value)| (Some(name.as_str()), value))
                    .collect(),
            ),
        };
        out.push(open);
        let inner = depth.saturating_add(1);
        for (index, (name, value)) in items.iter().enumerate() {
            if index > 0 {
                out.push(',');
            }
            new_line(inner, out);
            if let Some(name) = name {
                out.push_str(&quoted(name));
                out.push_str(": ");
            }
            value.write(inner, out);
        }
        if !items.is_empty() {
            new_line(depth, out);
        }
        out.push(close);
    }
}

impl State {
    pub(super) fn after(old: &Value) -> Self {
        Self {
            dev: BTreeMap::new(),
            packages: BTreeMap::new(),
            plugin_api: old
                .get("plugin-api-version")
                .and_then(Value::as_str)
                .unwrap_or(PLUGIN_API)
                .to_owned(),
        }
    }

    pub(super) fn package(&self, name: &str, metadata: &str, index: usize) -> (String, Json) {
        let release = release(name, metadata, index);
        let pretty = release
            .get("name")
            .and_then(|text| serde_json::from_str(text).ok())
            .unwrap_or_else(|| name.to_owned());
        let dates = Version::parse(&self.plugin_api) >= Version::parse(PUBLISHED_TIME_SINCE);
        let fields = PACKAGE_FIELDS
            .into_iter()
            .filter(|field| dates || *field != "published-time")
            .filter_map(|field| {
                let value = match field {
                    "name" => Json::string(&pretty),
                    "notification-url" => Json::string(NOTIFICATION_URL),
                    _ => match release.get(field) {
                        Some(text) => package_field(field, text),
                        None if field == "type" => Json::string("library"),
                        None => return None,
                    },
                };
                (!value.is_absent()).then(|| (field.to_owned(), value))
            })
            .collect();
        (pretty, Json::Object(fields))
    }

    pub(super) fn text(self, manifest: &str, stability: &str) -> String {
        let root: BTreeMap<String, &str> = members(manifest).into_iter().collect();
        let prefer_stable = root.get("prefer-stable") == Some(&"true");
        let overrides = root
            .get("config")
            .and_then(|config| member(config, "platform"))
            .map(Json::read)
            .filter(|platform| !platform.is_absent());
        let platform = |key: &str| platform(root.get(key).copied().unwrap_or_default());
        let fields = [
            ("_readme", Some(Json::List(README.map(Json::string).into()))),
            ("content-hash", Some(Json::string(&content_hash(manifest)))),
            (
                "packages",
                Some(Json::List(self.packages.into_values().collect())),
            ),
            (
                "packages-dev",
                Some(Json::List(self.dev.into_values().collect())),
            ),
            ("aliases", Some(Json::List(Vec::new()))),
            ("minimum-stability", Some(Json::string(stability))),
            ("stability-flags", Some(Json::Object(Vec::new()))),
            (
                "prefer-stable",
                Some(Json::Scalar(prefer_stable.to_string())),
            ),
            ("prefer-lowest", Some(Json::Scalar(false.to_string()))),
            ("platform", Some(platform("require"))),
            ("platform-dev", Some(platform("require-dev"))),
            ("platform-overrides", overrides),
            ("plugin-api-version", Some(Json::string(&self.plugin_api))),
        ];
        let mut out = String::new();
        Json::Object(
            fields
                .into_iter()
                .filter_map(|(name, value)| Some((name.to_owned(), value?)))
                .collect(),
        )
        .write(0, &mut out);
        out.push('\n');
        out
    }
}

fn links(text: &str) -> impl Iterator<Item = (String, Json)> {
    members(text)
        .into_iter()
        .filter(|link| link.1.starts_with('"'))
        .map(|(name, constraint)| (name.to_ascii_lowercase(), Json::read(constraint)))
}

fn member<'text>(object: &'text str, name: &str) -> Option<&'text str> {
    members(object)
        .into_iter()
        .find_map(|(key, value)| (key == name).then_some(value))
}

fn new_line(depth: usize, out: &mut String) {
    out.push('\n');
    out.push_str(&"    ".repeat(depth));
}

fn package_field(field: &str, text: &str) -> Json {
    match (field, Json::read(text)) {
        ("source" | "dist", Json::Object(mut found)) => {
            found.retain(|(key, value)| {
                SOURCE_FIELDS.contains(&key.as_str())
                    && !matches!(value, Json::Scalar(scalar) if scalar == "null")
            });
            found.sort_by_key(|(key, _)| SOURCE_FIELDS.iter().position(|known| known == key));
            Json::Object(found)
        }
        ("require" | "conflict" | "provide" | "replace" | "require-dev", Json::Object(_)) => {
            let sorted: BTreeMap<String, Json> = links(text).collect();
            Json::Object(sorted.into_iter().collect())
        }
        ("suggest", Json::Object(mut found)) => {
            found.sort_by(|left, right| left.0.cmp(&right.0));
            Json::Object(found)
        }
        ("keywords", Json::List(_)) => {
            let mut words: Vec<String> = values(text)
                .filter_map(|word| serde_json::from_str(word).ok())
                .collect();
            words.sort();
            Json::List(words.iter().map(|word| Json::string(word)).collect())
        }
        (_, value) => value,
    }
}

fn platform(requires: &str) -> Json {
    Json::Object(
        links(requires)
            .filter(|link| is_platform(&link.0))
            .collect(),
    )
}

fn quoted(text: &str) -> String {
    Value::from(text)
        .to_string()
        .replace('\u{2028}', "\\u2028")
        .replace('\u{2029}', "\\u2029")
}

fn release<'text>(name: &str, metadata: &'text str, index: usize) -> BTreeMap<String, &'text str> {
    let list = member(metadata, "packages")
        .and_then(|packages| member(packages, name))
        .unwrap_or_default();
    if member(metadata, "minified").is_none() {
        return values(list)
            .nth(index)
            .into_iter()
            .flat_map(members)
            .collect();
    }
    let mut found: BTreeMap<String, &str> = values(list)
        .take(index.saturating_add(1))
        .flat_map(members)
        .collect();
    found.retain(|_, value| *value != "\"__unset\"");
    found
}
