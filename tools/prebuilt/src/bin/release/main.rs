use core::time::Duration;
use dx_archive::{EntryKind, Limits};
use dx_digest::{sha256_file_hex, sha256_hex, sha256sum_line};
use dx_process_core::capture::{self, run_captured, run_checked};
use serde_json::{Map, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::env;
use std::fs;
use std::io::{self, Write as _};
use std::iter;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};
use std::thread;
use std::time::{SystemTime, UNIX_EPOCH};

const REGISTRY: &str = include_str!(env!("DX_PREBUILT_REGISTRY"));

const PINS: &str = "cli/prebuilt/prebuilt.json";

const SIDECARS: [&str; 3] = [".SOURCE", ".source.tar.gz", ".licenses.tar.gz"];

const FINGERPRINT: &str = ".fingerprint";

const PLAN: &str = "plan.json";

const SUMS: &str = "sha256sums.txt";

const COMMIT_MESSAGE: &str = "prebuilt: pin the tool releases this commit builds";

const COMMITTER: [&str; 4] = [
    "-c",
    "user.name=github-actions[bot]",
    "-c",
    "user.email=41898282+github-actions[bot]@users.noreply.github.com",
];

const SIGNER: &str = ".github/workflows/prebuilt.yml";

const TIMEOUT: Duration = Duration::from_mins(30);

const WAIT_LIMIT: Duration = Duration::from_mins(30);

const RELEASE_QUERY: &str = "{id, tag: .tag_name, draft, published: (.published_at | if . then fromdate else null end), assets: [.assets[] | select(.state == \"uploaded\") | {name, digest}]}";

const USAGE: &str = "usage: release current --branch-inputs JSON --inputs JSON [--tools NAMES]
       release hosts --tools NAMES --out FILE
       release plan --assets DIR --second DIR --out DIR [--tools NAMES]
       release check --assets DIR --second DIR --plan DIR --out FILE [--tools NAMES]
       release publish --assets DIR --second DIR --plan DIR --attested FILE --repo OWNER/NAME --commit URL --run URL [--tools NAMES]
       release pin --assets DIR --second DIR --plan DIR --dir CHECKOUT --branch BRANCH --inputs JSON [--tools NAMES]
       release verify --assets DIR --second DIR --manifest FILE [--platforms JSON]
       release attested --dir CHECKOUT --base COMMIT --repo OWNER/NAME --out DIR
       release clean --repo OWNER/NAME --source OWNER/NAME --dir CHECKOUT --older-than-days DAYS [--delete true|false]";

const RELEASES_TOKEN: &str = "RELEASES_TOKEN";

const RELEASE_NAME: &str = "prebuilt-[a-z0-9_]+-[0-9a-f]{12}";

#[derive(Clone, Debug, PartialEq, Eq)]
struct Asset {
    key: String,
    name: String,
    tool: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Pin {
    fingerprint: BTreeMap<String, String>,
    key: Option<String>,
    release: String,
    sha256: BTreeMap<String, String>,
}

type Pins = BTreeMap<String, Pin>;

type Unpublished = BTreeMap<String, BTreeMap<String, u64>>;

#[derive(Clone, Debug, PartialEq, Eq)]
struct PinFile {
    tools: Pins,
    unpublished: Unpublished,
    urls: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Release {
    assets: BTreeMap<String, Option<String>>,
    draft: bool,
    id: String,
    published: Option<u64>,
    tag: String,
}

#[derive(Debug, Default, PartialEq, Eq)]
struct Differences {
    errors: Vec<String>,
    sidecars: Vec<String>,
}

#[derive(Debug, Default, PartialEq, Eq)]
struct Published {
    created: Vec<String>,
    kept: Vec<String>,
}

#[derive(Debug, Default)]
struct ToolBuilds {
    binaries: Vec<(String, String)>,
    fingerprint: BTreeMap<String, String>,
    keys: BTreeSet<Option<String>>,
    sha256: BTreeMap<String, String>,
}

#[derive(Debug, Default)]
struct Built {
    files: BTreeMap<String, Vec<PathBuf>>,
    pins: Pins,
}

trait GitHub {
    fn releases(&mut self) -> Result<Vec<Release>, String>;
    fn create(&mut self, tag: &str, notes: &str, files: &[PathBuf]) -> Result<Release, String>;
    fn publish(&mut self, id: &str) -> Result<(), String>;
    fn delete(&mut self, id: &str) -> Result<(), String>;
}

fn parse_registry(text: &str) -> Result<Vec<Asset>, String> {
    text.lines()
        .map(
            |line| match line.split(' ').collect::<Vec<_>>().as_slice() {
                [tool, key, name, _host] => Ok(Asset {
                    key: (*key).to_owned(),
                    name: (*name).to_owned(),
                    tool: (*tool).to_owned(),
                }),
                _ => Err(format!("registry: bad line {line:?}")),
            },
        )
        .collect()
}

fn built_elsewhere(registry: &str, platforms: &BTreeSet<String>) -> BTreeSet<(String, String)> {
    registry
        .lines()
        .filter_map(
            |line| match line.split(' ').collect::<Vec<_>>().as_slice() {
                [tool, key, _name, host] if !platforms.contains(*host) => {
                    Some(((*tool).to_owned(), (*key).to_owned()))
                }
                _ => None,
            },
        )
        .collect()
}

fn leave_out(pins: &mut Pins, left_out: &BTreeSet<(String, String)>) -> BTreeSet<String> {
    let mut trimmed = BTreeSet::new();
    for (tool, key) in left_out {
        if let Some(pin) = pins.get_mut(tool)
            && pin.sha256.remove(key).is_some()
        {
            let _fingerprint = pin.fingerprint.remove(key);
            let _new = trimmed.insert(tool.clone());
        }
    }
    pins.retain(|_, pin| !pin.sha256.is_empty());
    trimmed
}

fn unpublished_files(unpublished: &Unpublished) -> BTreeSet<(String, String)> {
    unpublished
        .iter()
        .flat_map(|(tool, by_platform)| {
            by_platform
                .keys()
                .map(move |platform| (tool.clone(), platform.clone()))
        })
        .collect()
}

fn drop_published(pins: &mut PinFile) {
    for (tool, by_platform) in &mut pins.unpublished {
        if let Some(pin) = pins.tools.get(tool) {
            by_platform.retain(|platform, _| !pin.sha256.contains_key(platform));
        }
    }
    pins.unpublished
        .retain(|_, by_platform| !by_platform.is_empty());
}

fn keep_release_names(built: &mut Pins, pins: &Pins, trimmed: &BTreeSet<String>) {
    for tool in trimmed {
        if let (Some(rebuilt), Some(pinned)) = (built.get_mut(tool), pins.get(tool))
            && rebuilt.sha256 == pinned.sha256
        {
            rebuilt.release.clone_from(&pinned.release);
        }
    }
}

fn hosts(registry: &str, named: &BTreeSet<String>) -> BTreeSet<String> {
    registry
        .lines()
        .filter_map(
            |line| match line.split(' ').collect::<Vec<_>>().as_slice() {
                [tool, _key, _name, host] if named.is_empty() || named.contains(*tool) => {
                    Some((*host).to_owned())
                }
                _ => None,
            },
        )
        .collect()
}

fn named(options: &BTreeMap<&str, &str>) -> Result<BTreeSet<String>, String> {
    options
        .get("tools")
        .into_iter()
        .flat_map(|tools| tools.split(','))
        .map(str::trim)
        .filter(|tool| !tool.is_empty())
        .map(|tool| {
            if is_tool_name(tool) {
                Ok(tool.to_owned())
            } else {
                Err(format!("--tools: {tool:?} is not a tool name"))
            }
        })
        .collect()
}

fn selected(registry: &[Asset], named: &BTreeSet<String>) -> Result<Vec<Asset>, String> {
    let unknown: Vec<&str> = named
        .iter()
        .filter(|name| !registry.iter().any(|asset| &asset.tool == *name))
        .map(String::as_str)
        .collect();
    if !unknown.is_empty() {
        return Err(format!("--tools: no recipe builds {}", unknown.join(", ")));
    }
    Ok(registry
        .iter()
        .filter(|asset| named.is_empty() || named.contains(&asset.tool))
        .cloned()
        .collect())
}

fn same_tools(named: &BTreeSet<String>, found: &BTreeSet<String>) -> Result<(), String> {
    if named.is_empty() || named == found {
        return Ok(());
    }
    let listed = |names: Vec<&String>| {
        if names.is_empty() {
            "none".to_owned()
        } else {
            names
                .into_iter()
                .map(String::as_str)
                .collect::<Vec<_>>()
                .join(", ")
        }
    };
    Err(format!(
        "{PLAN}: the set differs from --tools: not built: {}; not named: {}",
        listed(named.difference(found).collect()),
        listed(found.difference(named).collect())
    ))
}

fn only_files_of(assets: &[Asset], dirs: [&Path; 2]) -> Result<(), String> {
    let mut extra = BTreeSet::new();
    for dir in dirs {
        extra.extend(
            file_names(dir)?
                .into_iter()
                .filter(|file| owner(assets, file).is_none()),
        );
    }
    if extra.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "files of no tool that --tools names: {}",
            extra.into_iter().collect::<Vec<_>>().join(", ")
        ))
    }
}

