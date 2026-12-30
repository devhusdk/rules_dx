mod portal;

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use dx_lock::check::{
    MAVEN_JUNIT_ENGINE, MAVEN_JUNIT_LAUNCHER, MAVEN_KOTLIN_TEST_JUNIT4, MAVEN_KOTLIN_TEST_JUPITER,
};
use dx_lock::{Download, HttpFetch, RESOLVER_TIMEOUT, Scratch};
use portal::{Portal, explained};
use serde_json::{Value, json};
use std::fs;
use std::io::{self, Write as _};

const CENTRAL: [&str; 2] = [
    "https://maven-central.storage-download.googleapis.com/maven2/",
    "https://repo1.maven.org/maven2/",
];
const GOOGLE: &str = "https://maven.google.com/";
const GOOGLE_HOSTS: [&str; 2] = ["//dl.google.com/", "//maven.google.com"];
const GOOGLE_GROUPS: [&str; 4] = [
    "androidx",
    "com.android",
    "com.google.android",
    "com.google.firebase",
];
const GRADLE_PLUGINS: &str = "https://plugins.gradle.org/m2/";
const GRADLE_PLUGINS_HOST: &str = "//plugins.gradle.org/";
const JUPITER_API: &str = "org.junit.jupiter:junit-jupiter-api";
const JUNIT_RUNNER: [(&str, &str); 2] = [
    (JUPITER_API, MAVEN_JUNIT_ENGINE),
    (
        "org.junit.platform:junit-platform-commons",
        MAVEN_JUNIT_LAUNCHER,
    ),
];
const JUNIT4: &str = "junit:junit";
const MAIN: &str = "dx.java.lock.MavenLock";
const MAVEN_BUILD: &str = "pom.xml";
const OTHER_BUILDS: [&str; 5] = [
    "build.gradle",
    "build.gradle.kts",
    "build.sbt",
    "settings.gradle",
    "settings.gradle.kts",
];
const KOTLIN: &str = "org.jetbrains.kotlin";
const KOTLIN_TEST: &str = "kotlin-test";
const KOTLIN_TEST_FRAMEWORKS: [&str; 3] = [
    MAVEN_KOTLIN_TEST_JUNIT4,
    MAVEN_KOTLIN_TEST_JUPITER,
    "org.jetbrains.kotlin:kotlin-test-testing",
];
const RUNNER_ROUNDS: usize = 2;
pub const MARKER: &str = dx_lock::check::MAVEN_MARKER;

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
    pub repositories: Repositories,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Repositories {
    Own(Vec<String>),
    Public {
        central: Vec<String>,
        gradle_plugins: String,
    },
}

