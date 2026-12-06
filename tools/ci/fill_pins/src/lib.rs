//! Fills the pinned checksums of the release manifests.

extern crate alloc;

use alloc::collections::BTreeMap;
use core::fmt::Write as _;
use std::path::Path;

/// Main checksum manifest name.
pub const MANIFEST: &str = "dx-sha256sums.txt";
/// Gazelle checksum manifest name.
pub const GAZELLE_MANIFEST: &str = "dx-gazelle-sha256sums.txt";
/// Jar checksum manifest name.
pub const JAR_MANIFEST: &str = "dx-jar-sha256sums.txt";
/// Haskell checksum manifest name.
pub const HASKELL_MANIFEST: &str = "dx-haskell-sha256sums.txt";
/// Tool checksum manifest name.
pub const TOOL_MANIFEST: &str = "dx-tool-sha256sums.txt";
/// Runtimes checksum manifest name.
pub const RUNTIMES_MANIFEST: &str = "dx-runtimes-sha256sums.txt";
/// Sigstore bundle name for the main manifest.
pub const BUNDLE: &str = "dx-sha256sums.txt.sigstore.json";

/// All checksum manifest names.
pub const MANIFESTS: [&str; 6] = [
    MANIFEST,
    GAZELLE_MANIFEST,
    JAR_MANIFEST,
    HASKELL_MANIFEST,
    TOOL_MANIFEST,
    RUNTIMES_MANIFEST,
];

/// Tool registry text.
pub const REGISTRY: &str = include_str!(env!("DX_PREBUILT_REGISTRY"));

/// Archive registry text.
pub const ARCHIVES: &str = include_str!(env!("DX_PREBUILT_ARCHIVES"));

/// Command that regenerates the inputs file.
pub const UPDATE_INPUTS: &str = "tools/dx run //cli/prebuilt:update_inputs";

const TOOL_COMPANIONS: [&str; 3] = ["-LICENSE", "-source.crate", "-source.tar.gz"];

const LIBRARY_COMPANIONS: [&str; 4] = [
    "dx-haskell-gmp-LICENSE",
    "dx-haskell-gmp-source.tar.xz",
    "dx-haskell-gmp-source.patch",
    "dx-haskell-gmp-ghc-source.tar.xz",
];

const COMPANION_SUFFIXES: [&str; 3] = [".tar.gz", ".zip", "-pdb.zip"];

/// One registry line: tool, platform key and asset.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// Asset file name.
    pub asset: String,
    /// Platform key.
    pub key: String,
    /// Tool name.
    pub tool: String,
}

/// Parses registry text into entries.
pub fn parse_registry(text: &str) -> Result<Vec<Entry>, String> {
    text.lines()
        .filter(|line| !line.is_empty())
        .map(
            |line| match *line.split(' ').collect::<Vec<_>>().as_slice() {
                [tool, key, asset] => Ok(Entry {
                    asset: asset.to_owned(),
                    key: key.to_owned(),
                    tool: tool.to_owned(),
                }),
                _ => Err(format!("registry: bad line {line:?}")),
            },
        )
        .collect()
}

/// Filled pins file and runtimes index.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pinned {
    /// Filled pins file text.
    pub pins_bzl: String,
    /// Runtimes index JSON.
    pub runtimes: String,
}

/// Verifies the manifests and fills the pins from them.
pub fn fill<V: Fn(&Path, &Path) -> Result<(), String>>(
    tag: &str,
    dir: &Path,
    pins_bzl: &str,
    inputs: &str,
    repo: &str,
    verify: V,
) -> Result<Pinned, String> {
    check_tag(tag, pins_bzl)?;
    let bundle = dir.join(BUNDLE);
    let manifests: Vec<_> = MANIFESTS.iter().map(|name| dir.join(name)).collect();
    for file in manifests.iter().chain([&bundle]) {
        if !file.is_file() {
            return Err(format!("{} is missing", file.display()));
        }
    }
    let mut texts = Vec::new();
    for manifest in &manifests {
        verify(manifest, &bundle)?;
        texts.push((manifest.display().to_string(), read(manifest)?));
    }
    fill_from_manifests(tag, &texts, pins_bzl, inputs, repo)
}

/// Reads a file as text.
pub fn read(path: &Path) -> Result<String, String> {
    std::fs::read_to_string(path).map_err(|err| format!("read {}: {err}", path.display()))
}