fn parse_pins(text: &str) -> Result<PinFile, String> {
    let bad = |what: &str| format!("{PINS}: {what}");
    let value: Value = serde_json::from_str(text).map_err(|err| bad(&err.to_string()))?;
    let urls = value
        .get("urls")
        .and_then(Value::as_array)
        .and_then(|urls| {
            urls.iter()
                .map(|url| url.as_str().map(str::to_owned))
                .collect::<Option<Vec<_>>>()
        })
        .ok_or_else(|| bad("urls is not a list of strings"))?;
    let tools = value
        .get("tools")
        .and_then(Value::as_object)
        .ok_or_else(|| bad("tools is not an object"))?
        .iter()
        .map(|(tool, entry)| {
            if let Some(field) = entry
                .as_object()
                .into_iter()
                .flat_map(Map::keys)
                .find(|field| {
                    !["fingerprint", "inputs_sha256", "release", "sha256"].contains(&field.as_str())
                })
            {
                return Err(bad(&format!("{tool} has an unknown field {field}")));
            }
            let release = entry.get("release").and_then(Value::as_str);
            let sha256 = entry.get("sha256").and_then(Value::as_object);
            let key = entry.get("inputs_sha256").map(Value::as_str);
            let (Some(release), Some(sha256), None | Some(Some(_))) = (release, sha256, key) else {
                return Err(bad(&format!(
                    "{tool} takes a release, a sha256 object and an optional inputs_sha256 string"
                )));
            };
            let by_platform = |hashes: &Map<String, Value>| {
                hashes
                    .iter()
                    .map(|(platform, sha)| {
                        sha.as_str()
                            .map(|sha| (platform.clone(), sha.to_owned()))
                            .ok_or_else(|| bad(&format!("{tool} {platform} is not a string")))
                    })
                    .collect::<Result<BTreeMap<_, _>, _>>()
            };
            let fingerprint = match entry.get("fingerprint") {
                None => BTreeMap::new(),
                Some(hashes) => by_platform(
                    hashes
                        .as_object()
                        .ok_or_else(|| bad(&format!("{tool} fingerprint is not an object")))?,
                )?,
            };
            let sha256 = by_platform(sha256)?;
            Ok((
                tool.clone(),
                Pin {
                    fingerprint,
                    key: key.flatten().map(str::to_owned),
                    release: release.to_owned(),
                    sha256,
                },
            ))
        })
        .collect::<Result<_, _>>()?;
    let unpublished = match value.get("unpublished") {
        None => Unpublished::new(),
        Some(listed) => serde_json::from_value(listed.clone())
            .map_err(|err| bad(&format!("unpublished: {err}")))?,
    };
    Ok(PinFile {
        tools,
        unpublished,
        urls,
    })
}

fn render_pins(pins: &PinFile) -> String {
    let tools: Map<String, Value> = pins
        .tools
        .iter()
        .map(|(tool, pin)| {
            let by_platform = |hashes: &BTreeMap<String, String>| {
                let hashes = hashes
                    .iter()
                    .map(|(key, sha)| (key.clone(), Value::from(sha.as_str())));
                Value::Object(Map::from_iter(hashes))
            };
            let mut entry = Map::new();
            if !pin.fingerprint.is_empty() {
                drop(entry.insert("fingerprint".to_owned(), by_platform(&pin.fingerprint)));
            }
            if let Some(key) = &pin.key {
                drop(entry.insert("inputs_sha256".to_owned(), Value::from(key.as_str())));
            }
            drop(entry.insert("release".to_owned(), Value::from(pin.release.as_str())));
            drop(entry.insert("sha256".to_owned(), by_platform(&pin.sha256)));
            (tool.clone(), Value::Object(entry))
        })
        .collect();
    let mut file = Map::from_iter([
        ("tools".to_owned(), Value::Object(tools)),
        ("urls".to_owned(), Value::from(pins.urls.clone())),
    ]);
    if !pins.unpublished.is_empty() {
        let unpublished = pins.unpublished.iter().map(|(tool, by_platform)| {
            let issues = by_platform
                .iter()
                .map(|(platform, &issue)| (platform.clone(), Value::from(issue)));
            (tool.clone(), Value::Object(Map::from_iter(issues)))
        });
        drop(file.insert(
            "unpublished".to_owned(),
            Value::Object(Map::from_iter(unpublished)),
        ));
    }
    dx_atomic_fs::json::render_formatted(&Value::Object(file))
}

fn release_name(tool: &str, binaries: &[(String, String)]) -> String {
    let mut lines: Vec<String> = binaries
        .iter()
        .map(|(sha, name)| sha256sum_line(sha, name))
        .collect();
    lines.sort();
    let digest = sha256_hex(lines.concat().as_bytes());
    format!("prebuilt-{tool}-{}", digest.get(..12).unwrap_or_default())
}

fn unlicensed(manifest: &str) -> Vec<&str> {
    manifest
        .lines()
        .filter_map(|line| line.strip_prefix("unlicensed "))
        .collect()
}

fn manifest_key(manifest: &str) -> Option<String> {
    manifest
        .lines()
        .find_map(|line| line.strip_prefix("key "))
        .map(str::to_owned)
}

fn file_names(dir: &Path) -> Result<BTreeSet<String>, String> {
    fs::read_dir(dir)
        .and_then(|entries| {
            entries
                .map(|entry| entry.map(|entry| file_name(&entry.path())))
                .collect()
        })
        .map_err(|err| format!("{}: {err}", dir.display()))
}

