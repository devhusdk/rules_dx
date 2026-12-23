use std::path::{Path, PathBuf};

use globset::{GlobBuilder, GlobSet, GlobSetBuilder};
use serde::Deserialize;
use serde_json::Value;
use url::Url;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Filetype {
    Json,
    Toml,
    Yaml,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawConfig {
    #[serde(default)]
    resources: Vec<RawResource>,
    schemas: Vec<RawSchema>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawSchema {
    #[serde(default)]
    files: Vec<String>,
    schema: String,
    url: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawResource {
    schema: String,
    url: Option<String>,
}

#[derive(Debug, Clone)]
pub struct Schema {
    pub globs: Vec<String>,
    pub matcher: GlobSet,
    pub path: PathBuf,
    pub url: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Resource {
    pub path: PathBuf,
    pub url: Option<String>,
}

#[derive(Debug, Clone)]
pub struct Config {
    pub resources: Vec<Resource>,
    pub schemas: Vec<Schema>,
}

fn staged_path(dir: &Path, rel: &str) -> Result<PathBuf, String> {
    let path = Path::new(rel);
    let climbs = rel.split(['/', '\\']).any(|part| part == "..");
    if rel.is_empty() || path.is_absolute() || rel.starts_with('/') || climbs {
        return Err(format!(
            "schema path '{rel}' must be relative to the config"
        ));
    }
    Ok(dir.join(rel))
}

fn check_url(url: &str) -> Result<(), String> {
    if url.starts_with("https://") || url.starts_with("http://") {
        Ok(())
    } else {
        Err(format!("url '{url}' must be an http(s) URL"))
    }
}

pub fn parse_config(path: &Path, bytes: &[u8]) -> Result<Config, String> {
    let shown = path.display();
    let raw: RawConfig = serde_json::from_slice(bytes)
        .map_err(|err| format!("{shown}: not a JSON Schema config: {err}"))?;
    let dir = path.parent().unwrap_or_else(|| Path::new(""));
    let mut schemas = Vec::new();
    let mut resources: Vec<Resource> = Vec::new();
    let mut add = |resource: Resource| -> Result<(), String> {
        match resources.iter().find(|known| known.path == resource.path) {
            Some(known) if known.url != resource.url => {
                if known.url.is_none() {
                    resources.retain(|existing| existing.path != resource.path);
                    resources.push(resource);
                    Ok(())
                } else if resource.url.is_none() {
                    Ok(())
                } else {
                    Err(format!(
                        "{shown}: '{}' is declared with two urls",
                        resource.path.display()
                    ))
                }
            }
            Some(_) => Ok(()),
            None => {
                resources.push(resource);
                Ok(())
            }
        }
    };
    for entry in raw.schemas {
        let schema_path =
            staged_path(dir, &entry.schema).map_err(|err| format!("{shown}: {err}"))?;
        if let Some(ref url) = entry.url {
            check_url(url).map_err(|err| format!("{shown}: {err}"))?;
        }
        if entry.files.is_empty() && entry.url.is_none() {
            return Err(format!(
                "{shown}: schema '{}' needs files, url, or both",
                entry.schema
            ));
        }
        let mut builder = GlobSetBuilder::new();
        for pattern in &entry.files {
            if pattern.is_empty() || pattern.starts_with('/') {
                return Err(format!(
                    "{shown}: files pattern '{pattern}' must be workspace-relative"
                ));
            }
            let glob = GlobBuilder::new(pattern)
                .literal_separator(true)
                .build()
                .map_err(|err| format!("{shown}: files pattern '{pattern}': {err}"))?;
            let _chained = builder.add(glob);
        }
        let matcher = builder
            .build()
            .map_err(|err| format!("{shown}: files patterns: {err}"))?;
        add(Resource {
            path: schema_path.clone(),
            url: entry.url.clone(),
        })?;
        schemas.push(Schema {
            path: schema_path,
            url: entry.url,
            globs: entry.files,
            matcher,
        });
    }
    for entry in raw.resources {
        let resource_path =
            staged_path(dir, &entry.schema).map_err(|err| format!("{shown}: {err}"))?;
        if let Some(ref url) = entry.url {
            check_url(url).map_err(|err| format!("{shown}: {err}"))?;
        }
        add(Resource {
            path: resource_path,
            url: entry.url,
        })?;
    }
    Ok(Config { resources, schemas })
}

#[must_use]
pub fn stand_in_url(config: &Config, url: &str) -> Option<String> {
    let resource = config
        .resources
        .iter()
        .find(|resource| resource.url.as_deref() == Some(url))?;
    Url::from_file_path(&resource.path).ok().map(String::from)
}

fn marker_value<'a>(line: &'a str, marker: &str) -> Option<&'a str> {
    let rest = line.split_once(marker)?.1;
    rest.split_whitespace().next()
}

fn unquote(text: &str) -> &str {
    text.trim().trim_matches(|ch| ch == '"' || ch == '\'')
}

pub fn declared_schema(bytes: &[u8], filetype: Filetype) -> Option<String> {
    let text = core::str::from_utf8(bytes).ok()?;
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    match filetype {
        Filetype::Json => match serde_json::from_str::<Value>(text).ok()? {
            Value::Object(map) => map.get("$schema")?.as_str().map(str::to_owned),
            Value::Null
            | Value::Bool(_)
            | Value::Number(_)
            | Value::String(_)
            | Value::Array(_) => None,
        },
        Filetype::Yaml => {
            let mut leading = true;
            for line in text.lines() {
                let trimmed = line.trim();
                if leading && trimmed.starts_with('#') {
                    if let Some(url) = marker_value(trimmed, "yaml-language-server:")
                        .and_then(|_| marker_value(trimmed, "$schema="))
                    {
                        return Some(url.to_owned());
                    }
                    continue;
                }
                if trimmed.is_empty() || trimmed == "---" {
                    continue;
                }
                leading = false;
                for key in ["$schema:", "\"$schema\":", "'$schema':"] {
                    if let Some(value) = line.strip_prefix(key) {
                        let value = value.split(" #").next().unwrap_or(value);
                        return Some(unquote(value).to_owned());
                    }
                }
            }
            None
        }
        Filetype::Toml => {
            for line in text.lines() {
                let trimmed = line.trim();
                if let Some(rest) = trimmed.strip_prefix("#:schema")
                    && let Some(url) = rest.split_whitespace().next()
                {
                    return Some(url.to_owned());
                }
            }
            let doc = toml_edit::Document::parse(text).ok()?;
            doc.as_item()
                .as_table()?
                .get("$schema")?
                .as_str()
                .map(str::to_owned)
        }
    }
}

#[inline]
#[must_use]
pub fn remote_schema(text: &[u8]) -> Option<String> {
    declared_schema(text, Filetype::Toml)
        .filter(|url| url.starts_with("https://") || url.starts_with("http://"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config(json: &str) -> Config {
        parse_config(Path::new("cfg/x.schemas.json"), json.as_bytes()).expect("config")
    }

    #[test]
    fn config_paths_join_the_config_directory() {
        let parsed = config(
            r#"{"schemas":[{"schema":"r/a.json","files":["c/*.json"],"url":"https://e.test/a.json"}],"resources":[{"schema":"r/b.json"}]}"#,
        );
        assert_eq!(parsed.schemas[0].path, Path::new("cfg/r/a.json"));
        assert_eq!(parsed.resources.len(), 2);
        assert_eq!(
            parsed.resources[0].url.as_deref(),
            Some("https://e.test/a.json")
        );
    }

    #[test]
    fn a_schema_declared_twice_is_one_resource_with_the_only_url() {
        const A: &str = "https://e.test/a.json";
        const B: &str = "https://e.test/b.json";
        for (name, first, second, want) in [
            ("url first", Some(A), None, Ok(Some(A))),
            ("url last", None, Some(A), Ok(Some(A))),
            ("same url", Some(A), Some(A), Ok(Some(A))),
            ("no url", None, None, Ok(None)),
            ("two urls", Some(A), Some(B), Err("declared with two urls")),
        ] {
            let json = serde_json::json!({
                "resources": [
                    { "schema": "a.json", "url": first },
                    { "schema": "other.json" },
                    { "schema": "a.json", "url": second },
                ],
                "schemas": [],
            });
            let parsed = parse_config(Path::new("cfg/c.json"), json.to_string().as_bytes());
            match (parsed, want) {
                (Ok(config), Ok(url)) => {
                    let urls: Vec<_> = config
                        .resources
                        .iter()
                        .filter(|resource| resource.path == Path::new("cfg/a.json"))
                        .map(|resource| resource.url.as_deref())
                        .collect();
                    assert_eq!(urls, [url], "{name}");
                    assert_eq!(config.resources.len(), 2, "{name}");
                }
                (Err(err), Err(reason)) => assert!(err.contains(reason), "{name}: {err}"),
                (parsed, _) => panic!("{name}: {parsed:?}"),
            }
        }
    }

    #[test]
    fn stand_in_url_names_the_staged_copy_of_a_declared_url() {
        let root = std::env::current_dir().expect("cwd").join("cfg");
        let parsed = parse_config(
            &root.join("x.schemas.json"),
            br#"{"schemas":[{"schema":"r/a.json","url":"https://e.test/a.json"}],"resources":[{"schema":"r/b.json","url":"https://e.test/b.json"}]}"#,
        )
        .expect("config");
        for (url, staged) in [
            ("https://e.test/a.json", "r/a.json"),
            ("https://e.test/b.json", "r/b.json"),
        ] {
            let found = stand_in_url(&parsed, url).expect("stand-in");
            let path = Url::parse(&found)
                .expect("url")
                .to_file_path()
                .expect("file url");
            assert_eq!(path, root.join(staged));
        }
        assert_eq!(stand_in_url(&parsed, "https://e.test/c.json"), None);
    }

    #[test]
    fn config_rejects_bad_input() {
        let bad = |json: &str| parse_config(Path::new("c.json"), json.as_bytes()).unwrap_err();
        assert!(bad(r#"{"schemas":[],"extra":1}"#).contains("extra"));
        assert!(bad(r#"{"schemas":[{"schema":"../a.json","files":["x"]}]}"#).contains("relative"));
        assert!(bad(r#"{"schemas":[{"schema":"a.json"}]}"#).contains("needs files"));
        assert!(bad(r#"{"schemas":[{"schema":"a.json","url":"ftp://x"}]}"#).contains("http(s)"));
        assert!(
            bad(r#"{"schemas":[],"resources":[{"schema":"a.json","url":"ftp://x"}]}"#)
                .contains("http(s)")
        );
        assert!(bad("nope").contains("not a JSON Schema config"));
    }

    #[test]
    fn declared_schema_in_each_format() {
        assert_eq!(
            declared_schema(
                b"# yaml-language-server: $schema=https://e.test/y.json\na: 1\n",
                Filetype::Yaml
            )
            .as_deref(),
            Some("https://e.test/y.json")
        );
        assert_eq!(
            declared_schema(
                b"---\n\"$schema\": \"https://e.test/k.json\"\n",
                Filetype::Yaml
            )
            .as_deref(),
            Some("https://e.test/k.json")
        );
        assert_eq!(
            declared_schema(b"#:schema https://e.test/t.json\na = 1\n", Filetype::Toml).as_deref(),
            Some("https://e.test/t.json")
        );
        assert_eq!(
            declared_schema(b"\"$schema\" = \"https://e.test/u.json\"\n", Filetype::Toml)
                .as_deref(),
            Some("https://e.test/u.json")
        );
        for (name, text, want) in [
            ("single quotes", "'$schema': 'x.json'\n", Some("x.json")),
            (
                "plain with a comment",
                "$schema: x.json # why\n",
                Some("x.json"),
            ),
            (
                "after a comment and a marker",
                "# why\n---\n\n$schema: x.json\n",
                Some("x.json"),
            ),
            (
                "comment after the content",
                "a: 1\n# yaml-language-server: $schema=x.json\n",
                None,
            ),
            ("nested key", "a:\n  $schema: x.json\n", None),
        ] {
            assert_eq!(
                declared_schema(text.as_bytes(), Filetype::Yaml).as_deref(),
                want,
                "{name}"
            );
        }
        assert_eq!(declared_schema(b"[1]", Filetype::Json), None);
        assert_eq!(declared_schema(b"a: 1\n", Filetype::Yaml), None);
    }
}