impl Default for Repositories {
    #[inline]
    fn default() -> Self {
        Self::Public {
            central: CENTRAL.map(str::to_owned).to_vec(),
            gradle_plugins: GRADLE_PLUGINS.to_owned(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Outcome {
    Fresh,
    Stale,
    Written,
}

#[derive(Clone, Copy)]
enum Rule {
    Highest,
    Nearest,
}

impl Rule {
    fn of(dir: &Path) -> Self {
        let holds = |name: &str| dir.join(name).is_file();
        if holds(MAVEN_BUILD) && !OTHER_BUILDS.into_iter().any(holds) {
            Self::Nearest
        } else {
            Self::Highest
        }
    }

    const fn name(self) -> &'static str {
        match self {
            Self::Highest => "HIGHEST",
            Self::Nearest => "NEAREST",
        }
    }
}

struct JvmVariant {
    module: String,
    root: String,
    version: String,
}

struct Index {
    packages: BTreeMap<String, BTreeSet<String>>,
    split_package_classes: BTreeMap<String, BTreeMap<String, BTreeSet<String>>>,
}

fn text<'table>(table: &'table toml::Table, key: &str) -> Option<&'table str> {
    table.get(key).and_then(toml::Value::as_str)
}

fn names_a_bom(value: &toml::Value) -> bool {
    let artifact = match *value {
        toml::Value::String(ref coords) => coords.split(':').nth(1),
        toml::Value::Table(ref table) => text(table, "module")
            .and_then(|module| module.split(':').nth(1))
            .or_else(|| text(table, "name")),
        _ => None,
    };
    artifact.is_some_and(|artifact| artifact.ends_with("-bom"))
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
    any_bom: bool,
    unmarked: &[&str],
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
    let is_bom = flag(table, "is_bom");
    let version = match table.get("version") {
        Some(toml::Value::String(version)) => Some(version.as_str()),
        Some(toml::Value::Table(pointer)) => {
            let reference = text(pointer, "ref")
                .ok_or_else(|| format!("library {alias}: version has no ref"))?;
            let shared = versions
                .get(reference)
                .and_then(toml::Value::as_str)
                .ok_or_else(|| format!("library {alias}: no version {reference}"))?;
            Some(shared)
        }
        Some(_) => return Err(format!("library {alias}: version is not a string")),
        None if is_bom => return Err(format!("library {alias} is a BOM and has no version")),
        None if any_bom => None,
        None if unmarked.is_empty() => {
            return Err(format!(
                "library {alias} has no version, and no library has is_bom = \"true\": give {alias} a version, or add the BOM that holds it"
            ));
        }
        None => {
            return Err(format!(
                "library {alias} has no version, and no library has is_bom = \"true\": add is_bom = \"true\" to {} if it holds {alias}, or give {alias} a version",
                unmarked.join(" or ")
            ));
        }
    };
    let mut artifact_json = json!({"group": group, "artifact": artifact});
    if let Some(version) = version
        && let Some(object) = artifact_json.as_object_mut()
    {
        drop(object.insert("version".to_owned(), json!(version)));
    }
    if let Some(packaging) = text(table, "package").or_else(|| text(table, "packaging"))
        && packaging != "jar"
        && let Some(object) = artifact_json.as_object_mut()
    {
        drop(object.insert("packaging".to_owned(), json!(packaging)));
    }
    if let Some(object) = artifact_json.as_object_mut() {
        if is_bom {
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

#[must_use]
pub fn own_repositories<'name>(
    declared: impl IntoIterator<Item = &'name str>,
    modules: impl IntoIterator<Item = &'name str>,
) -> Vec<String> {
    let declared: Vec<&str> = declared
        .into_iter()
        .filter(|url| url.starts_with("https://") || url.starts_with("http://"))
        .filter(|url| !has_credentials(url))
        .collect();
    if declared.is_empty() {
        return Vec::new();
    }
    let modules: Vec<&str> = modules.into_iter().collect();
    let lacks = |hosts: &[&str]| {
        !declared
            .iter()
            .any(|url| hosts.iter().any(|host| url.contains(host)))
    };
    let google = modules.iter().copied().any(is_on_google) && lacks(&GOOGLE_HOSTS);
    let portal = modules.iter().any(|module| {
        module
            .split_once(':')
            .is_some_and(|(_, artifact)| is_gradle_plugin(artifact))
    }) && lacks(&[GRADLE_PLUGINS_HOST]);
    let is_central = |url: &str| {
        CENTRAL
            .iter()
            .any(|central| central.trim_end_matches('/') == url.trim_end_matches('/'))
    };
    CENTRAL
        .into_iter()
        .chain(declared.into_iter().filter(|url| !is_central(url)))
        .chain(google.then_some(GOOGLE))
        .chain(portal.then_some(GRADLE_PLUGINS))
        .map(str::to_owned)
        .collect()
}

#[must_use]
pub fn has_credentials(url: &str) -> bool {
    url.split_once("://")
        .is_some_and(|(_, rest)| rest.split('/').next().unwrap_or_default().contains('@'))
}

fn is_gradle_plugin(artifact: &str) -> bool {
    artifact.split(['-', '.', '_']).any(|word| word == "gradle")
}

#[inline]
pub fn modules(manifest: &str) -> Result<Vec<String>, String> {
    let config: Value = serde_json::from_str(&config(manifest, &Repositories::default())?)
        .map_err(|error| error.to_string())?;
    Ok(["artifacts", "boms"]
        .into_iter()
        .filter_map(|key| config.get(key).and_then(Value::as_array))
        .flatten()
        .filter_map(|entry| {
            let field = |name: &str| entry.get(name).and_then(Value::as_str);
            Some(format!("{}:{}", field("group")?, field("artifact")?))
        })
        .collect())
}

#[inline]
pub fn config(manifest: &str, repositories: &Repositories) -> Result<String, String> {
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
    let any_bom = libraries
        .values()
        .filter_map(toml::Value::as_table)
        .any(|table| flag(table, "is_bom"));
    let unmarked: Vec<&str> = libraries
        .iter()
        .filter(|&(_, value)| names_a_bom(value))
        .map(|(alias, _)| alias.as_str())
        .collect();
    let mut entries = libraries
        .iter()
        .map(|(alias, value)| coordinates(alias, value, versions, any_bom, &unmarked))
        .collect::<Result<Vec<_>, _>>()?;
    entries.sort_by(|left, right| left.0.cmp(&right.0));
    let google = entries
        .iter()
        .any(|entry| is_on_google(&entry.0))
        .then(|| GOOGLE.to_owned());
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
    let urls: Vec<String> = match *repositories {
        Repositories::Own(ref urls) => urls.clone(),
        Repositories::Public { ref central, .. } => central.iter().cloned().chain(google).collect(),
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

fn digest(manifest: &str, repositories: &Repositories) -> String {
    let mut inputs = manifest.to_owned();
    if let Repositories::Own(urls) = repositories {
        for url in urls {
            inputs.push('\n');
            inputs.push_str(url);
        }
    }
    dx_digest::sha256_hex(inputs.as_bytes())
}

#[inline]
pub fn lock(tools: &Tools, request: &Request, downloads: &dyn Download) -> Result<Outcome, String> {
    let manifest_path = request.dir.join(&request.manifest);
    let manifest = fs::read_to_string(&manifest_path)
        .map_err(|error| format!("{}: {error}", manifest_path.display()))?;
    let digest = digest(&manifest, &request.repositories);
    let lock_path = request.dir.join(&request.lock);
    let listed = config(&manifest, &request.repositories)?;
    if let Ok(current) = fs::read(&lock_path)
        && dx_lock::check::maven_recorded(&current).as_deref() == Some(digest.as_str())
        && with_junit_runner(&listed, &current)?.is_none()
    {
        return Ok(Outcome::Fresh);
    }
    if request.check {
        return Ok(Outcome::Stale);
    }
    let mut portal = match request.repositories {
        Repositories::Own(_) => None,
        Repositories::Public {
            ref gradle_plugins, ..
        } => Portal::new(gradle_plugins, &listed, is_gradle_plugin, downloads)?,
    };
    let rule = Rule::of(&request.dir);
    let mut resolve = |wanted: &str| resolve_all(tools, rule, wanted, portal.as_mut(), downloads);
    let mut config = listed.clone();
    let (mut resolved, mut index) = resolve(&config)?;
    let mut variants = BTreeMap::new();
    let mut asked = BTreeSet::new();
    loop {
        let found = jvm_variants(&resolved, &index, &mut asked, downloads)?;
        if found.is_empty() {
            break;
        }
        variants.extend(
            found
                .into_iter()
                .map(|variant| (variant.root.clone(), variant)),
        );
        config = with_artifacts(&listed, &variants)?;
        (resolved, index) = resolve(&config)?;
    }
    for _ in 0..RUNNER_ROUNDS {
        let Some(extended) = with_junit_runner(&config, &resolved)? else {
            break;
        };
        config = extended;
        (resolved, index) = resolve(&config)?;
    }
    resolved = with_variant_dependencies(resolved, &variants)?;
    let Some(body) = resolved.strip_prefix(b"{\n") else {
        return Err("the maven resolver output does not start with {".to_owned());
    };
    let mut marked = format!(
        "{{\n  \"{MARKER}\": \"{digest}\",\n{}",
        class_entries(index)?
    )
    .into_bytes();
    marked.extend_from_slice(body);
    dx_atomic_fs::write_user_file(&lock_path, &marked)
        .map_err(|error| format!("{}: {error}", lock_path.display()))?;
    Ok(Outcome::Written)
}

fn release(version: &Value) -> Vec<u64> {
    let text = version.as_str().unwrap_or_default();
    text.split(['.', '-'])
        .map_while(|part| part.parse().ok())
        .collect()
}

#[inline]
pub fn with_junit_runner(config: &str, resolved: &[u8]) -> Result<Option<String>, String> {
    let resolved = parse_resolved(resolved)?;
    let version = |module: &str| resolved.get("artifacts")?.get(module)?.get("version");
    let mut config: Value = serde_json::from_str(config).map_err(|error| error.to_string())?;
    let listed = config
        .get_mut("artifacts")
        .and_then(Value::as_array_mut)
        .ok_or_else(|| "the maven resolver config has no artifacts".to_owned())?;
    let mut missing = Vec::new();
    let mut raised = false;
    if version(JUPITER_API).is_some() {
        for (api, runner) in JUNIT_RUNNER {
            let Some(wanted) = version(api).filter(|wanted| version(runner) != Some(*wanted))
            else {
                continue;
            };
            let entry = listed.iter_mut().find(|entry| {
                let field = |name: &str| entry.get(name).and_then(Value::as_str);
                runner.split_once(':') == field("group").zip(field("artifact"))
            });
            let Some(entry) = entry else {
                missing.push((runner, wanted));
                continue;
            };
            if let Some(own) = entry.get_mut("version")
                && release(own) < release(wanted)
            {
                *own = wanted.clone();
                raised = true;
            }
        }
    }
    let is_kotlin_test = |entry: &Value| {
        entry.get("group").and_then(Value::as_str) == Some(KOTLIN)
            && entry.get("artifact").and_then(Value::as_str) == Some(KOTLIN_TEST)
    };
    if listed.iter().any(is_kotlin_test)
        && let Some(kotlin) = version(&format!("{KOTLIN}:{KOTLIN_TEST}"))
        && KOTLIN_TEST_FRAMEWORKS
            .into_iter()
            .all(|framework| version(framework).is_none())
    {
        let framework = if version(JUPITER_API).is_none() && version(JUNIT4).is_some() {
            MAVEN_KOTLIN_TEST_JUNIT4
        } else {
            MAVEN_KOTLIN_TEST_JUPITER
        };
        missing.push((framework, kotlin));
    }
    if missing.is_empty() && !raised {
        return Ok(None);
    }
    listed.extend(missing.into_iter().filter_map(|(module, pinned)| {
        let (group, artifact) = module.split_once(':')?;
        Some(json!({"group": group, "artifact": artifact, "version": pinned}))
    }));
    serde_json::to_string_pretty(&config)
        .map(Some)
        .map_err(|error| error.to_string())
}

fn jvm_variants(
    resolved: &[u8],
    index: &Index,
    asked: &mut BTreeSet<String>,
    downloads: &dyn Download,
) -> Result<Vec<JvmVariant>, String> {
    let resolved = parse_resolved(resolved)?;
    let mut found = Vec::new();
    for (root, artifact) in entries(&resolved, "artifacts") {
        let (Some((group, name)), Some(version)) = (
            root.split_once(':').filter(|parts| !parts.1.contains(':')),
            artifact.get("version").and_then(Value::as_str),
        ) else {
            continue;
        };
        let has_classes = index.split_package_classes.contains_key(root)
            || index
                .packages
                .get(root)
                .is_some_and(|packages| !packages.is_empty());
        if has_classes || !asked.insert(format!("{root}:{version}")) {
            continue;
        }
        let Some((repository, _)) = entries(&resolved, "repositories").find(|entry| {
            entry
                .1
                .as_array()
                .is_some_and(|listed| listed.iter().any(|module| module == root))
        }) else {
            continue;
        };
        let url = format!(
            "{}/{}/{name}/{version}/{name}-{version}.module",
            repository.trim_end_matches('/'),
            group.replace('.', "/"),
        );
        let metadata = match downloads.bytes(&url) {
            Ok(metadata) => metadata,
            Err(error) if error.is_missing() => continue,
            Err(error) => return Err(format!("{url}: {error}")),
        };
        let metadata: Value =
            serde_json::from_slice(&metadata).map_err(|error| format!("{url}: {error}"))?;
        if let Some((module, pinned)) = jvm_module(&metadata).filter(|target| target.0 != *root) {
            found.push(JvmVariant {
                module,
                root: root.clone(),
                version: pinned,
            });
        }
    }
    Ok(found)
}

fn jvm_module(metadata: &Value) -> Option<(String, String)> {
    let targets: BTreeSet<(String, String)> = metadata
        .get("variants")?
        .as_array()?
        .iter()
        .filter(|variant| {
            variant
                .get("attributes")
                .and_then(|attributes| attributes.get("org.jetbrains.kotlin.platform.type"))
                .and_then(Value::as_str)
                == Some("jvm")
        })
        .filter_map(|variant| {
            let target = variant.get("available-at")?;
            let field = |name: &str| target.get(name).and_then(Value::as_str);
            Some((
                format!("{}:{}", field("group")?, field("module")?),
                field("version")?.to_owned(),
            ))
        })
        .collect();
    let mut targets = targets.into_iter();
    targets.next().filter(|_| targets.next().is_none())
}

fn with_artifacts(config: &str, variants: &BTreeMap<String, JvmVariant>) -> Result<String, String> {
    let mut config: Value = serde_json::from_str(config).map_err(|error| error.to_string())?;
    if let Some(listed) = config.get_mut("artifacts").and_then(Value::as_array_mut) {
        for variant in variants.values() {
            let Some((group, artifact)) = variant.module.split_once(':') else {
                continue;
            };
            let is_listed = listed.iter().any(|entry| {
                entry.get("group").and_then(Value::as_str) == Some(group)
                    && entry.get("artifact").and_then(Value::as_str) == Some(artifact)
            });
            if !is_listed {
                listed.push(
                    json!({"group": group, "artifact": artifact, "version": variant.version}),
                );
            }
        }
    }
    serde_json::to_string_pretty(&config).map_err(|error| error.to_string())
}

fn with_variant_dependencies(
    resolved: Vec<u8>,
    variants: &BTreeMap<String, JvmVariant>,
) -> Result<Vec<u8>, String> {
    if variants.is_empty() {
        return Ok(resolved);
    }
    let mut parsed = parse_resolved(&resolved)?;
    let mut dependencies: BTreeMap<String, BTreeSet<String>> = parsed
        .get("dependencies")
        .cloned()
        .map(serde_json::from_value)
        .transpose()
        .map_err(|error| format!("the maven resolver output: {error}"))?
        .unwrap_or_default();
    for variant in variants.values() {
        let is_locked = parsed
            .get("artifacts")
            .is_some_and(|artifacts| artifacts.get(&variant.module).is_some());
        if is_locked && !needs(&dependencies, &variant.module, &variant.root) {
            let listed = dependencies.entry(variant.root.clone()).or_default();
            drop(listed.replace(variant.module.clone()));
        }
    }
    if let Some(object) = parsed.as_object_mut() {
        drop(object.insert("dependencies".to_owned(), json!(dependencies)));
    }
    serde_json::to_vec_pretty(&parsed)
        .map(|mut body| {
            body.push(b'\n');
            body
        })
        .map_err(|error| error.to_string())
}

fn needs(dependencies: &BTreeMap<String, BTreeSet<String>>, from: &str, wanted: &str) -> bool {
    let mut seen = BTreeSet::new();
    let mut queue = vec![from];
    while let Some(module) = queue.pop() {
        if module == wanted {
            return true;
        }
        if seen.insert(module) {
            queue.extend(
                dependencies
                    .get(module)
                    .into_iter()
                    .flatten()
                    .map(String::as_str),
            );
        }
    }
    false
}

fn entries<'json>(
    resolved: &'json Value,
    name: &str,
) -> impl Iterator<Item = (&'json String, &'json Value)> {
    resolved
        .get(name)
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
}

fn parse_resolved(resolved: &[u8]) -> Result<Value, String> {
    serde_json::from_slice(resolved).map_err(|error| format!("the maven resolver output: {error}"))
}

fn parse_index(content: &[u8]) -> serde_json::Result<Index> {
    let mut index: BTreeMap<String, Value> = serde_json::from_slice(content)?;
    let mut entry = |name: &str| index.remove(name).unwrap_or_default();
    Ok(Index {
        packages: serde_json::from_value(entry("packages"))?,
        split_package_classes: serde_json::from_value(entry("split_package_classes"))?,
    })
}

fn class_entries(index: Index) -> Result<String, String> {
    let mut packages = index.packages;
    for (artifact, classes) in &index.split_package_classes {
        packages
            .entry(artifact.clone())
            .or_default()
            .extend(classes.keys().cloned());
    }
    let entries = serde_json::to_string_pretty(&json!({
        "packages": packages,
        "split_package_classes": index.split_package_classes,
    }))
    .map_err(|error| error.to_string())?;
    entries
        .strip_prefix("{\n")
        .and_then(|entries| entries.strip_suffix("\n}"))
        .map(|entries| format!("{entries},\n"))
        .ok_or_else(|| "the class entries of the lock are not an object".to_owned())
}

fn resolve_all(
    tools: &Tools,
    rule: Rule,
    config: &str,
    portal: Option<&mut Portal<'_>>,
    downloads: &dyn Download,
) -> Result<(Vec<u8>, Index), String> {
    let Some(portal) = portal else {
        return resolve(tools, rule, config)
            .map_err(|error| explained(error, config, None, downloads));
    };
    loop {
        let error = match resolve(tools, rule, &portal.with_copies(config)?) {
            Ok((lock, index)) => return Ok((portal.with_portal_url(lock)?, index)),
            Err(error) => error,
        };
        if !portal.copy_missing(&error)? {
            return Err(explained(error, config, Some(portal), downloads));
        }
    }
}

fn resolve(tools: &Tools, rule: Rule, config: &str) -> Result<(Vec<u8>, Index), String> {
    let scratch = Scratch::new().map_err(|error| error.to_string())?;
    let config_path = scratch.set().join("config.json");
    let output = scratch.set().join("lock.json");
    let index_path = scratch.set().join("index.json");
    dx_atomic_fs::write_scratch(&config_path, config.as_bytes())
        .map_err(|error| error.to_string())?;
    let mut command = scratch.command(&tools.java);
    let configured = command
        .env("RJE_VERBOSE", "false")
        .arg(format!("-Duser.home={}", scratch.home().display()))
        .arg(format!("-Djava.io.tmpdir={}", scratch.tmp().display()))
        .arg("-cp")
        .arg(&tools.jar)
        .arg(MAIN)
        .arg(rule.name())
        .arg("--argsfile")
        .arg(&config_path)
        .arg("--dependency-index-output")
        .arg(&index_path)
        .arg("--output")
        .arg(&output);
    Scratch::run(configured, RESOLVER_TIMEOUT)
        .map(drop)
        .map_err(|error| format!("the maven resolver failed: {error}"))?;
    let lock = fs::read(&output).map_err(|error| format!("{}: {error}", output.display()))?;
    let index =
        fs::read(&index_path).map_err(|error| format!("{}: {error}", index_path.display()))?;
    let index =
        parse_index(&index).map_err(|error| format!("{}: {error}", index_path.display()))?;
    Ok((lock, index))
}

#[inline]
pub fn declared_repositories(dir: &Path, hub: &str) -> Result<Repositories, String> {
    let module = dir.join(dx_module_bazel::MODULE_BAZEL);
    let exists = module
        .try_exists()
        .map_err(|error| format!("{}: {error}", module.display()))?;
    if !exists {
        return Ok(Repositories::default());
    }
    let mut urls = Vec::new();
    for file in dx_module_bazel::workspace_module_files(dir).map_err(|error| error.to_string())? {
        let listed = file
            .maven_repositories(hub)
            .map_err(|error| format!("{}: {error}", module.display()))?;
        urls.extend(listed.into_iter().map(str::to_owned));
    }
    Ok(if urls.is_empty() {
        Repositories::default()
    } else {
        Repositories::Own(urls)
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
    let java = match dx_lock::real_path(&tools.java) {
        Ok(java) => java,
        Err(error) => {
            writeln!(io::stderr().lock(), "java_lock: {error}").unwrap_or_default();
            return 1;
        }
    };
    let tools = Tools { java, ..tools };
    let Some(hub) = dx_families::hub("maven") else {
        return dx_lock::missing_hub("maven");
    };
    let repositories = match declared_repositories(&parsed.dir, &hub.hub) {
        Ok(repositories) => repositories,
        Err(error) => {
            writeln!(io::stderr().lock(), "{error}").unwrap_or_default();
            return 1;
        }
    };
    let request = Request {
        check: parsed.check,
        dir: parsed.dir,
        lock: hub.lock.clone().unwrap_or_default(),
        manifest: hub.manifest.clone(),
        repositories,
    };
    match lock(&tools, &request, &HttpFetch::new()) {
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