fn owner<'a>(registry: &'a [Asset], file: &str) -> Option<&'a Asset> {
    registry.iter().find(|asset| {
        file.strip_prefix(asset.name.as_str())
            .is_some_and(|suffix| {
                suffix.is_empty() || suffix == FINGERPRINT || SIDECARS.contains(&suffix)
            })
    })
}

fn same_twice(registry: &[Asset], first: &Path, second: &Path) -> Result<(), String> {
    let (in_first, in_second) = (file_names(first)?, file_names(second)?);
    let mut errors = Vec::new();
    for name in in_first.union(&in_second) {
        let digest = |dir: &Path, names: &BTreeSet<String>| {
            if !names.contains(name) {
                return Ok("no file".to_owned());
            }
            let path = dir.join(name);
            sha256_file_hex(&path)
                .map(|sha| format!("sha256 {sha}"))
                .map_err(|err| format!("{}: {err}", path.display()))
        };
        let (one, two) = (digest(first, &in_first)?, digest(second, &in_second)?);
        if one != two {
            let whose = owner(registry, name).map_or_else(
                || "not registered".to_owned(),
                |asset| format!("{} {}", asset.tool, asset.key),
            );
            errors.push(format!(
                "{whose}: {name}: the first build made {one}, the second {two}"
            ));
        }
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors.join("\n"))
    }
}

fn built_twice(registry: &[Asset], options: &BTreeMap<&str, &str>) -> Result<Built, String> {
    let first = Path::new(required(options, "assets")?);
    same_twice(registry, first, Path::new(required(options, "second")?))?;
    built(registry, first)
}

fn built(registry: &[Asset], dir: &Path) -> Result<Built, String> {
    let mut errors = Vec::new();
    let mut found: BTreeMap<&str, ToolBuilds> = BTreeMap::new();
    let mut result = Built::default();
    for asset in registry {
        let binary = dir.join(&asset.name);
        let files: Vec<PathBuf> = iter::once(binary.clone())
            .chain(SIDECARS.map(|suffix| dir.join(format!("{}{suffix}", asset.name))))
            .collect();
        let fingerprint = dir.join(format!("{}{FINGERPRINT}", asset.name));
        let missing: Vec<String> = files
            .iter()
            .chain([&fingerprint])
            .filter(|file| !file.is_file())
            .map(|file| file.display().to_string())
            .collect();
        if !missing.is_empty() {
            errors.push(format!("not built: {}", missing.join(", ")));
            continue;
        }
        let manifest = dir.join(format!("{}.SOURCE", asset.name));
        let text = fs::read_to_string(&manifest)
            .map_err(|err| format!("{}: {err}", manifest.display()))?;
        let repos = unlicensed(&text);
        if !repos.is_empty() {
            errors.push(format!(
                "{}: no licence text for {}",
                manifest.display(),
                repos.join(", ")
            ));
        }
        let sha = sha256_file_hex(&binary).map_err(|err| format!("{}: {err}", binary.display()))?;
        let builds = found.entry(&asset.tool).or_default();
        builds.binaries.push((sha.clone(), asset.name.clone()));
        let _new = builds.keys.insert(manifest_key(&text));
        drop(builds.sha256.insert(asset.key.clone(), sha));
        let read = fs::read_to_string(&fingerprint)
            .map_err(|err| format!("{}: {err}", fingerprint.display()))?;
        drop(
            builds
                .fingerprint
                .insert(asset.key.clone(), read.trim().to_owned()),
        );
        result
            .files
            .entry(asset.tool.clone())
            .or_default()
            .extend(files);
    }
    for (tool, builds) in &found {
        if builds.keys.len() > 1 {
            errors.push(format!(
                "{tool}: the SOURCE manifests of its binaries name different keys"
            ));
        }
    }
    if !errors.is_empty() {
        return Err(errors.join("\n"));
    }
    for (
        tool,
        ToolBuilds {
            binaries,
            fingerprint,
            keys,
            sha256,
        },
    ) in found
    {
        let release = release_name(tool, &binaries);
        let key = keys.into_iter().next().flatten();
        drop(result.pins.insert(
            tool.to_owned(),
            Pin {
                fingerprint,
                key,
                release,
                sha256,
            },
        ));
    }
    Ok(result)
}

fn verify(registry: &[Asset], built: &Built, pins: &Pins) -> Result<String, String> {
    let mut errors = Vec::new();
    for (tool, pinned) in pins {
        let rebuilt = built.pins.get(tool);
        let keys: BTreeSet<&String> = pinned
            .sha256
            .keys()
            .chain(rebuilt.into_iter().flat_map(|pin| pin.sha256.keys()))
            .collect();
        for key in keys {
            let want = pinned.sha256.get(key).map_or("none", String::as_str);
            let got = rebuilt
                .and_then(|pin| pin.sha256.get(key))
                .map_or("none", String::as_str);
            if want != got {
                errors.push(format!(
                    "{tool} {key}: {PINS} pins sha256 {want}, the rebuild built sha256 {got}"
                ));
            }
        }
        if let Some(rebuilt) = rebuilt
            && pinned.key != rebuilt.key
        {
            errors.push(format!(
                "{tool}: {PINS} pins key {}, the rebuild built key {}",
                pinned.key.as_deref().unwrap_or("none"),
                rebuilt.key.as_deref().unwrap_or("none")
            ));
        }
        if let Some(rebuilt) = rebuilt
            && pinned.sha256 == rebuilt.sha256
            && pinned.release != rebuilt.release
        {
            errors.push(format!(
                "{tool}: {PINS} pins release {}, the rebuild names it {}",
                pinned.release, rebuilt.release
            ));
        }
    }
    if !errors.is_empty() {
        return Err(errors.join("\n"));
    }
    Ok(registry
        .iter()
        .filter_map(|asset| {
            let sha = pins.get(&asset.tool)?.sha256.get(&asset.key)?;
            Some(sha256sum_line(sha, &asset.name))
        })
        .collect())
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default()
}

fn digests(built: &Built) -> Result<BTreeMap<String, String>, String> {
    built
        .files
        .values()
        .flatten()
        .map(|file| {
            let sha = sha256_file_hex(file).map_err(|err| format!("{}: {err}", file.display()))?;
            Ok((file_name(file), sha))
        })
        .collect()
}

fn render_sums(digests: &BTreeMap<String, String>) -> String {
    digests
        .iter()
        .map(|(name, sha)| sha256sum_line(sha, name))
        .collect()
}

fn render_plan(registry: &[Asset], built: &Built) -> String {
    let assets: Map<String, Value> = registry
        .iter()
        .filter_map(|asset| {
            let release = &built.pins.get(&asset.tool)?.release;
            let entry = [
                ("key", &asset.key),
                ("release", release),
                ("tool", &asset.tool),
            ]
            .map(|(field, text)| (field.to_owned(), Value::from(text.as_str())));
            Some((asset.name.clone(), Value::Object(Map::from_iter(entry))))
        })
        .collect();
    let text = serde_json::to_string_pretty(&Value::Object(assets)).unwrap_or_default();
    format!("{text}\n")
}

fn is_tool_name(name: &str) -> bool {
    !name.is_empty()
        && name
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_')
}

fn is_asset_name(name: &str) -> bool {
    name.starts_with("dx-")
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"._-".contains(&byte))
        && !SIDECARS.iter().any(|suffix| name.ends_with(suffix))
}

