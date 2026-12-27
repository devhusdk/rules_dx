use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use dx_lock::{RESOLVER_TIMEOUT, Scratch};
use serde_json::{Map, Value, json};
use std::fs;
use std::io::{self, Write as _};

const CENTRAL: [&str; 2] = [
    "https://maven-central.storage-download.googleapis.com/maven2/",
    "https://repo1.maven.org/maven2/",
];
const GOOGLE: &str = "https://maven.google.com/";
const GOOGLE_GROUPS: [&str; 4] = [
    "androidx",
    "com.android",
    "com.google.android",
    "com.google.firebase",
];
pub const MARKER: &str = dx_lock::check::MAVEN_MARKER;
const PACKAGES: &str = "packages";
const SPLIT_CLASSES: &str = "split_package_classes";

#[derive(Debug)]
pub struct Tools {
    pub jar: PathBuf,
    pub java: PathBuf,
}

#[derive(Debug)]
pub struct Request {
    pub check: bool,
    pub dir: PathBuf,
    pub lock: String,
    pub manifest: String,
    pub repositories: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Outcome {
    Fresh,
    Stale,
    Written,
}

fn text<'table>(table: &'table toml::Table, key: &str) -> Option<&'table str> {
    table.get(key).and_then(toml::Value::as_str)
}

fn flag(table: &toml::Table, key: &str) -> bool {
    text(table, key).is_some_and(|flag| flag.eq_ignore_ascii_case("true"))
        || table.get(key).and_then(toml::Value::as_bool) == Some(true)
}

fn exclusions(value: &toml::Value) -> Option<Vec<String>> {
    let names: Vec<String> = if let Some(listed) = value.as_str() {
        serde_json::from_str(&listed.replace('\'', "\"")).ok()?
    } else {
        value
            .as_array()?
            .iter()
            .map(|name| name.as_str().map(str::to_owned))
            .collect::<Option<_>>()?
    };
    names
        .iter()
        .all(|name| name.split(':').count() == 2)
        .then_some(names)
}

fn coordinates(
    alias: &str,
    value: &toml::Value,
    versions: &toml::Table,
) -> Result<(String, Value), String> {
    let table = match *value {
        toml::Value::String(ref coords) => {
            let mut parts = coords.split(':');
            let (Some(group), Some(artifact), Some(version), None) =
                (parts.next(), parts.next(), parts.next(), parts.next())
            else {
                return Err(format!(
                    "library {alias}: {coords} is not group:artifact:version"
                ));
            };
            return Ok((
                format!("{group}:{artifact}"),
                json!({"group": group, "artifact": artifact, "version": version}),
            ));
        }
        toml::Value::Table(ref table) => table,
        toml::Value::Integer(_)
        | toml::Value::Float(_)
        | toml::Value::Boolean(_)
        | toml::Value::Datetime(_)
        | toml::Value::Array(_) => {
            return Err(format!("library {alias} is neither a string nor a table"));
        }
    };
    let (group, artifact) = match (
        text(table, "module"),
        text(table, "group"),
        text(table, "name"),
    ) {
        (Some(module), _, _) => module
            .split_once(':')
            .ok_or_else(|| format!("library {alias}: module {module} is not group:artifact"))?,
        (None, Some(group), Some(name)) => (group, name),
        _ => return Err(format!("library {alias} needs module, or group and name")),
    };
    let no_version = || format!("library {alias} has no version");
    let Some(entry) = table.get("version") else {
        return Err(no_version());
    };
    let version = match *entry {
        toml::Value::String(ref version) => version.as_str(),
        toml::Value::Table(ref version) => {
            let reference = text(version, "ref")
                .ok_or_else(|| format!("library {alias}: version has no ref"))?;
            versions
                .get(reference)
                .and_then(toml::Value::as_str)
                .ok_or_else(|| format!("library {alias}: no version {reference}"))?
        }
        toml::Value::Integer(_)
        | toml::Value::Float(_)
        | toml::Value::Boolean(_)
        | toml::Value::Datetime(_)
        | toml::Value::Array(_) => return Err(no_version()),
    };
    let mut artifact_json = json!({"group": group, "artifact": artifact, "version": version});
    if let Some(packaging) = text(table, "package").or_else(|| text(table, "packaging"))
        && packaging != "jar"
        && let Some(object) = artifact_json.as_object_mut()
    {
        drop(object.insert("packaging".to_owned(), json!(packaging)));
    }
    if let Some(object) = artifact_json.as_object_mut() {
        if flag(table, "is_bom") {
            drop(object.insert("bom".to_owned(), json!(true)));
        }
        if flag(table, "force_version") {
            drop(object.insert("force_version".to_owned(), json!(true)));
        }
        if let Some(classifier) = text(table, "classifier") {
            drop(object.insert("classifier".to_owned(), json!(classifier)));
        }
        if let Some(listed) = table.get("exclusions") {
            let exclusions = exclusions(listed).ok_or_else(|| {
                format!("library {alias}: exclusions is not a list of group:artifact")
            })?;
            drop(object.insert("exclusions".to_owned(), json!(exclusions)));
        }
    }
    Ok((format!("{group}:{artifact}"), artifact_json))
}

