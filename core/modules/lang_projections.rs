extern crate alloc;

#[path = "lang_projections/aspects.rs"]
mod aspects;
#[cfg(test)]
#[path = "lang_projections/committed_toolchains_tests.rs"]
mod committed_toolchains_tests;
#[path = "lang_projections/manifests.rs"]
mod manifests;
#[path = "lang_projections/platforms.rs"]
mod platforms;
#[path = "lang_projections/quality.rs"]
mod quality;
#[path = "lang_projections/registries.rs"]
mod registries;
#[cfg(test)]
#[path = "lang_projections/tests.rs"]
mod tests;
#[path = "lang_projections/toolchains.rs"]
mod toolchains;
#[cfg(test)]
#[path = "lang_projections/toolchains_tests.rs"]
mod toolchains_tests;

use crate::aspects::all_languages_bzl;
use crate::manifests::{read_languages, read_manifest, read_text};
use crate::platforms::{platform_keys_bzl, platforms_bzl, platforms_rs};
use crate::quality::{conformance_quality_bzl, quality_members_bzl};
use crate::registries::{
    ecosystems_languages_json, families_languages_json, lock_registry_bzl, lock_registry_entries,
    lock_registry_json, typos_config_toml,
};
use crate::toolchains::toolchains_build;
use alloc::collections::BTreeMap;
use serde_json::Value;
use std::env;
use std::ffi::OsString;
use std::fs;
use std::io::{self, Write as _};
use std::path::PathBuf;
use std::process::ExitCode;

const KINDS: [&str; 17] = [
    "all_languages.bzl",
    "all_languages_src",
    "conformance_quality.bzl",
    "core_aspects",
    "ecosystems_languages.json",
    "families_languages.json",
    "languages_json",
    "lock_files_json",
    "lock_registry.bzl",
    "lock_registry.json",
    "quality_members.bzl",
    "platform_keys.bzl",
    "platforms.bzl",
    "platforms.rs",
    "platforms_json",
    "typos_config.toml",
    "typos_config_src",
];

const TOOLCHAINS_PREFIX: &str = "toolchains/";

fn parse(args: &[OsString]) -> Result<BTreeMap<&str, PathBuf>, String> {
    let mut named = BTreeMap::new();
    for arg in args {
        let text = arg
            .to_str()
            .ok_or_else(|| format!("{}: not UTF-8", arg.to_string_lossy()))?;
        let (kind, path) = text
            .split_once('=')
            .and_then(|(kind, path)| {
                KINDS
                    .iter()
                    .find(|known| **known == kind)
                    .map(|known| (*known, path))
                    .or_else(|| kind.starts_with(TOOLCHAINS_PREFIX).then_some((kind, path)))
            })
            .ok_or_else(|| {
                format!(
                    "{text}: expected <kind>=<path>, kind one of {} or {TOOLCHAINS_PREFIX}<lang>",
                    KINDS.join(", ")
                )
            })?;
        if named.insert(kind, PathBuf::from(path)).is_some() {
            return Err(format!("{kind} given twice"));
        }
    }
    Ok(named)
}

fn render(
    kind: &str,
    languages: &BTreeMap<String, Value>,
    core: &Value,
    named: &BTreeMap<&str, PathBuf>,
    platforms: Option<&Value>,
) -> Result<String, String> {
    match kind {
        "all_languages.bzl" => {
            let src = named
                .get("all_languages_src")
                .ok_or("all_languages.bzl needs all_languages_src=<path>")?;
            let current = read_text(src)?;
            all_languages_bzl(languages, core, &current)
        }
        "conformance_quality.bzl" => conformance_quality_bzl(languages),
        "ecosystems_languages.json" => ecosystems_languages_json(languages),
        "families_languages.json" => families_languages_json(languages, core),
        "lock_registry.bzl" => lock_registry_bzl(&lock_registry_entries(languages)?),
        "lock_registry.json" => lock_registry_json(&lock_registry_entries(languages)?),
        "quality_members.bzl" => quality_members_bzl(languages, core),
        "typos_config.toml" => {
            let src = named
                .get("typos_config_src")
                .ok_or("typos_config.toml needs typos_config_src=<path>")?;
            let lock_files = named
                .get("lock_files_json")
                .ok_or("typos_config.toml needs lock_files_json=<lock_files.json>")?;
            typos_config_toml(&read_manifest(lock_files)?, &read_text(src)?)
        }
        "platform_keys.bzl" | "platforms.bzl" | "platforms.rs" => {
            let table =
                platforms.ok_or("platforms outputs need platforms_json=<platforms.json>")?;
            match kind {
                "platform_keys.bzl" => platform_keys_bzl(table),
                "platforms.bzl" => platforms_bzl(table),
                _ => platforms_rs(table),
            }
        }
        _ => {
            let Some(lang) = kind.strip_prefix(TOOLCHAINS_PREFIX) else {
                return Err(format!("{kind}: not an output"));
            };
            let manifest = languages
                .get(lang)
                .ok_or_else(|| format!("{kind}: no lang.json for {lang}"))?;
            let table =
                platforms.ok_or("toolchains outputs need platforms_json=<platforms.json>")?;
            toolchains_build(lang, manifest, table)
        }
    }
}

fn run(args: &[OsString]) -> Result<(), String> {
    let named = parse(args)?;
    if named.is_empty() {
        return Err("usage: lang_projections <kind>=<path>...".to_owned());
    }
    let languages = read_languages(
        named
            .get("languages_json")
            .ok_or("needs languages_json=<languages.json>")?,
    )?;
    let core = read_manifest(
        named
            .get("core_aspects")
            .ok_or("needs core_aspects=<core_aspects.json>")?,
    )?;
    let platforms = named
        .get("platforms_json")
        .map(|path| read_manifest(path))
        .transpose()?;
    for (kind, path) in &named {
        if matches!(
            *kind,
            "all_languages_src"
                | "core_aspects"
                | "languages_json"
                | "lock_files_json"
                | "platforms_json"
                | "typos_config_src"
        ) {
            continue;
        }
        let text = render(kind, &languages, &core, &named, platforms.as_ref())?;
        fs::write(path, text).map_err(|error| format!("{}: {error}", path.display()))?;
    }
    Ok(())
}

fn main() -> ExitCode {
    let args: Vec<OsString> = env::args_os().skip(1).collect();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            let _written = writeln!(io::stderr(), "lang_projections: {error}");
            ExitCode::FAILURE
        }
    }
}