fn parse_plan(text: &str) -> Result<(Vec<Asset>, BTreeMap<String, String>), String> {
    let bad = |what: &str| format!("{PLAN}: {what}");
    let value: Value = serde_json::from_str(text).map_err(|err| bad(&err.to_string()))?;
    let entries = value
        .as_object()
        .filter(|entries| !entries.is_empty())
        .ok_or_else(|| bad("names no asset"))?;
    let mut assets = Vec::new();
    let mut releases = BTreeMap::new();
    let mut platforms = BTreeSet::new();
    for (name, entry) in entries {
        let field = |field: &str| entry.get(field).and_then(Value::as_str);
        let (Some(key), Some(release), Some(tool)) =
            (field("key"), field("release"), field("tool"))
        else {
            return Err(bad(&format!("{name:?} takes a key, a release and a tool")));
        };
        if !is_asset_name(name) {
            return Err(bad(&format!("{name:?} is not an asset name")));
        }
        if !is_tool_name(tool) {
            return Err(bad(&format!("{tool:?} is not a tool name")));
        }
        if !is_tool_name(&key.replace('.', "_")) {
            return Err(bad(&format!("{key:?} is not a platform")));
        }
        if !platforms.insert((tool, key)) {
            return Err(bad(&format!("{tool} {key:?} has two assets")));
        }
        if *releases
            .entry(tool.to_owned())
            .or_insert_with(|| release.to_owned())
            != release
        {
            return Err(bad(&format!("{tool} has two releases")));
        }
        assets.push(Asset {
            key: key.to_owned(),
            name: name.clone(),
            tool: tool.to_owned(),
        });
    }
    Ok((assets, releases))
}

fn lists_exactly(path: &Path, digests: &BTreeMap<String, String>) -> Result<(), String> {
    let sums = fs::read_to_string(path).map_err(|err| format!("{}: {err}", path.display()))?;
    let actual = render_sums(digests);
    if sums == actual {
        return Ok(());
    }
    let listed: BTreeSet<&str> = sums.lines().collect();
    let found: BTreeSet<&str> = actual.lines().collect();
    Err(format!(
        "{} does not list the files as they are: it has {:?}, they are {:?}",
        path.display(),
        listed.difference(&found).collect::<Vec<_>>(),
        found.difference(&listed).collect::<Vec<_>>()
    ))
}

fn planned(
    plan: &Path,
    first: &Path,
    second: &Path,
    named: &BTreeSet<String>,
) -> Result<(Built, BTreeMap<String, String>), String> {
    let read = |name: &str| {
        let path = plan.join(name);
        fs::read_to_string(&path).map_err(|err| format!("{}: {err}", path.display()))
    };
    let (assets, releases) = parse_plan(&read(PLAN)?)?;
    same_tools(named, &releases.keys().cloned().collect())?;
    if !named.is_empty() {
        only_files_of(&assets, [first, second])?;
    }
    let links: Vec<String> = assets
        .iter()
        .flat_map(|asset| {
            ["", FINGERPRINT]
                .into_iter()
                .chain(SIDECARS)
                .map(|suffix| format!("{}{suffix}", asset.name))
        })
        .filter(|name| {
            [first, second]
                .iter()
                .any(|dir| dir.join(name).is_symlink())
        })
        .collect();
    if !links.is_empty() {
        return Err(format!("not a file but a link: {}", links.join(", ")));
    }
    let built = built(&assets, first)?;
    for (tool, pin) in &built.pins {
        let release = releases.get(tool).map_or("none", String::as_str);
        if release != pin.release {
            return Err(format!(
                "{PLAN}: {tool} names release {release:?}, its files make {}",
                pin.release
            ));
        }
    }
    let digests = digests(&built)?;
    lists_exactly(&plan.join(SUMS), &digests)?;
    same_twice(&assets, first, second)?;
    Ok((built, digests))
}

fn compare(
    release: &Release,
    files: &[PathBuf],
    digests: &BTreeMap<String, String>,
) -> Differences {
    let mut differences = Differences::default();
    for name in files.iter().map(|file| file_name(file)) {
        let sidecar = SIDECARS.iter().any(|suffix| name.ends_with(suffix));
        let want = digests
            .get(&name)
            .map(|sha| format!("sha256:{sha}"))
            .unwrap_or_default();
        match release.assets.get(&name) {
            None => differences
                .errors
                .push(format!("{}: {name} is missing", release.tag)),
            Some(digest) if digest.as_deref() == Some(want.as_str()) => {}
            Some(digest) => {
                let line = format!(
                    "{}: {name} has digest {}, this run built {want}",
                    release.tag,
                    digest.as_deref().unwrap_or("none")
                );
                if sidecar {
                    differences.sidecars.push(line);
                } else {
                    differences.errors.push(line);
                }
            }
        }
    }
    differences
}

fn public_state<'a>(
    releases: &[Release],
    built: &'a Built,
    digests: &BTreeMap<String, String>,
) -> (Differences, Vec<(&'a str, &'a [PathBuf])>) {
    let mut differences = Differences::default();
    let mut absent = Vec::new();
    for (tool, pin) in &built.pins {
        let files = built.files.get(tool).map(Vec::as_slice).unwrap_or_default();
        match releases
            .iter()
            .find(|release| release.tag == pin.release && !release.draft)
        {
            Some(release) => {
                let found = compare(release, files, digests);
                differences.errors.extend(found.errors);
                differences.sidecars.extend(found.sidecars);
            }
            None => absent.push((pin.release.as_str(), files)),
        }
    }
    (differences, absent)
}

fn release_repos(urls: &[String]) -> Result<Vec<&str>, String> {
    let repos: Vec<&str> = urls
        .iter()
        .filter_map(|url| {
            url.strip_prefix("https://github.com/")?
                .strip_suffix("/releases/download/{release}/{asset}")
        })
        .collect();
    if repos.is_empty() {
        return Err(format!("{PINS}: urls names no GitHub release"));
    }
    Ok(repos)
}

fn verify_public(
    releases: &[Release],
    repo: &str,
    built: &Built,
    digests: &BTreeMap<String, String>,
) -> Result<Vec<String>, String> {
    let (Differences { errors, sidecars }, absent) = public_state(releases, built, digests);
    let errors: Vec<String> = absent
        .iter()
        .map(|&(tag, _)| format!("{tag}: no public release"))
        .chain(errors)
        .map(|error| format!("{repo}: {error}"))
        .collect();
    if errors.is_empty() {
        Ok(sidecars)
    } else {
        Err(errors.join("\n"))
    }
}

fn publish(
    gh: &mut dyn GitHub,
    built: &Built,
    digests: &BTreeMap<String, String>,
    notes: &str,
) -> Result<Published, String> {
    let releases = gh.releases()?;
    let (Differences { errors, sidecars }, absent) = public_state(&releases, built, digests);
    if !errors.is_empty() {
        return Err(errors.join("\n"));
    }
    let mut published = Published {
        created: Vec::new(),
        kept: sidecars,
    };
    for (tag, files) in absent {
        for draft in releases.iter().filter(|release| release.tag == tag) {
            gh.delete(&draft.id)?;
        }
        let draft = gh.create(tag, notes, files)?;
        let compared = compare(&draft, files, digests);
        let differences = [compared.errors, compared.sidecars].concat();
        if !differences.is_empty() {
            return Err(differences.join("\n"));
        }
        gh.publish(&draft.id)?;
        published.created.push(tag.to_owned());
    }
    Ok(published)
}

fn git(dir: &Path, args: &[&str]) -> Command {
    let mut command = capture::git(dir);
    let _args: &mut Command = command.args(args);
    command
}