fn is_on_google(module: &str) -> bool {
    let group = module.split(':').next().unwrap_or_default();
    GOOGLE_GROUPS.iter().any(|known| {
        group
            .strip_prefix(known)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with('.'))
    })
}

#[inline]
pub fn config(manifest: &str, repositories: &[String]) -> Result<String, String> {
    let parsed: toml::Table = manifest
        .parse()
        .map_err(|error| format!("version catalog: {error}"))?;
    let empty = toml::Table::new();
    let versions = parsed
        .get("versions")
        .and_then(toml::Value::as_table)
        .unwrap_or(&empty);
    let libraries = parsed
        .get("libraries")
        .and_then(toml::Value::as_table)
        .unwrap_or(&empty);
    let excluded = parsed
        .get("excluded_artifacts")
        .and_then(toml::Value::as_array)
        .map(|items| {
            items
                .iter()
                .map(|item| {
                    item.as_str().map(str::to_owned).ok_or_else(|| {
                        "excluded_artifacts holds only group:artifact strings".to_owned()
                    })
                })
                .collect::<Result<Vec<_>, _>>()
        })
        .transpose()?
        .unwrap_or_default();
    let mut artifacts = Vec::new();
    let mut boms = Vec::new();
    let mut entries = libraries
        .iter()
        .map(|(alias, value)| coordinates(alias, value, versions))
        .collect::<Result<Vec<_>, _>>()?;
    entries.sort_by(|left, right| left.0.cmp(&right.0));
    let google = entries
        .iter()
        .any(|entry| is_on_google(&entry.0))
        .then_some(GOOGLE);
    for (_, mut entry) in entries {
        let bom = entry
            .as_object_mut()
            .and_then(|object| object.remove("bom"))
            .is_some();
        if bom {
            boms.push(entry);
        } else {
            artifacts.push(entry);
        }
    }
    let urls = if repositories.is_empty() {
        CENTRAL
            .into_iter()
            .chain(google)
            .map(str::to_owned)
            .collect()
    } else {
        repositories.to_vec()
    };
    let config = json!({
        "repositories": urls,
        "artifacts": artifacts,
        "boms": boms,
        "globalExclusions": excluded,
        "fetchSources": false,
        "fetchJavadoc": false,
    });
    serde_json::to_string_pretty(&config).map_err(|error| error.to_string())
}

#[inline]
pub fn lock(tools: &Tools, request: &Request) -> Result<Outcome, String> {
    let manifest_path = request.dir.join(&request.manifest);
    let manifest = fs::read_to_string(&manifest_path)
        .map_err(|error| format!("{}: {error}", manifest_path.display()))?;
    let digest = dx_digest::sha256_hex(manifest.as_bytes());
    let lock_path = request.dir.join(&request.lock);
    let current = fs::read(&lock_path).ok();
    if current
        .as_deref()
        .and_then(dx_lock::check::maven_recorded)
        .as_deref()
        == Some(digest.as_str())
    {
        return Ok(Outcome::Fresh);
    }
    if request.check {
        return Ok(Outcome::Stale);
    }
    let config = config(&manifest, &request.repositories)?;
    let mut resolved = resolve(tools, &config)?;
    resolved.extend([(MARKER.to_owned(), digest.into())]);
    let mut written = serde_json::to_vec_pretty(&resolved)
        .map_err(|error| format!("{}: {error}", lock_path.display()))?;
    written.push(b'\n');
    dx_atomic_fs::write_atomic(&lock_path, &written)
        .map_err(|error| format!("{}: {error}", lock_path.display()))?;
    Ok(Outcome::Written)
}