/// Builds the pins and runtimes from the manifest texts.
pub fn fill_from_manifests(
    tag: &str,
    manifests: &[(String, String)],
    pins_bzl: &str,
    inputs: &str,
    repo: &str,
) -> Result<Pinned, String> {
    check_tag(tag, pins_bzl)?;
    check_repo(repo)?;
    let tools = parse_registry(REGISTRY)?;
    let archives = parse_registry(ARCHIVES)?;
    let hashes = manifest_hashes(&tools, &archives, manifests)?;
    let hash_of = |entry: &Entry| {
        hashes
            .get(entry.asset.as_str())
            .copied()
            .ok_or_else(|| format!("{} has no line in the manifests", entry.asset))
    };
    let mut pins: BTreeMap<&str, BTreeMap<&str, &str>> = BTreeMap::new();
    for entry in &tools {
        pins.entry(entry.tool.as_str())
            .or_default()
            .insert(entry.key.as_str(), hash_of(entry)?);
    }
    let pins_for_repo = rewrite_repo(pins_bzl, repo)?;
    let fingerprints = parse_inputs(inputs)?;
    let mut index = Index::new();
    for entry in &archives {
        let fingerprint = fingerprints.get(&entry.tool).ok_or_else(|| {
            format!(
                "cli/prebuilt/inputs.json has no {}; run {UPDATE_INPUTS}",
                entry.tool
            )
        })?;
        let archive = Archive {
            inputs: fingerprint.clone(),
            sha256: hash_of(entry)?.to_owned(),
            url: release_url(&pins_for_repo, tag, &entry.asset)?,
        };
        if index.insert(entry.key.clone(), archive).is_some() {
            return Err(format!("two archives name the platform {}", entry.key));
        }
    }
    Ok(Pinned {
        pins_bzl: replace_pins(&pins_for_repo, &render_pins(&pins))?,
        runtimes: render_json(&index)?,
    })
}

fn manifest_hashes<'a>(
    tools: &'a [Entry],
    archives: &'a [Entry],
    manifests: &'a [(String, String)],
) -> Result<BTreeMap<&'a str, &'a str>, String> {
    let known: BTreeMap<&str, &Entry> = tools
        .iter()
        .chain(archives)
        .map(|entry| (entry.asset.as_str(), entry))
        .collect();
    let mut hashes: BTreeMap<&str, &str> = BTreeMap::new();
    for manifest in manifests {
        let name = manifest.0.as_str();
        let text = manifest.1.as_str();
        for line in text.lines() {
            let Some((hash, asset)) = line.split_once("  ") else {
                return Err(format!("{name}: bad line {line:?}"));
            };
            if !known.contains_key(asset) {
                if companion_of(asset, &known) {
                    continue;
                }
                return Err(format!(
                    "{name}: {asset:?} is not in cli/prebuilt/tools.bzl"
                ));
            }
            if hash.len() != 64
                || !hash
                    .bytes()
                    .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
            {
                return Err(format!("{name}: {asset} hash is not 64 lowercase hex"));
            }
            if hashes.insert(asset, hash).is_some() {
                return Err(format!("{name}: {asset} is listed twice"));
            }
        }
    }
    Ok(hashes)
}

/// One prebuilt archive for a platform.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Archive {
    /// Fingerprint of the build inputs.
    pub inputs: String,
    /// SHA-256 of the archive.
    pub sha256: String,
    /// Download URL.
    pub url: String,
}

/// Prebuilt archives keyed by platform.
pub type Index = BTreeMap<String, Archive>;

/// Parses the inputs file into tool fingerprints.
pub fn parse_inputs(text: &str) -> Result<BTreeMap<String, String>, String> {
    serde_json::from_str(text).map_err(|err| format!("cli/prebuilt/inputs.json: {err}"))
}

/// Fails when a tag was built from other inputs than the current ones.
pub fn same_inputs(tag: &str, tagged: &str, current: &str) -> Result<(), String> {
    let tagged_inputs = parse_inputs(tagged)?;
    let current_inputs = parse_inputs(current)?;
    let differ: Vec<&str> = tagged_inputs
        .keys()
        .chain(current_inputs.keys())
        .filter(|archive| tagged_inputs.get(*archive) != current_inputs.get(*archive))
        .map(String::as_str)
        .collect::<alloc::collections::BTreeSet<_>>()
        .into_iter()
        .collect();
    if differ.is_empty() {
        return Ok(());
    }
    Err(format!(
        "{tag} built {} from other inputs than cli/prebuilt/inputs.json, so its prebuilts do not apply; release from a commit with these inputs",
        differ.join(", ")
    ))
}

