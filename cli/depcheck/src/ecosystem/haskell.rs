use alloc::collections::{BTreeMap, BTreeSet};
use core::mem;
use regex::Regex;
use std::path::Path;
use std::sync::OnceLock;

use crate::{DepInfo, DepcheckError};

use super::put;

const PINS: &str = include_str!("../../../../haskell/pins.json");

pub(crate) fn ships_with_ghc(name: &str) -> bool {
    static PACKAGES: OnceLock<BTreeSet<String>> = OnceLock::new();
    PACKAGES.get_or_init(boot_packages).contains(name)
}

fn boot_packages() -> BTreeSet<String> {
    serde_json::from_str::<serde_json::Value>(PINS)
        .ok()
        .and_then(|pins| {
            Some(
                pins.get("boot_packages")?
                    .as_object()?
                    .values()
                    .filter_map(serde_json::Value::as_object)
                    .flat_map(serde_json::Map::keys)
                    .cloned()
                    .collect(),
            )
        })
        .unwrap_or_default()
}

#[inline]
pub fn parse_haskell_manifest(path: &Path) -> Result<BTreeMap<String, DepInfo>, DepcheckError> {
    let text = dx_conflict::read_to_string(path).map_err(DepcheckError::ManifestIo)?;
    let mut package = String::new();
    let mut category = "prod";
    let mut in_depends = false;
    let mut field_indent = 0usize;
    let mut body = String::new();
    let mut entries: Vec<(String, &'static str)> = Vec::new();
    let mut flush = |pending: &mut String, section: &'static str| {
        if !pending.is_empty() {
            entries.push((mem::take(pending), section));
        }
    };
    for rawline in text.lines() {
        let line = rawline.split("--").next().unwrap_or("");
        let item = line.trim();
        if item.is_empty() {
            continue;
        }
        let indent = line.len().saturating_sub(line.trim_start().len());
        if in_depends && indent > field_indent {
            body.push(' ');
            body.push_str(item);
            continue;
        }
        if in_depends {
            flush(&mut body, category);
            in_depends = false;
        }
        let lower = item.to_lowercase();
        if indent == 0 {
            if let Some(name) = lower.strip_prefix("name:") {
                name.trim().clone_into(&mut package);
            } else if lower.starts_with("test-suite") || lower.starts_with("benchmark") {
                category = "dev";
            } else {
                category = "prod";
            }
        }
        if let Some(rest) = lower.strip_prefix("build-depends:") {
            in_depends = true;
            field_indent = indent;
            item.get(item.len().saturating_sub(rest.len())..)
                .unwrap_or(rest)
                .clone_into(&mut body);
        }
    }
    flush(&mut body, category);
    let mut deps = BTreeMap::new();
    for (block, section) in entries {
        for piece in block.split(',') {
            let entry = piece.trim();
            let name_end = entry
                .find(|ch: char| !(ch.is_ascii_alphanumeric() || ch == '-'))
                .unwrap_or(entry.len());
            let (name, spec) = entry.split_at_checked(name_end).unwrap_or((entry, ""));
            if name.is_empty() || name == "base" || name.eq_ignore_ascii_case(&package) {
                continue;
            }
            put(
                &mut deps,
                name.to_owned(),
                DepInfo {
                    category: section.to_owned(),
                    optional: false,
                    package: String::new(),
                    peer: false,
                    platform: false,
                    raw: name.to_owned(),
                    sha256: String::new(),
                    spec: haskell_spec(spec),
                },
            );
        }
    }
    Ok(deps)
}

fn haskell_spec(raw: &str) -> String {
    let range = raw.trim();
    if range.is_empty() || range.contains("||") {
        return "*".to_owned();
    }
    let parts: Vec<String> = range
        .split("&&")
        .map(|clause| {
            let part = clause.trim().replace(' ', "");
            let converted = part
                .strip_prefix("^>=")
                .map(|rest| format!("~{rest}"))
                .or_else(|| {
                    part.strip_prefix("==").map(|rest| {
                        rest.strip_suffix(".*")
                            .map_or_else(|| format!("=={rest}"), |prefix| format!("~{prefix}"))
                    })
                });
            converted.unwrap_or(part)
        })
        .collect();
    parts.join(", ")
}