fn read_object(path: &Path) -> Result<Map<String, Value>, String> {
    let bytes = fs::read(path).map_err(|error| format!("{}: {error}", path.display()))?;
    serde_json::from_slice(&bytes).map_err(|error| format!("{}: {error}", path.display()))
}

fn resolve(tools: &Tools, config: &str) -> Result<Map<String, Value>, String> {
    let scratch = Scratch::new().map_err(|error| error.to_string())?;
    let config_path = scratch.set().join("config.json");
    let output = scratch.set().join("lock.json");
    let index = scratch.set().join("index.json");
    dx_atomic_fs::write_scratch(&config_path, config.as_bytes())
        .map_err(|error| error.to_string())?;
    let mut command = scratch.command(&tools.java);
    let configured = command
        .env("RJE_VERBOSE", "false")
        .arg(format!("-Duser.home={}", scratch.home().display()))
        .arg(format!("-Djava.io.tmpdir={}", scratch.tmp().display()))
        .arg("-jar")
        .arg(&tools.jar)
        .arg("--argsfile")
        .arg(&config_path)
        .arg("--use_isolated_cache")
        .arg("--output")
        .arg(&output)
        .arg("--dependency-index-output")
        .arg(&index);
    Scratch::run(configured, RESOLVER_TIMEOUT)
        .map(drop)
        .map_err(|error| format!("the maven resolver failed: {error}"))?;
    let mut lock = read_object(&output)?;
    let Index {
        packages,
        split_classes,
    } = read_index(&index)?;
    lock.extend([(PACKAGES.to_owned(), json!(packages))]);
    if split_classes != json!({}) {
        lock.extend([(SPLIT_CLASSES.to_owned(), split_classes)]);
    }
    Ok(lock)
}

struct Index {
    packages: BTreeMap<String, BTreeSet<String>>,
    split_classes: Value,
}

fn read_index(path: &Path) -> Result<Index, String> {
    let mut read = read_object(path)?;
    let mut section = |key: &str| {
        read.remove(key)
            .ok_or_else(|| format!("{}: no {key}", path.display()))
    };
    let invalid = |error: serde_json::Error| format!("{}: {error}", path.display());
    let mut packages: BTreeMap<String, BTreeSet<String>> =
        serde_json::from_value(section(PACKAGES)?).map_err(invalid)?;
    let split_classes = section(SPLIT_CLASSES)?;
    let split: BTreeMap<String, BTreeMap<String, Vec<String>>> =
        serde_json::from_value(split_classes.clone()).map_err(invalid)?;
    for (coordinate, classes) in split {
        packages
            .entry(coordinate)
            .or_default()
            .extend(classes.into_keys());
    }
    Ok(Index {
        packages,
        split_classes,
    })
}

fn parse(args: &[String]) -> Result<(Tools, dx_lock::Args), dx_lock::Error> {
    let ([java, jar], rest) = dx_lock::tool_paths(args, ["--java", "--resolver-jar"])?;
    let parsed = dx_lock::Args::parse(rest)?;
    if !parsed.upgrade.is_empty() {
        return Err(dx_lock::Error::new(
            "--upgrade is not supported: the maven lock step resolves the versions the version catalog names; edit the catalog instead",
        ));
    }
    Ok((Tools { jar, java }, parsed))
}

#[inline]
#[must_use]
pub fn run_process(args: &[String]) -> i32 {
    let (tools, parsed) = match parse(args) {
        Ok(parsed) => parsed,
        Err(error) => {
            writeln!(io::stderr().lock(), "java_lock: {error}").unwrap_or_default();
            return 2;
        }
    };
    let Some(hub) = dx_families::hub("maven") else {
        return dx_lock::missing_hub("maven");
    };
    let request = Request {
        check: parsed.check,
        dir: parsed.dir,
        lock: hub.lock.clone().unwrap_or_default(),
        manifest: hub.manifest.clone(),
        repositories: Vec::new(),
    };
    match lock(&tools, &request) {
        Ok(Outcome::Fresh | Outcome::Written) => 0,
        Ok(Outcome::Stale) => {
            writeln!(
                io::stderr().lock(),
                "{} is stale; run dx generate --apply",
                request.lock
            )
            .unwrap_or_default();
            1
        }
        Err(error) => {
            writeln!(io::stderr().lock(), "{error}").unwrap_or_default();
            1
        }
    }
}
