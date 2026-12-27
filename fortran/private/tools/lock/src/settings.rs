use alloc::collections::{BTreeMap, BTreeSet};
use dx_lock::Error;
use serde_json::Value;

const DEFAULT_INCLUDE_DIR: &str = "include";

#[derive(Debug)]
pub(crate) struct Settings {
    defines: Vec<String>,
    include_dirs: Vec<String>,
    pub(crate) libraries: BTreeSet<String>,
    preprocess: bool,
    pub(crate) source_dir: String,
}

impl Settings {
    pub(crate) fn extra(&self) -> BTreeMap<String, Value> {
        let mut extra =
            BTreeMap::from([("fpm_source_dir".to_owned(), self.source_dir.clone().into())]);
        if !self.defines.is_empty() {
            let _previous: Option<Value> =
                extra.insert("fpm_defines".to_owned(), self.defines.clone().into());
        }
        if self.include_dirs != [DEFAULT_INCLUDE_DIR] {
            let _previous: Option<Value> = extra.insert(
                "fpm_include_dirs".to_owned(),
                self.include_dirs.clone().into(),
            );
        }
        if !self.libraries.is_empty() {
            let _previous: Option<Value> = extra.insert(
                "fpm_libs".to_owned(),
                self.libraries.iter().cloned().collect(),
            );
        }
        if self.preprocess {
            let _previous: Option<Value> = extra.insert("fpm_preprocess".to_owned(), true.into());
        }
        extra
    }
}

pub(crate) fn read(text: &str) -> Result<Settings, Error> {
    let data: toml::Table = toml::from_str(text).map_err(|error| Error::new(error.to_string()))?;
    let library = data.get("library");
    let source_dir = match library.and_then(|table| table.get("source-dir")) {
        Some(value) => directory("source-dir", value)?,
        None => "src".to_owned(),
    };
    let include_dirs = match library.and_then(|table| table.get("include-dir")) {
        Some(toml::Value::Array(values)) => values
            .iter()
            .map(|value| directory("include-dir", value))
            .collect::<Result<_, _>>()?,
        Some(value) => vec![directory("include-dir", value)?],
        None => vec![DEFAULT_INCLUDE_DIR.to_owned()],
    };
    let libraries = match data.get("build").and_then(|table| table.get("link")) {
        Some(toml::Value::String(name)) => Some(BTreeSet::from([name.clone()])),
        Some(value) => value.as_array().and_then(|names| {
            names
                .iter()
                .map(|name| name.as_str().map(str::to_owned))
                .collect()
        }),
        None => Some(BTreeSet::new()),
    }
    .ok_or_else(|| Error::new("link of [build] is not a string or a list of strings"))?;
    let cpp = data
        .get("preprocess")
        .and_then(|preprocess| preprocess.get("cpp"));
    let version = data.get("version").and_then(toml::Value::as_str);
    let defines = strings(cpp, "macros")?
        .into_iter()
        .map(|raw| with_version(raw, version))
        .collect::<Result<_, _>>()?;
    let preprocess = strings(cpp, "suffixes")?.iter().any(|suffix| {
        suffix
            .trim_start_matches('.')
            .starts_with(|first: char| first.is_ascii_lowercase())
    });
    Ok(Settings {
        defines,
        include_dirs,
        libraries,
        preprocess,
        source_dir,
    })
}

fn directory(key: &str, value: &toml::Value) -> Result<String, Error> {
    let raw = value
        .as_str()
        .ok_or_else(|| Error::new(format!("{key} of [library] is not a string")))?;
    let parts: Vec<&str> = raw
        .split('/')
        .filter(|part| !matches!(*part, "" | "."))
        .collect();
    if parts.is_empty()
        || parts.contains(&"..")
        || raw.starts_with('/')
        || raw.contains(['\\', ':'])
    {
        return Err(Error::new(format!(
            "{key} {raw:?} of [library] is not a directory below the package"
        )));
    }
    Ok(parts.join("/"))
}

fn strings<'text>(cpp: Option<&'text toml::Value>, key: &str) -> Result<Vec<&'text str>, Error> {
    let Some(value) = cpp.and_then(|table| table.get(key)) else {
        return Ok(Vec::new());
    };
    value
        .as_array()
        .and_then(|values| values.iter().map(toml::Value::as_str).collect())
        .ok_or_else(|| {
            Error::new(format!(
                "{key} of [preprocess.cpp] is not a list of strings"
            ))
        })
}

fn with_version(raw: &str, version: Option<&str>) -> Result<String, Error> {
    if !raw.contains("{version}") {
        return Ok(raw.to_owned());
    }
    version
        .filter(|text| text.starts_with(|first: char| first.is_ascii_digit()))
        .map(|text| raw.replace("{version}", text))
        .ok_or_else(|| {
            Error::new(format!(
                "macro {raw:?} of [preprocess.cpp] needs a version number in fpm.toml"
            ))
        })
}