fn checked(mut command: Command) -> Result<String, String> {
    run_checked(&mut command, TIMEOUT)
        .map(|captured| captured.stdout_text())
        .map_err(|err| err.to_string())
}

fn push(dir: &Path, branch: &str) -> Result<bool, String> {
    let mut diff = git(dir, &["diff", "--quiet", "--", PINS]);
    let unchanged = run_captured(&mut diff, TIMEOUT)
        .map_err(|err| err.to_string())?
        .code
        == Some(0);
    if unchanged {
        return Ok(false);
    }
    let commit = ["commit", "--quiet", "--message", COMMIT_MESSAGE, "--", PINS];
    let _committed = checked(git(dir, &[&COMMITTER[..], &commit].concat()))?;
    let _fetched = checked(git(
        dir,
        &[
            "fetch",
            "--quiet",
            "origin",
            &format!("refs/heads/{branch}"),
        ],
    ))?;
    let rebase = ["rebase", "--quiet", "--onto", "FETCH_HEAD", "HEAD~1"];
    let _rebased = checked(git(dir, &[&COMMITTER[..], &rebase].concat()))?;
    let _pushed = checked(git(
        dir,
        &[
            "push",
            "--quiet",
            "origin",
            &format!("HEAD:refs/heads/{branch}"),
        ],
    ))?;
    Ok(true)
}

fn changed_pins<'a>(
    registry: &'a [Asset],
    base: &PinFile,
    pins: &'a PinFile,
) -> Result<Vec<(&'a Asset, &'a str, &'a str)>, String> {
    let mut changed = Vec::new();
    for (tool, pin) in &pins.tools {
        let before = base
            .tools
            .get(tool)
            .filter(|before| before.release == pin.release && base.urls == pins.urls);
        for (key, sha) in &pin.sha256 {
            let asset = registry
                .iter()
                .find(|asset| &asset.tool == tool && &asset.key == key)
                .ok_or_else(|| format!("{PINS}: no recipe builds {tool} {key}"))?;
            if before.and_then(|before| before.sha256.get(key)) != Some(sha) {
                changed.push((asset, pin.release.as_str(), sha.as_str()));
            }
        }
    }
    Ok(changed)
}

fn check_attested(url: &str, sha: &str, repo: &str, file: &Path) -> Result<(), String> {
    let mut download = Command::new("curl");
    let _to_file: &mut Command = download
        .args(["--fail", "--silent", "--show-error", "--location"])
        .args(["--proto", "=https", "--output"])
        .arg(file)
        .arg(url);
    let _downloaded = checked(download)?;
    let got = sha256_file_hex(file).map_err(|err| format!("{}: {err}", file.display()))?;
    if got != sha {
        return Err(format!("{PINS} pins sha256 {sha}, the file has {got}"));
    }
    let mut attestation = Command::new("gh");
    let _of_file: &mut Command = attestation
        .args(["attestation", "verify"])
        .arg(file)
        .args(["--repo", repo])
        .args(["--signer-workflow", &format!("{repo}/{SIGNER}")])
        .args(["--source-ref", "refs/heads/main"])
        .arg("--deny-self-hosted-runners");
    checked(attestation).map(drop)
}

fn attested(
    registry: &[Asset],
    dir: &Path,
    base: &str,
    repo: &str,
    out: &Path,
) -> Result<String, String> {
    let before = checked(git(dir, &["show", &format!("{base}:{PINS}")]))?;
    let pins = read_pins(dir)?;
    let changed = changed_pins(registry, &parse_pins(&before)?, &pins)?;
    fs::create_dir_all(out).map_err(|err| format!("{}: {err}", out.display()))?;
    let mut errors = Vec::new();
    for &(asset, release, sha) in &changed {
        for url in &pins.urls {
            let url = url
                .replace("{release}", release)
                .replace("{asset}", &asset.name);
            if let Err(err) = check_attested(&url, sha, repo, &out.join(&asset.name)) {
                errors.push(format!("{url}: {err}"));
            }
        }
    }
    if errors.is_empty() {
        Ok(format!(
            "{} changed pins are public and attested",
            changed.len()
        ))
    } else {
        Err(errors.join("\n"))
    }
}

fn now() -> Result<u64, String> {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|now| now.as_secs())
        .map_err(|err| err.to_string())
}

fn is_release_name(name: &str) -> bool {
    name.strip_prefix("prebuilt-")
        .and_then(|rest| rest.split_once('-'))
        .is_some_and(|(tool, digest)| {
            is_tool_name(tool)
                && digest.len() == 12
                && digest
                    .bytes()
                    .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
        })
}

struct History<'a> {
    dir: &'a Path,
    names: BTreeSet<String>,
    seen: Vec<String>,
    source: &'a GhCli,
}

impl<'a> History<'a> {
    fn new(source: &'a GhCli, dir: &'a Path) -> Result<Self, String> {
        let mut history = Self {
            dir,
            names: BTreeSet::new(),
            seen: Vec::new(),
            source,
        };
        history.read()?;
        let lost: Vec<String> = read_pins(dir)?
            .tools
            .into_values()
            .map(|pin| pin.release)
            .filter(|release| !history.names.contains(release))
            .collect();
        if lost.is_empty() {
            Ok(history)
        } else {
            Err(format!(
                "the history lacks the present pins of {PINS}: {}",
                lost.join(" ")
            ))
        }
    }

    fn read(&mut self) -> Result<(), String> {
        let pulls = self.source.read(
            "pulls?state=open&per_page=100",
            &["--paginate", "--jq", ".[].number"],
        )?;
        let mut fetch = git(
            self.dir,
            &[
                "fetch",
                "--quiet",
                "--force",
                "--no-tags",
                "--refmap=",
                "origin",
                "+refs/heads/*:refs/prebuilt/heads/*",
                "+refs/tags/*:refs/prebuilt/tags/*",
            ],
        );
        let _with_pulls: &mut Command = fetch.args(
            pulls
                .lines()
                .map(|pull| format!("+refs/pull/{pull}/head:refs/prebuilt/pull/{pull}")),
        );
        let _fetched = checked(fetch)?;
        let shallow = ["rev-parse", "--is-shallow-repository"];
        if checked(git(self.dir, &shallow))?.trim() != "false" {
            return Err(format!(
                "{} is a shallow clone, which hides old pins",
                self.dir.display()
            ));
        }
        let tips = checked(git(self.dir, &["rev-list", "--all", "--no-walk"]))?;
        let mut log = git(
            self.dir,
            &[
                "log",
                "--all",
                "--diff-merges=first-parent",
                "--patch",
                "--root",
                "--text",
                "--no-renames",
                "--no-ext-diff",
                "--no-textconv",
                "--format=",
                &format!("-G{RELEASE_NAME}"),
                "--not",
            ],
        );
        let _without_seen: &mut Command = log.args(&self.seen);
        self.names.extend(
            checked(log)?
                .split(|letter: char| {
                    !letter.is_ascii_alphanumeric() && letter != '_' && letter != '-'
                })
                .filter(|word| is_release_name(word))
                .map(str::to_owned),
        );
        self.seen = tips.lines().map(str::to_owned).collect();
        Ok(())
    }

    fn pins_now(&mut self, tag: &str) -> Result<bool, String> {
        let active = self.source.read(
            "actions/workflows/prebuilt.yml/runs?per_page=100",
            &[
                "--paginate",
                "--jq",
                ".workflow_runs[] | select(.status != \"completed\") | .html_url",
            ],
        )?;
        if !active.trim().is_empty() {
            return Err(format!(
                "a run that may publish or pin a release has not finished: {}",
                active.trim().replace('\n', " ")
            ));
        }
        self.read()?;
        Ok(self.names.contains(tag))
    }
}

