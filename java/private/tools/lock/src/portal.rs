use std::collections::BTreeSet;
use std::fs;

use dx_lock::{Download, Scratch};
use serde_json::{Value, json};

const MISSING: [&str; 2] = ["Could not find artifact ", "Unable to download "];

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Module {
    artifact: String,
    group: String,
    version: String,
}

impl Module {
    fn from_config(entry: &Value) -> Option<Self> {
        let field = |name: &str| entry.get(name).and_then(Value::as_str);
        Self::new(field("group")?, field("artifact")?, field("version")?)
    }

    fn from_coordinates(text: &str) -> Option<Self> {
        let parts: Vec<&str> = text.split(':').collect();
        let ([group, artifact, version]
        | [group, artifact, _, version]
        | [group, artifact, _, _, version]) = *parts.as_slice()
        else {
            return None;
        };
        Self::new(group, artifact, version)
    }

    fn new(group: &str, artifact: &str, version: &str) -> Option<Self> {
        let is_name = |part: &str| {
            part.starts_with(|first: char| first.is_ascii_alphanumeric() || first == '_')
                && part
                    .chars()
                    .all(|ch| ch.is_ascii_alphanumeric() || "._-+".contains(ch))
        };
        [group, artifact, version]
            .into_iter()
            .all(is_name)
            .then(|| Self {
                artifact: artifact.to_owned(),
                group: group.to_owned(),
                version: version.to_owned(),
            })
    }

    fn file(&self, extension: &str) -> String {
        let Self {
            artifact, version, ..
        } = self;
        format!("{}/{artifact}-{version}.{extension}", self.folder())
    }

    fn folder(&self) -> String {
        format!(
            "{}/{}/{}",
            self.group.replace('.', "/"),
            self.artifact,
            self.version
        )
    }
}

pub(crate) struct Portal<'run> {
    asked: BTreeSet<Module>,
    copies: Scratch,
    downloads: &'run dyn Download,
    plugins: BTreeSet<Module>,
    repositories: Vec<String>,
    url: String,
    uses_copies: bool,
}

impl<'run> Portal<'run> {
    pub(crate) fn new(
        url: &str,
        config: &str,
        is_plugin: fn(&str) -> bool,
        downloads: &'run dyn Download,
    ) -> Result<Option<Self>, String> {
        let config: Value = serde_json::from_str(config).map_err(|error| error.to_string())?;
        let plugins: Vec<&Value> = ["artifacts", "boms"]
            .into_iter()
            .flat_map(|key| listed(&config, key))
            .filter(|entry| {
                entry
                    .get("artifact")
                    .and_then(Value::as_str)
                    .is_some_and(is_plugin)
            })
            .collect();
        if plugins.is_empty() {
            return Ok(None);
        }
        Ok(Some(Self {
            asked: BTreeSet::new(),
            copies: Scratch::new().map_err(|error| error.to_string())?,
            downloads,
            plugins: plugins
                .into_iter()
                .filter_map(Module::from_config)
                .collect(),
            repositories: listed(&config, "repositories")
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect(),
            url: url.to_owned(),
            uses_copies: false,
        }))
    }

    pub(crate) fn copy_missing(&mut self, log: &str) -> Result<bool, String> {
        let mut wanted = missing(log);
        if !wanted.is_empty() {
            wanted.append(&mut self.plugins);
        }
        let mut copied = false;
        for module in wanted {
            if self.asked.insert(module.clone())
                && !self.is_elsewhere(&module)?
                && self.copy_module(&module)?
            {
                copied = true;
                self.uses_copies = true;
            }
        }
        Ok(copied)
    }

    fn is_elsewhere(&self, module: &Module) -> Result<bool, String> {
        for repository in &self.repositories {
            if self.read(repository, &module.file("pom"))?.is_some() {
                return Ok(true);
            }
        }
        Ok(false)
    }

    fn copy_module(&self, module: &Module) -> Result<bool, String> {
        let Some(pom) = self.read(&self.url, &module.file("pom"))? else {
            return Ok(false);
        };
        let jar = self.read(&self.url, &module.file("jar"))?;
        let folder = self.copies.set().join(module.folder());
        fs::create_dir_all(&folder).map_err(|error| format!("{}: {error}", folder.display()))?;
        for (extension, content) in [("pom", Some(pom)), ("jar", jar)] {
            if let Some(content) = content {
                let path = self.copies.set().join(module.file(extension));
                dx_atomic_fs::write_scratch(&path, &content)
                    .map_err(|error| format!("{}: {error}", path.display()))?;
            }
        }
        Ok(true)
    }

    fn read(&self, repository: &str, file: &str) -> Result<Option<Vec<u8>>, String> {
        let url = format!("{}/{file}", repository.trim_end_matches('/'));
        match self.downloads.bytes(&url) {
            Ok(content) => Ok(Some(content)),
            Err(error) if error.is_missing() => Ok(None),
            Err(error) => Err(format!("{url}: {error}")),
        }
    }

    pub(crate) fn with_copies(&self, config: &str) -> Result<String, String> {
        if !self.uses_copies {
            return Ok(config.to_owned());
        }
        let mut config: Value = serde_json::from_str(config).map_err(|error| error.to_string())?;
        if let Some(listed) = config.get_mut("repositories").and_then(Value::as_array_mut) {
            listed.push(json!(self.copies.set_url()));
        }
        serde_json::to_string_pretty(&config).map_err(|error| error.to_string())
    }

    pub(crate) fn with_portal_url(&self, lock: Vec<u8>) -> Result<Vec<u8>, String> {
        let text = String::from_utf8(lock)
            .map_err(|error| format!("the maven resolver output: {error}"))?;
        Ok(text.replace(&self.copies.set_url(), &self.url).into_bytes())
    }
}

fn listed<'json>(config: &'json Value, key: &str) -> impl Iterator<Item = &'json Value> {
    config
        .get(key)
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
}

fn missing(log: &str) -> BTreeSet<Module> {
    MISSING
        .into_iter()
        .flat_map(|marker| log.split(marker).skip(1))
        .filter_map(|rest| rest.split_whitespace().next())
        .filter_map(Module::from_coordinates)
        .collect()
}
