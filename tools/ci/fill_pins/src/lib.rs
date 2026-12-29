extern crate alloc;

use alloc::collections::BTreeMap;
use core::fmt::Write as _;
use std::path::Path;

pub const MANIFEST: &str = "dx-sha256sums.txt";
pub const GAZELLE_MANIFEST: &str = "dx-gazelle-sha256sums.txt";
pub const JAR_MANIFEST: &str = "dx-jar-sha256sums.txt";
pub const HASKELL_MANIFEST: &str = "dx-haskell-sha256sums.txt";
pub const TOOL_MANIFEST: &str = "dx-tool-sha256sums.txt";
pub const BUNDLE: &str = "dx-sha256sums.txt.sigstore.json";

pub const MANIFESTS: [&str; 5] = [
    MANIFEST,
    GAZELLE_MANIFEST,
    JAR_MANIFEST,
    HASKELL_MANIFEST,
    TOOL_MANIFEST,
];

pub const REGISTRY: &str = include_str!(env!("DX_PREBUILT_REGISTRY"));

const TOOL_COMPANIONS: [&str; 3] = ["-LICENSE", "-source.crate", "-source.tar.gz"];

const RELEASE_ASSETS: &str = include_str!(env!("DX_RELEASE_ASSETS"));

const COMPANION_SUFFIXES: [&str; 3] = [".tar.gz", ".zip", "-pdb.zip"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub asset: String,
    pub key: String,
    pub tool: String,
}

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

pub fn fill<V: Fn(&Path, &Path) -> Result<(), String>>(
    tag: &str,
    dir: &Path,
    pins_bzl: &str,
    repo: &str,
    platforms: Option<&[String]>,
    verify: V,
) -> Result<String, String> {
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
    fill_from_manifests(tag, &texts, pins_bzl, repo, platforms)
}

pub fn read(path: &Path) -> Result<String, String> {
    std::fs::read_to_string(path).map_err(|err| format!("read {}: {err}", path.display()))
}

pub fn fill_from_manifests(
    tag: &str,
    manifests: &[(String, String)],
    pins_bzl: &str,
    repo: &str,
    platforms: Option<&[String]>,
) -> Result<String, String> {
    check_tag(tag, pins_bzl)?;
    check_repo(repo)?;
    let tools = parse_registry(REGISTRY)?;
    let hashes = manifest_hashes(&tools, manifests)?;
    let hash_of = |entry: &Entry| {
        hashes
            .get(entry.asset.as_str())
            .copied()
            .ok_or_else(|| format!("{} has no line in the manifests", entry.asset))
    };
    let mut pins: BTreeMap<&str, BTreeMap<&str, &str>> = BTreeMap::new();
    let released = |entry: &&Entry| {
        entry.key == "any" || platforms.is_none_or(|listed| listed.contains(&entry.key))
    };
    for entry in tools.iter().filter(released) {
        let _unused = pins
            .entry(entry.tool.as_str())
            .or_default()
            .insert(entry.key.as_str(), hash_of(entry)?);
    }
    replace_pins(&rewrite_repo(pins_bzl, repo)?, &render_pins(&pins))
}

fn manifest_hashes<'a>(
    tools: &'a [Entry],
    manifests: &'a [(String, String)],
) -> Result<BTreeMap<&'a str, &'a str>, String> {
    let known: BTreeMap<&str, &Entry> = tools
        .iter()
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

fn companion_of(asset: &str, known: &BTreeMap<&str, &Entry>) -> bool {
    if RELEASE_ASSETS
        .lines()
        .any(|line| line.split(' ').nth(3) == Some(asset))
    {
        return true;
    }
    if let Some(tool) = TOOL_COMPANIONS
        .iter()
        .find_map(|suffix| asset.strip_suffix(suffix))
    {
        return known.contains_key(tool)
            || known.iter().any(|(candidate, entry)| {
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

#[derive(Debug, Clone, Copy)]
pub struct Check<'a> {
    pub tag: &'a str,
    pub dir: &'a Path,
    pub current: &'a str,
    pub repo: &'a str,
    pub platforms: Option<&'a [String]>,
}

pub fn check<F: FnOnce() -> Result<(), String>, V: Fn(&Path, &Path) -> Result<(), String>>(
    check: Check<'_>,
    fetch: F,
    verify: V,
) -> Result<(), String> {
    let Check {
        tag,
        dir,
        current,
        repo,
        platforms,
    } = check;
    if current.lines().any(|line| line == "PINS = {}") {
        return Err("pins.bzl has empty pins".to_owned());
    }
    fetch()?;
    if fill(tag, dir, current, repo, platforms, verify)? != current {
        return Err(format!(
            "pins.bzl differs from the attested {} of {tag}",
            MANIFESTS.join(" and ")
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