fn unpinned<'a>(
    releases: &'a [Release],
    pinned: &BTreeSet<String>,
    before: u64,
) -> Result<Vec<&'a Release>, String> {
    let mut old = Vec::new();
    for release in releases {
        if release.draft || !is_release_name(&release.tag) || pinned.contains(&release.tag) {
            continue;
        }
        let published = release
            .published
            .ok_or_else(|| format!("{}: GitHub names no publication time", release.tag))?;
        if published < before {
            old.push(release);
        }
    }
    Ok(old)
}

fn clean(
    gh: &mut GhCli,
    history: &mut History<'_>,
    days: u64,
    delete: bool,
) -> Result<String, String> {
    let before = now()?.saturating_sub(days.saturating_mul(24 * 60 * 60));
    let releases = gh.releases()?;
    let old = unpinned(&releases, &history.names, before)?;
    let listed = |title: &str, tags: &[&str]| format!("{title} {}: {}", tags.len(), tags.join(" "));
    let tags: Vec<&str> = old.iter().map(|release| release.tag.as_str()).collect();
    let kept: Vec<&str> = releases
        .iter()
        .map(|release| release.tag.as_str())
        .filter(|tag| !tags.contains(tag))
        .collect();
    let kept = listed("kept", &kept);
    if !delete {
        return Ok(format!(
            "{kept}\n{}",
            listed("deleted nothing, would delete", &tags)
        ));
    }
    let mut deleted = Vec::new();
    let mut pinned_since = Vec::new();
    for release in old {
        let tag = release.tag.as_str();
        let failed = |err| format!("{err}\n{tag} failed, {}", listed("deleted", &deleted));
        if history.pins_now(tag).map_err(failed)? {
            pinned_since.push(tag);
            continue;
        }
        gh.delete(&release.id)
            .and_then(|()| gh.delete_tag(tag))
            .map_err(failed)?;
        deleted.push(tag);
    }
    Ok(format!(
        "{kept}\n{}\n{}",
        listed("kept, pinned since the list", &pinned_since),
        listed("deleted", &deleted)
    ))
}

fn told_to_wait(head: &str, now: u64) -> Option<Duration> {
    let mut lines = head.lines();
    let status = lines.next()?.split_whitespace().nth(1)?;
    if !matches!(status, "403" | "429") {
        return None;
    }
    let headers: BTreeMap<String, u64> = lines
        .filter_map(|line| {
            let (name, value) = line.split_once(':')?;
            Some((name.to_ascii_lowercase(), value.trim().parse().ok()?))
        })
        .collect();
    let seconds = headers.get("retry-after").copied().or_else(|| {
        let reset = headers.get("x-ratelimit-reset")?;
        (headers.get("x-ratelimit-remaining") == Some(&0)).then(|| reset.saturating_sub(now))
    })?;
    Some(Duration::from_secs(seconds.max(1)))
}

struct GhCli {
    repo: String,
    token: Option<String>,
    wait_left: Duration,
}

impl GhCli {
    fn new(repo: &str) -> Self {
        Self {
            repo: repo.to_owned(),
            token: None,
            wait_left: WAIT_LIMIT,
        }
    }

    fn for_deletion(repo: &str, token: Option<String>) -> Self {
        Self {
            repo: repo.to_owned(),
            token,
            wait_left: Duration::ZERO,
        }
    }

    fn command(&self) -> Command {
        let mut command = Command::new("gh");
        if let Some(ref token) = self.token {
            let _authorized: &mut Command = command.env("GH_TOKEN", token);
        }
        command
    }

    fn delete_tag(&mut self, tag: &str) -> Result<(), String> {
        let url = format!("repos/{}/git/refs/tags/{tag}", self.repo);
        self.write("DELETE", &url, &[]).map(drop)
    }

    fn read(&self, path: &str, args: &[&str]) -> Result<String, String> {
        let mut command = self.command();
        let _configured: &mut Command = command
            .args(["api", &format!("repos/{}/{path}", self.repo)])
            .args(args);
        checked(command)
    }

    fn write(&mut self, method: &str, url: &str, args: &[&str]) -> Result<String, String> {
        loop {
            let mut command = self.command();
            let _configured: &mut Command = command
                .args(["api", url, "--include", "--method", method])
                .args(args);
            let done = run_captured(&mut command, TIMEOUT).map_err(|err| err.to_string())?;
            let answer = done.stdout_text().replace('\r', "");
            let (head, body) = answer.split_once("\n\n").unwrap_or((&answer, ""));
            if done.success() {
                return Ok(body.to_owned());
            }
            let wait = told_to_wait(head, now()?)
                .filter(|wait| *wait <= self.wait_left)
                .ok_or_else(|| format!("{method} {url}: {}", done.stderr_text().trim()))?;
            self.wait_left -= wait;
            thread::sleep(wait);
        }
    }

    fn release_url(&self, id: &str) -> String {
        format!("repos/{}/releases/{id}", self.repo)
    }
}

fn parse_release(line: &str) -> Result<Release, String> {
    let bad = || format!("GitHub lists a release as {line}");
    let value: Value = serde_json::from_str(line).map_err(|err| format!("{}: {err}", bad()))?;
    let assets = value
        .get("assets")
        .and_then(Value::as_array)
        .ok_or_else(bad)?
        .iter()
        .map(|asset| {
            let name = asset.get("name").and_then(Value::as_str).ok_or_else(bad)?;
            let digest = asset.get("digest").and_then(Value::as_str);
            Ok((name.to_owned(), digest.map(str::to_owned)))
        })
        .collect::<Result<_, String>>()?;
    Ok(Release {
        assets,
        draft: value
            .get("draft")
            .and_then(Value::as_bool)
            .ok_or_else(bad)?,
        id: value
            .get("id")
            .and_then(Value::as_u64)
            .ok_or_else(bad)?
            .to_string(),
        published: value.get("published").and_then(Value::as_u64),
        tag: value
            .get("tag")
            .and_then(Value::as_str)
            .ok_or_else(bad)?
            .to_owned(),
    })
}

impl GitHub for GhCli {
    fn releases(&mut self) -> Result<Vec<Release>, String> {
        let query = format!(".[] | {RELEASE_QUERY}");
        self.read("releases", &["--paginate", "--jq", &query])?
            .lines()
            .map(parse_release)
            .collect()
    }

    fn create(&mut self, tag: &str, notes: &str, files: &[PathBuf]) -> Result<Release, String> {
        let created = self.write(
            "POST",
            &format!("repos/{}/releases", self.repo),
            &[
                "-f",
                &format!("tag_name={tag}"),
                "-f",
                &format!("name={tag}"),
                "-f",
                &format!("body={notes}"),
                "-F",
                "draft=true",
            ],
        )?;
        let id = serde_json::from_str::<Value>(&created)
            .ok()
            .and_then(|release| release.get("id")?.as_u64())
            .ok_or_else(|| format!("{tag}: GitHub created a release without an id"))?
            .to_string();
        for file in files {
            let url = format!(
                "https://uploads.github.com/{}/assets?name={}",
                self.release_url(&id),
                file_name(file)
            );
            let input = file.to_string_lossy();
            let _uploaded = self.write(
                "POST",
                &url,
                &[
                    "--header",
                    "Content-Type: application/octet-stream",
                    "--input",
                    &input,
                ],
            )?;
        }
        parse_release(&self.read(&format!("releases/{id}"), &["--jq", RELEASE_QUERY])?)
    }

