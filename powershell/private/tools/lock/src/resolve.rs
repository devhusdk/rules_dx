//! Resolves PowerShell Gallery modules for the lock file.
#![deny(clippy::indexing_slicing, clippy::string_slice)]

extern crate alloc;

use alloc::collections::BTreeMap;
use dx_lock::{Archive, Error, Lock, Package, Resolution, Resolver, Scratch, Spec};
use std::fs;

const SOURCE: &str = "https://www.powershellgallery.com/api/v2";

/// Resolver for `PowerShell` Gallery modules.
#[derive(Clone, Copy, Debug, Default)]
#[non_exhaustive]
pub struct Powershell;

impl Powershell {
    /// Returns the resolver.
    #[inline]
    #[must_use]
    pub const fn new() -> Self {
        Self
    }

    /// Builds the lock spec from the registry entry.
    #[inline]
    #[must_use]
    pub fn spec(hub: &dx_families::Hub) -> Spec {
        Spec {
            ecosystem: hub.ecosystem.clone(),
            manifest: vec![hub.manifest.clone()],
            state: hub.state.iter().cloned().collect(),
        }
    }
}

impl Resolver for Powershell {
    #[inline]
    fn resolve(&self, scratch: &Scratch, _old: Option<&Lock>) -> Result<Resolution, Error> {
        let manifest = dx_families::hub("powershell")
            .map(|hub| hub.manifest.clone())
            .ok_or_else(|| Error::new("powershell has no registry entry"))?;
        let text = fs::read_to_string(scratch.set().join(&manifest))
            .map_err(|error| Error::new(format!("{manifest}: {error}")))?;
        let entries = parse_requirements(&text)
            .map_err(|error| Error::new(format!("{manifest}: {error}")))?;
        let packages = entries
            .into_iter()
            .map(|(name, version)| Package {
                archives: vec![Archive {
                    kind: "zip".to_owned(),
                    urls: vec![format!("{SOURCE}/package/{name}/{version}")],
                    ..Archive::default()
                }],
                name: name.clone(),
                provides: vec![name],
                version,
                ..Package::default()
            })
            .collect();
        Ok(Resolution {
            groups: BTreeMap::new(),
            packages,
        })
    }

    #[inline]
    fn sources(&self) -> Vec<String> {
        Vec::new()
    }
}

/// Parses the module requirements file into name and version pairs.
///
/// # Errors
/// Fails when a line is not an entry, a module is listed twice, or the file lists no module.
#[inline]
pub fn parse_requirements(text: &str) -> Result<Vec<(String, String)>, Error> {
    let mut entries: Vec<(String, String)> = Vec::new();
    for raw in text.lines() {
        let line = raw.split('#').next().unwrap_or_default().trim();
        if line.is_empty() || line == "@{" || line == "}" {
            continue;
        }
        let entry = line.split_once('=').and_then(|(name, spec)| {
            let spec_text = spec.trim();
            let quote = spec_text
                .chars()
                .next()
                .filter(|ch| matches!(ch, '\'' | '"'))?;
            let version = spec_text.strip_prefix(quote)?.strip_suffix(quote)?;
            Some((name.trim().trim_matches(['\'', '"']), version))
        });
        let Some((name, version)) = entry else {
            return Err(Error::new(format!(
                "{line:?} is not a Name = 'version' entry"
            )));
        };
        let valid = !name.is_empty()
            && name
                .chars()
                .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '_' | '.' | '-'));
        if !valid || version.is_empty() {
            return Err(Error::new(format!(
                "{line:?} is not a Name = 'version' entry"
            )));
        }
        if entries.iter().any(|entry_pair| entry_pair.0 == name) {
            return Err(Error::new(format!("{name} is listed twice")));
        }
        entries.push((name.to_owned(), version.to_owned()));
    }
    if entries.is_empty() {
        return Err(Error::new("no module is listed"));
    }
    Ok(entries)
}

/// Runs the lock command with the given arguments and returns the exit code.
#[inline]
#[must_use]
pub fn run_process(args: &[String]) -> i32 {
    let Some(hub) = dx_families::hub("powershell") else {
        return dx_lock::missing_hub("powershell");
    };
    let spec = Powershell::spec(hub);
    dx_lock::run_process(&spec, &Powershell::new(), args)
}