#[inline]
pub fn parse_haskell_lock(path: &Path) -> Result<BTreeMap<String, String>, DepcheckError> {
    let text = dx_conflict::read_to_string(path).map_err(DepcheckError::LockIo)?;
    let freeze =
        Regex::new(r"(?:^|[\s,])(?:any\.|\w+:)?([A-Za-z0-9][A-Za-z0-9-]*)\s*==\s*([0-9][0-9.]*)")
            .map_err(DepcheckError::LockRegex)?;
    let stack = Regex::new(r"hackage:\s*([A-Za-z0-9][A-Za-z0-9-]*)-([0-9][0-9.]*)(?:@|\s|$)")
        .map_err(DepcheckError::LockRegex)?;
    let mut pkgs = BTreeMap::new();
    for line in text.lines() {
        if line.trim_start().starts_with("--") {
            continue;
        }
        if let Some(caps) = stack.captures(line) {
            let _previous = pkgs.insert(caps[1].to_owned(), caps[2].to_owned());
        } else {
            for caps in freeze.captures_iter(line) {
                let _previous = pkgs.insert(caps[1].to_owned(), caps[2].to_owned());
            }
        }
    }
    Ok(pkgs)
}

#[inline]
pub(crate) fn module_prefixes(package: &str) -> Vec<String> {
    let known: &[&str] = match package {
        "containers" => &[
            "Data.Map",
            "Data.Set",
            "Data.IntMap",
            "Data.IntSet",
            "Data.Sequence",
            "Data.Tree",
            "Data.Graph",
            "Data.Containers",
        ],
        "mtl" => &[
            "Control.Monad.State",
            "Control.Monad.Reader",
            "Control.Monad.Writer",
            "Control.Monad.Except",
            "Control.Monad.RWS",
            "Control.Monad.Error",
            "Control.Monad.Cont",
            "Control.Monad.Identity",
            "Control.Monad.Accum",
            "Control.Monad.Select",
        ],
        "transformers" => &[
            "Control.Monad.Trans",
            "Control.Applicative.Backwards",
            "Data.Functor.Reverse",
        ],
        "bytestring" => &["Data.ByteString"],
        "text" => &["Data.Text"],
        "unordered-containers" => &["Data.HashMap", "Data.HashSet"],
        "hashable" => &["Data.Hashable"],
        "time" => &["Data.Time"],
        "directory" => &["System.Directory"],
        "filepath" => &["System.FilePath"],
        "process" => &["System.Process"],
        "unix" => &["System.Posix"],
        "random" => &["System.Random"],
        "array" => &["Data.Array"],
        "stm" => &["Control.Concurrent.STM", "Control.Monad.STM"],
        "deepseq" => &["Control.DeepSeq"],
        "async" => &["Control.Concurrent.Async"],
        "aeson" => &["Data.Aeson"],
        "QuickCheck" => &["Test.QuickCheck"],
        "HUnit" => &["Test.HUnit"],
        "hspec" => &["Test.Hspec"],
        "tasty" => &["Test.Tasty"],
        "tasty-hunit" => &["Test.Tasty.HUnit"],
        "tasty-quickcheck" => &["Test.Tasty.QuickCheck"],
        "optparse-applicative" => &["Options.Applicative"],
        "megaparsec" => &["Text.Megaparsec"],
        "parsec" => &["Text.Parsec"],
        "lens" => &["Control.Lens"],
        "http-client" => &["Network.HTTP.Client"],
        "wai" => &["Network.Wai"],
        "warp" => &["Network.Wai.Handler.Warp"],
        "network" => &["Network.Socket"],
        "vector" => &["Data.Vector"],
        "scientific" => &["Data.Scientific"],
        _ => &[],
    };
    if !known.is_empty() {
        return known.iter().map(|module| (*module).to_owned()).collect();
    }
    let camel: String = package
        .split('-')
        .map(|part| {
            let mut chars = part.chars();
            chars
                .next()
                .map(|first| first.to_uppercase().chain(chars).collect::<String>())
                .unwrap_or_default()
        })
        .collect();
    vec![camel]
}