    fn publish(&mut self, id: &str) -> Result<(), String> {
        self.write(
            "PATCH",
            &self.release_url(id),
            &["-F", "draft=false", "-f", "make_latest=false"],
        )
        .map(drop)
    }

    fn delete(&mut self, id: &str) -> Result<(), String> {
        self.write("DELETE", &self.release_url(id), &[]).map(drop)
    }
}

fn options(args: &[String]) -> Result<BTreeMap<&str, &str>, String> {
    let mut options = BTreeMap::new();
    let mut rest = args.iter();
    while let Some(flag) = rest.next() {
        let name = flag.strip_prefix("--").ok_or_else(|| USAGE.to_owned())?;
        let value = rest.next().ok_or_else(|| USAGE.to_owned())?;
        let _previous = options.insert(name, value.as_str());
    }
    Ok(options)
}

fn required<'a>(options: &BTreeMap<&str, &'a str>, name: &str) -> Result<&'a str, String> {
    options
        .get(name)
        .copied()
        .ok_or_else(|| format!("missing --{name}\n{USAGE}"))
}

fn parse_platforms(options: &BTreeMap<&str, &str>) -> Result<BTreeSet<String>, String> {
    serde_json::from_str(required(options, "platforms")?)
        .map_err(|err| format!("--platforms: {err}"))
}

fn read_pins(dir: &Path) -> Result<PinFile, String> {
    parse_pins(&fs::read_to_string(dir.join(PINS)).map_err(|err| format!("{PINS}: {err}"))?)
}

fn render_kept(sidecars: &[String]) -> String {
    sidecars
        .iter()
        .flat_map(|line| ["\nkept the published file, ", line])
        .collect()
}

fn write(path: &Path, text: &str) -> Result<(), String> {
    fs::write(path, text).map_err(|err| format!("{}: {err}", path.display()))
}

fn parse_inputs(
    options: &BTreeMap<&str, &str>,
    flag: &str,
) -> Result<BTreeMap<String, String>, String> {
    serde_json::from_str(required(options, flag)?).map_err(|err| format!("--{flag}: {err}"))
}

fn current(
    branch: &BTreeMap<String, String>,
    merged: &BTreeMap<String, String>,
    named: &BTreeSet<String>,
) -> Result<String, String> {
    let behind: Vec<&str> = branch
        .iter()
        .filter(|(tool, _)| named.is_empty() || named.contains(*tool))
        .filter(|(tool, key)| merged.get(*tool) != Some(*key))
        .map(|(tool, _)| tool.as_str())
        .collect();
    if behind.is_empty() {
        return Ok("main changes no input of the archives to build".to_owned());
    }
    Err(format!(
        "main changed the inputs of {}, so this run could not pin them. Merge main into the branch and dispatch again.",
        behind.join(", ")
    ))
}

fn keep_stale(
    built: &mut Pins,
    pinned: &Pins,
    inputs: &BTreeMap<String, String>,
) -> Result<BTreeMap<String, &'static str>, String> {
    let mut stale = BTreeMap::new();
    for (name, pin) in built.iter() {
        let reason = match (pin.key.as_ref(), inputs.get(name)) {
            (None, Some(key)) if !key.is_empty() => {
                return Err(format!(
                    "{name}: the .SOURCE of the built archive has no key, but its inputs are {key}"
                ));
            }
            (None, _) => continue,
            (Some(key), Some(now)) if key == now => continue,
            (Some(_), Some(_)) => "changed its inputs",
            (Some(_), None) => "removed the archive",
        };
        let _previous = stale.insert(name.clone(), reason);
    }
    for name in stale.keys() {
        let _built = match pinned.get(name) {
            Some(pin) => built.insert(name.clone(), pin.clone()),
            None => built.remove(name),
        };
    }
    Ok(stale)
}

fn write_pins(dir: &Path, tools: Pins) -> Result<(), String> {
    let real =
        |path: &Path| fs::canonicalize(path).map_err(|err| format!("{}: {err}", path.display()));
    let file = real(&dir.join(PINS))?;
    if file != real(dir)?.join(PINS) {
        return Err(format!("{PINS} is a link to {}", file.display()));
    }
    let mut pins = read_pins(dir)?;
    pins.tools = tools;
    drop_published(&mut pins);
    write(&file, &render_pins(&pins))
}

fn bundle_files(path: &Path) -> Result<BTreeMap<String, String>, String> {
    let failed = |err: io::Error| format!("{}: {err}", path.display());
    let limits = Limits {
        max_entries: usize::MAX,
        max_entry_bytes: u64::MAX,
        max_total_bytes: u64::MAX,
    };
    let tar = fs::read(path)
        .and_then(|bytes| dx_archive::gunzip(bytes.as_slice(), u64::MAX))
        .map_err(failed)?;
    let mut files = BTreeMap::new();
    dx_archive::visit_tar(tar.as_slice(), limits, |name, kind, body| {
        if kind == EntryKind::File
            && let Some((_bundle, member)) = name.split_once('/')
        {
            let mut bytes = Vec::new();
            let _read = body.read_to_end(&mut bytes)?;
            drop(files.insert(member.to_owned(), sha256_hex(&bytes)));
        }
        Ok(())
    })
    .map_err(failed)?;
    Ok(files)
}

fn download(url: &str, file: &Path) -> Result<(), String> {
    let mut download = Command::new("curl");
    let _to_file: &mut Command = download
        .args(["--fail", "--silent", "--show-error", "--location"])
        .args(["--proto", "=https", "--output"])
        .arg(file)
        .arg(url);
    checked(download).map(drop)
}

fn stale_overlaps(
    registry: &[Asset],
    pins: &PinFile,
    built: &Built,
    work: &Path,
) -> Result<Vec<String>, String> {
    let others: Vec<(&String, &Pin)> = pins
        .tools
        .iter()
        .filter(|(tool, _)| !built.files.contains_key(*tool))
        .collect();
    let url = pins
        .urls
        .first()
        .ok_or_else(|| format!("{PINS}: urls is empty"))?;
    if others.is_empty() {
        return Ok(Vec::new());
    }
    let mut ours = BTreeMap::new();
    for bundle in built.files.values().flatten() {
        if file_name(bundle).ends_with(".source.tar.gz") {
            ours.extend(bundle_files(bundle)?);
        }
    }
    fs::create_dir_all(work).map_err(|err| format!("{}: {err}", work.display()))?;
    let mut warnings = Vec::new();
    for (tool, pin) in others {
        let mut differing = BTreeSet::new();
        for key in pin.sha256.keys() {
            let Some(asset) = registry
                .iter()
                .find(|asset| &asset.tool == tool && &asset.key == key)
            else {
                warnings.push(format!(
                    "::warning::{tool} {key}: no recipe builds it, so its sources were not compared"
                ));
                continue;
            };
            let name = format!("{}.source.tar.gz", asset.name);
            let file = work.join(&name);
            download(
                &url.replace("{release}", &pin.release)
                    .replace("{asset}", &name),
                &file,
            )?;
            differing.extend(
                bundle_files(&file)?
                    .into_iter()
                    .filter(|(member, sha)| ours.get(member).is_some_and(|mine| mine != sha))
                    .map(|(member, _)| member),
            );
            fs::remove_file(&file).map_err(|err| format!("{}: {err}", file.display()))?;
        }
        if !differing.is_empty() {
            let shown: Vec<&str> = differing.iter().take(3).map(String::as_str).collect();
            warnings.push(format!(
                "::warning::{tool} is pinned to a build from other sources: {} of its files differ from what this run built from, among them {}. Name it in tools too.",
                differing.len(),
                shown.join(", ")
            ));
        }
    }
    Ok(warnings)
}

