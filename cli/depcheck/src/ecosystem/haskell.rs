use alloc::collections::{BTreeMap, BTreeSet};
use dx_lockfiles::{cabal, cabal_freeze, stack};
use std::path::Path;
use std::sync::OnceLock;

use crate::{DepInfo, DepcheckError, LockVersions};

use super::{push_version, put};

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
    let package = cabal::package(&text).map_err(DepcheckError::ManifestFile)?;
    let mut deps = BTreeMap::new();
    for depend in package.depends {
        let name = depend.name;
        if name == "base" || name.eq_ignore_ascii_case(&package.name) {
            continue;
        }
        put(
            &mut deps,
            name.clone(),
            DepInfo {
                category: if depend.dev { "dev" } else { "prod" }.to_owned(),
                optional: false,
                package: String::new(),
                peer: false,
                platform: false,
                raw: name,
                sha256: String::new(),
                spec: haskell_spec(&depend.constraint),
            },
        );
    }
    Ok(deps)
}

fn haskell_spec(raw: &str) -> String {
    let range = raw.trim();
    if range.is_empty() || range.contains("||") || range.contains('{') {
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
pub fn parse_haskell_lock(path: &Path) -> Result<LockVersions, DepcheckError> {
    let text = dx_conflict::read_to_string(path).map_err(DepcheckError::LockIo)?;
    let mut pkgs = LockVersions::new();
    if path.file_name().is_some_and(|name| name == stack::LOCK) {
        let lock = stack::lock(&text).map_err(DepcheckError::LockFile)?;
        for package in lock.packages {
            push_version(&mut pkgs, package.name, package.version);
        }
    } else {
        for pin in cabal_freeze::pins(&text).map_err(DepcheckError::LockFile)? {
            push_version(&mut pkgs, pin.name, pin.version);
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
