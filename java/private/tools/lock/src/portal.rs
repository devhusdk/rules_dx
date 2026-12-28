use std::collections::BTreeSet;
use std::{fs, iter};

use dx_lock::{Download, Scratch};
use serde_json::{Value, json};

const MISSING: [&str; 2] = ["Could not find artifact ", "Unable to download "];

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Module {
    artifact: String,
    classifier: Option<String>,
    group: String,
    kind: Option<String>,
    version: String,
}

impl Module {
    fn from_config(entry: &Value) -> Option<Self> {
        let field = |name: &str| entry.get(name).and_then(Value::as_str);
        Self::new(
            [field("group")?, field("artifact")?, field("version")?],
            field("packaging"),
            field("classifier"),
        )
    }

    fn from_coordinates(text: &str) -> Option<Self> {
        let parts: Vec<&str> = text.split(':').collect();
        match *parts.as_slice() {
            [group, artifact, version] => Self::new([group, artifact, version], None, None),
            [group, artifact, kind, version] => {
                Self::new([group, artifact, version], Some(kind), None)
            }
            [group, artifact, kind, classifier, version] => {
                Self::new([group, artifact, version], Some(kind), Some(classifier))
            }
            _ => None,
        }
    }

    fn new(
        [group, artifact, version]: [&str; 3],
        kind: Option<&str>,
        classifier: Option<&str>,
    ) -> Option<Self> {
        let is_name = |part: &str| {
            part.starts_with(|first: char| first.is_ascii_alphanumeric() || first == '_')
                && part
                    .chars()
                    .all(|ch| ch.is_ascii_alphanumeric() || "._-+".contains(ch))
        };
        [group, artifact, version]
            .into_iter()
            .chain(kind)
            .chain(classifier)
            .all(is_name)
            .then(|| Self {
                artifact: artifact.to_owned(),
                classifier: classifier.map(str::to_owned),
                group: group.to_owned(),
                kind: kind
                    .filter(|kind| !["jar", "pom"].contains(kind))
                    .map(str::to_owned),
                version: version.to_owned(),
            })
    }

    fn file(&self, ending: &str) -> String {
        let Self {
            artifact, version, ..
        } = self;
        format!("{}/{artifact}-{version}{ending}", self.folder())
    }

    fn own_file(&self) -> Option<String> {
        let kind = self.kind.as_deref().unwrap_or("jar");
        match self.classifier.as_deref() {
            Some(classifier) => Some(self.file(&format!("-{classifier}.{kind}"))),
            None => self.kind.is_some().then(|| self.file(&format!(".{kind}"))),
        }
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
            repositories: repositories(&config),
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
                && !is_in(&self.repositories, &module, self.downloads)?
                && self.copy_module(&module)?
            {
                copied = true;
                self.uses_copies = true;
            }
        }
        Ok(copied)
    }

    fn copy_module(&self, module: &Module) -> Result<bool, String> {
        let mut found = Vec::new();
        for file in [
            module.file(".pom"),
            module.own_file().unwrap_or_else(|| module.file(".jar")),
        ] {
            match read(&self.url, &file, self.downloads)? {
                Some(content) => found.push((file, content)),
                None if found.is_empty() => return Ok(false),
                None => {}
            }
        }
        let folder = self.copies.set().join(module.folder());
        fs::create_dir_all(&folder).map_err(|error| format!("{}: {error}", folder.display()))?;
        for (file, content) in found {
            let path = self.copies.set().join(file);
            dx_atomic_fs::write_scratch(&path, &content)
                .map_err(|error| format!("{}: {error}", path.display()))?;
        }
        Ok(true)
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

fn repositories(config: &Value) -> Vec<String> {
    listed(config, "repositories")
        .filter_map(Value::as_str)
        .map(str::to_owned)
        .collect()
}

fn is_in(
    repositories: &[String],
    module: &Module,
    downloads: &dyn Download,
) -> Result<bool, String> {
    let file = module.own_file().unwrap_or_else(|| module.file(".pom"));
    for repository in repositories {
        if read(repository, &file, downloads)?.is_some() {
            return Ok(true);
        }
    }
    Ok(false)
}

fn read(repository: &str, file: &str, downloads: &dyn Download) -> Result<Option<Vec<u8>>, String> {
    let url = format!("{}/{file}", repository.trim_end_matches('/'));
    match downloads.bytes(&url) {
        Ok(content) => Ok(Some(content)),
        Err(error) if error.is_missing() => Ok(None),
        Err(error) => Err(format!("{url}: {error}")),
    }
}

// Why: the resolver prints the same line for a library that no repository has and for a repository
// that does not answer, so each repository is asked again.
pub(crate) fn explained(
    log: String,
    config: &str,
    portal: Option<&Portal<'_>>,
    downloads: &dyn Download,
) -> String {
    let Ok(config) = serde_json::from_str(config) else {
        return log;
    };
    let mut asked = repositories(&config);
    asked.extend(portal.map(|portal| portal.url.clone()));
    let reasons = missing(&log).into_iter().filter_map(|module| {
        let Module {
            ref group,
            ref artifact,
            ref version,
            ..
        } = module;
        match is_in(&asked, &module, downloads) {
            Ok(true) => None,
            Ok(false) => Some(format!(
                "{group}:{artifact}:{version} is in none of the repositories that the lock reads: {}",
                asked.join(", ")
            )),
            Err(error) => Some(error),
        }
    });
    iter::once(log.trim_end().to_owned())
        .chain(reasons)
        .collect::<Vec<_>>()
        .join("\n")
}

fn missing(log: &str) -> BTreeSet<Module> {
    MISSING
        .into_iter()
        .flat_map(|marker| log.split(marker).skip(1))
        .filter_map(|rest| rest.split_whitespace().next())
        .filter_map(Module::from_coordinates)
        .collect()
}