/// Renders a value as pretty JSON with a trailing newline.
pub fn render_json<T: serde::Serialize>(value: &T) -> Result<String, String> {
    serde_json::to_string_pretty(value)
        .map(|text| format!("{text}\n"))
        .map_err(|err| err.to_string())
}

/// Keeps the prebuilt runtimes that match the fingerprint.
pub fn fresh_index(
    text: &str,
    fingerprint: &str,
    platforms: &[&str],
    drop: bool,
) -> Result<Index, String> {
    let entries: BTreeMap<String, serde_json::Value> =
        serde_json::from_str(text).map_err(|err| format!("runtimes_prebuilt.json: {err}"))?;
    let listed: Vec<String> = entries.keys().cloned().collect();
    let fresh: Index = entries
        .into_iter()
        .filter(|entry| platforms.contains(&entry.0.as_str()))
        .filter_map(|(platform, value)| {
            serde_json::from_value::<Archive>(value)
                .ok()
                .filter(|archive| archive.inputs == fingerprint)
                .map(|archive| (platform, archive))
        })
        .collect();
    let stale: Vec<String> = listed
        .into_iter()
        .filter(|platform| !fresh.contains_key(platform))
        .collect();
    if !drop && !stale.is_empty() {
        return Err(format!(
            "the prebuilt runtimes of {} are stale and would drop to a source build",
            stale.join(", ")
        ));
    }
    Ok(fresh)
}

fn release_url(pins_bzl: &str, tag: &str, asset: &str) -> Result<String, String> {
    let template = pins_bzl
        .lines()
        .find_map(|line| line.strip_prefix("URL_TEMPLATE = \""))
        .and_then(|rest| rest.strip_suffix('"'))
        .ok_or_else(|| "pins.bzl has no URL_TEMPLATE".to_owned())?;
    let version = tag
        .strip_prefix('v')
        .ok_or_else(|| format!("tag {tag} has no v prefix"))?;
    Ok(template
        .replace("{version}", version)
        .replace("{asset}", asset))
}

fn companion_of(asset: &str, known: &BTreeMap<&str, &Entry>) -> bool {
    if LIBRARY_COMPANIONS.contains(&asset) {
        return true;
    }
    if let Some(tool) = TOOL_COMPANIONS
        .iter()
        .find_map(|suffix| asset.strip_suffix(suffix))
    {
        return known.iter().any(|(candidate, entry)| {
            candidate
                .strip_prefix(tool)
                .and_then(|rest| rest.strip_prefix('-'))
                .is_some_and(|platform| platform.starts_with(&entry.key.replacen('_', "-", 1)))
        });
    }
    let base = asset.strip_suffix(".spdx.json").unwrap_or(asset);
    COMPANION_SUFFIXES.iter().any(|suffix| {
        base.strip_suffix(suffix)
            .is_some_and(|stem| known.contains_key(stem))
    })
}

fn render_pins(pins: &BTreeMap<&str, BTreeMap<&str, &str>>) -> String {
    let mut out = String::from("PINS = {\n");
    for (tool, by_key) in pins {
        writeln!(out, "    \"{tool}\": {{").unwrap_or_default();
        for (key, hash) in by_key {
            writeln!(out, "        \"{key}\": \"{hash}\",").unwrap_or_default();
        }
        out.push_str("    },\n");
    }
    out.push_str("}\n");
    out
}

fn replace_pins(pins_bzl: &str, rendered: &str) -> Result<String, String> {
    let start = pins_bzl
        .find("\nPINS = ")
        .ok_or_else(|| "pins.bzl has no PINS".to_owned())?;
    let head = pins_bzl
        .get(..=start)
        .ok_or_else(|| "pins.bzl has no PINS".to_owned())?;
    Ok(format!("{head}{rendered}"))
}

fn check_tag(tag: &str, pins_bzl: &str) -> Result<(), String> {
    if !pins_bzl.lines().any(|line| line == "SCHEMA = 1") {
        return Err("pins.bzl is not SCHEMA = 1".to_owned());
    }
    let version = declared_version(pins_bzl)?;
    if tag != format!("v{version}") {
        return Err(format!("tag {tag} differs from DX_VERSION {version}"));
    }
    Ok(())
}