fn run(args: &[String]) -> Result<String, String> {
    let (command, rest) = args.split_first().ok_or_else(|| USAGE.to_owned())?;
    let options = options(rest)?;
    let registry = parse_registry(REGISTRY)?;
    let named = named(&options)?;
    match command.as_str() {
        "current" => current(
            &parse_inputs(&options, "branch-inputs")?,
            &parse_inputs(&options, "inputs")?,
            &named,
        ),
        "hosts" => {
            let _known = selected(&registry, &named)?;
            let platforms = Value::from_iter(hosts(REGISTRY, &named));
            write(
                Path::new(required(&options, "out")?),
                &format!("platforms={platforms}\n"),
            )?;
            let tools = named
                .iter()
                .map(String::as_str)
                .collect::<Vec<_>>()
                .join(", ");
            let tools = if tools.is_empty() {
                "every tool".to_owned()
            } else {
                tools
            };
            Ok(format!("{tools} build on {platforms}"))
        }
        "plan" => {
            let assets = selected(&registry, &named)?;
            if !named.is_empty() {
                let dir = |name| required(&options, name).map(Path::new);
                only_files_of(&assets, [dir("assets")?, dir("second")?])?;
            }
            let built = built_twice(&assets, &options)?;
            let out = Path::new(required(&options, "out")?);
            fs::create_dir_all(out).map_err(|err| format!("{}: {err}", out.display()))?;
            write(&out.join(PLAN), &render_plan(&registry, &built))?;
            write(&out.join(SUMS), &render_sums(&digests(&built)?))?;
            Ok(format!("planned {} releases", built.pins.len()))
        }
        "check" => {
            let (_built, digests) = planned(
                Path::new(required(&options, "plan")?),
                Path::new(required(&options, "assets")?),
                Path::new(required(&options, "second")?),
                &named,
            )?;
            write(
                Path::new(required(&options, "out")?),
                &render_sums(&digests),
            )?;
            Ok(format!("the plan lists all {} files", digests.len()))
        }
        "publish" => {
            let (built, digests) = planned(
                Path::new(required(&options, "plan")?),
                Path::new(required(&options, "assets")?),
                Path::new(required(&options, "second")?),
                &named,
            )?;
            lists_exactly(Path::new(required(&options, "attested")?), &digests)?;
            let notes = format!(
                "Prebuilt tool binaries with their sources and licence texts, built from {} in {}.",
                required(&options, "commit")?,
                required(&options, "run")?
            );
            let mut gh = GhCli::new(required(&options, "repo")?);
            let published = publish(&mut gh, &built, &digests, &notes)?;
            Ok(format!(
                "published: {}{}",
                published.created.join(" "),
                render_kept(&published.kept)
            ))
        }
        "pin" => {
            let (mut built, _digests) = planned(
                Path::new(required(&options, "plan")?),
                Path::new(required(&options, "assets")?),
                Path::new(required(&options, "second")?),
                &named,
            )?;
            let dir = Path::new(required(&options, "dir")?);
            let branch = required(&options, "branch")?;
            let inputs = parse_inputs(&options, "inputs")?;
            let stale = keep_stale(&mut built.pins, &read_pins(dir)?.tools, &inputs)?;
            let mut report = Vec::new();
            if named.is_empty() {
                write_pins(dir, built.pins)?;
            } else {
                let mut pins = read_pins(dir)?.tools;
                pins.extend(built.pins.clone());
                write_pins(dir, pins)?;
                let work = Path::new(required(&options, "plan")?).join("published");
                report = stale_overlaps(&registry, &read_pins(dir)?, &built, &work)?;
            }
            let pushed = push(dir, branch)?;
            report.insert(0, format!("pushed new pins: {pushed}"));
            report.extend(stale.iter().map(|(name, reason)| {
                format!("::warning::{name} keeps its old pin: main or {branch} {reason} after this run built it. Merge main into {branch} and dispatch again.")
            }));
            Ok(report.join("\n"))
        }
        "verify" => {
            let left_out = match options.get("platforms") {
                Some(_) => {
                    let platforms: BTreeSet<String> = parse_platforms(&options)?;
                    built_elsewhere(REGISTRY, &platforms)
                }
                None => BTreeSet::new(),
            };
            let mut pins = read_pins(Path::new("."))?;
            let unpublished = unpublished_files(&pins.unpublished);
            let here: Vec<Asset> = registry
                .iter()
                .filter(|asset| {
                    let file = (asset.tool.clone(), asset.key.clone());
                    !left_out.contains(&file) && !unpublished.contains(&file)
                })
                .cloned()
                .collect();
            let mut built = built_twice(&here, &options)?;
            let manifest = required(&options, "manifest")?;
            let mut trimmed = leave_out(&mut pins.tools, &left_out);
            trimmed.extend(unpublished.into_iter().map(|(tool, _)| tool));
            keep_release_names(&mut built.pins, &pins.tools, &trimmed);
            let subjects = verify(&registry, &built, &pins.tools)?;
            built.pins.retain(|tool, _| pins.tools.contains_key(tool));
            let digests = digests(&built)?;
            let mut kept = Vec::new();
            for repo in release_repos(&pins.urls)? {
                let releases = GhCli::new(repo).releases()?;
                kept.extend(verify_public(&releases, repo, &built, &digests)?);
            }
            write(Path::new(manifest), &subjects)?;
            Ok(format!(
                "the rebuild and the public releases match every pin of {PINS}; wrote {manifest}{}",
                render_kept(&kept)
            ))
        }
        "attested" => attested(
            &registry,
            Path::new(required(&options, "dir")?),
            required(&options, "base")?,
            required(&options, "repo")?,
            Path::new(required(&options, "out")?),
        ),
        "clean" => {
            let days = required(&options, "older-than-days")?
                .parse()
                .map_err(|err| format!("--older-than-days: {err}"))?;
            let delete = options
                .get("delete")
                .map_or(Ok(false), |delete| delete.parse())
                .map_err(|err| format!("--delete: {err}"))?;
            let source = GhCli::new(required(&options, "source")?);
            let mut gh =
                GhCli::for_deletion(required(&options, "repo")?, env::var(RELEASES_TOKEN).ok());
            let mut history = History::new(&source, Path::new(required(&options, "dir")?))?;
            clean(&mut gh, &mut history, days, delete)
        }
        _ => Err(USAGE.to_owned()),
    }
}

fn main() -> ExitCode {
    if let Some(dir) = env::var_os("BUILD_WORKSPACE_DIRECTORY")
        && let Err(err) = env::set_current_dir(&dir)
    {
        drop(writeln!(io::stderr(), "release: {}: {err}", dir.display()));
        return ExitCode::FAILURE;
    }
    let args: Vec<String> = env::args().skip(1).collect();
    match run(&args) {
        Ok(message) => {
            drop(writeln!(io::stdout(), "release: {message}"));
            ExitCode::SUCCESS
        }
        Err(error) => {
            drop(writeln!(io::stderr(), "release: {error}"));
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests;