fn check_repo(repo: &str) -> Result<(), String> {
    let valid = |part: &str| {
        !part.is_empty()
            && part
                .chars()
                .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.'))
    };
    match repo.split_once('/') {
        Some((owner, name)) if valid(owner) && valid(name) => Ok(()),
        _ => Err(format!("repo {repo:?} must be OWNER/NAME")),
    }
}

fn rewrite_repo(pins_bzl: &str, repo: &str) -> Result<String, String> {
    let mut found = false;
    let mut out = String::new();
    for line in pins_bzl.split_inclusive('\n') {
        if line.starts_with("URL_TEMPLATE = ") {
            found = true;
            out.push_str(&line.replace("devhusdk/rules_dx", repo));
        } else {
            out.push_str(line);
        }
    }
    if !found {
        return Err("pins.bzl has no URL_TEMPLATE".to_owned());
    }
    Ok(out)
}

/// Checks the current pins against the attested manifests of the tag.
pub fn check<F: FnOnce() -> Result<(), String>, V: Fn(&Path, &Path) -> Result<(), String>>(
    tag: &str,
    dir: &Path,
    current: &Pinned,
    inputs: &str,
    repo: &str,
    filled: bool,
    fetch: F,
    verify: V,
) -> Result<(), String> {
    if current.pins_bzl.lines().any(|line| line == "PINS = {}") {
        if filled {
            return Err("pins.bzl has empty pins".to_owned());
        }
        return Ok(());
    }
    fetch()?;
    let expected = fill(tag, dir, &current.pins_bzl, inputs, repo, verify)?;
    if expected.pins_bzl != current.pins_bzl {
        return Err(format!(
            "pins.bzl differs from the attested {} of {tag}",
            MANIFESTS.join(" and ")
        ));
    }
    if expected.runtimes != current.runtimes {
        return Err(format!(
            "runtimes_prebuilt.json differs from the attested {RUNTIMES_MANIFEST} of {tag}"
        ));
    }
    Ok(())
}

fn declared_version(pins_bzl: &str) -> Result<String, String> {
    pins_bzl
        .lines()
        .find_map(|line| line.strip_prefix("DX_VERSION = \""))
        .and_then(|rest| rest.strip_suffix('"'))
        .map(str::to_owned)
        .ok_or_else(|| "pins.bzl has no DX_VERSION".to_owned())
}

/// One input file of the fingerprint.
pub struct Input {
    /// Bytes of the file.
    pub bytes: Vec<u8>,
    /// Path of the file.
    pub path: String,
}

/// Hashes the module file, its override and the input files.
pub fn fingerprint(
    module_bazel: &str,
    module: &str,
    platforms: &[&str],
    files: &[Input],
) -> Result<String, String> {
    let parsed = dx_module_bazel::ModuleFile::parse(module_bazel).map_err(|err| err.to_string())?;
    let version = &parsed
        .bazel_dep_version(module)
        .map_err(|err| err.to_string())?
        .value;
    let patches = parsed
        .single_version_override(module)
        .map_err(|err| err.to_string())?
        .str_list("patches");
    let mut stream: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    for patch in &patches {
        let path = label_path(patch)?;
        if !files.iter().any(|file| file.path == path) {
            return Err(format!("{patch} of the {module} override is not an input"));
        }
    }
    let declared = format!(
        "bazel_dep {module} {version}\npatches {}\nplatforms {}\n",
        patches.join(" "),
        platforms.join(" ")
    );
    stream.insert(String::new(), declared.into_bytes());
    for file in files {
        if stream
            .insert(file.path.clone(), file.bytes.clone())
            .is_some()
        {
            return Err(format!("{} is an input twice", file.path));
        }
    }
    let mut bytes = Vec::new();
    for (path, content) in &stream {
        bytes.extend_from_slice(path.as_bytes());
        bytes.extend_from_slice(format!("\0{}\0", content.len()).as_bytes());
        bytes.extend_from_slice(content);
    }
    Ok(dx_digest::sha256_hex(&bytes))
}

fn label_path(label: &str) -> Result<String, String> {
    let (package, name) = label
        .strip_prefix("//")
        .and_then(|rest| rest.split_once(':'))
        .ok_or_else(|| format!("{label}: expected a //package:file label"))?;
    Ok(if package.is_empty() {
        name.to_owned()
    } else {
        format!("{package}/{name}")
    })
}
