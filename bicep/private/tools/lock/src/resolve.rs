//! Resolves the Bicep registry modules a hub's `.bicep` files reference.
#![deny(clippy::indexing_slicing, clippy::string_slice)]

extern crate alloc;

use alloc::collections::BTreeMap;
use core::fmt;
use std::fs;
use std::io::{self, Write as _};

use dx_lock::{Archive, Error, HttpFetch, Lock, Package, Resolution, Resolver, Scratch, Spec};
use serde_json::Value;

const MANIFEST: &str = "application/vnd.oci.image.manifest.v1+json";

const LAYER: &str = "application/vnd.ms.bicep.module.layer.v1+json";

const PUBLIC: &str = "mcr.microsoft.com/bicep";

/// A registry that serves OCI manifests.
pub trait Registry {
    /// Downloads the manifest at `url`.
    ///
    /// # Errors
    /// Fails when the download does.
    fn manifest(&self, url: &str) -> Result<Vec<u8>, Error>;
}

struct Site(HttpFetch);

impl Site {
    fn new() -> Self {
        Self(HttpFetch::new())
    }
}

impl Default for Site {
    fn default() -> Self {
        Self::new()
    }
}

impl Registry for Site {
    fn manifest(&self, url: &str) -> Result<Vec<u8>, Error> {
        self.0.accepting(url, MANIFEST)
    }
}

/// A `br:` module reference: a repository and a tag.
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
#[non_exhaustive]
pub struct Reference {
    /// The repository, host first.
    pub name: String,
    /// The tag.
    pub tag: String,
}

impl Reference {
    fn blob_url(&self, digest: &str) -> String {
        let (host, path) = self.registry();
        format!("https://{host}/v2/{path}/blobs/{digest}")
    }

    fn manifest_url(&self, reference: &str) -> String {
        let (host, path) = self.registry();
        format!("https://{host}/v2/{path}/manifests/{reference}")
    }

    fn parse(text: &str) -> Result<Self, Error> {
        let rest = match (text.strip_prefix("br:"), text.strip_prefix("br/public:")) {
            (Some(rest), _) => rest.to_owned(),
            (_, Some(rest)) => format!("{PUBLIC}/{rest}"),
            _ => return Err(Error::new(format!("{text:?} is not a br: reference"))),
        };
        let Some((name, tag)) = rest.rsplit_once(':') else {
            return Err(Error::new(format!("{text} has no :<tag>")));
        };
        let Some((host, path)) = name.split_once('/') else {
            return Err(Error::new(format!("{text} has no repository path")));
        };
        let segment = |part: &str| {
            !part.is_empty()
                && part != "."
                && part != ".."
                && part.chars().all(|symbol| {
                    symbol.is_ascii_alphanumeric() || matches!(symbol, '.' | '-' | '_')
                })
        };
        if !segment(host) || !path.split('/').all(segment) {
            return Err(Error::new(format!(
                "{text}: host and path take letters, digits, '.', '-' and '_' only"
            )));
        }
        if tag.is_empty()
            || !tag
                .chars()
                .all(|symbol| symbol.is_ascii_alphanumeric() || matches!(symbol, '.' | '-' | '_'))
        {
            return Err(Error::new(format!("{text} has no valid tag")));
        }
        Ok(Self {
            name: format!("{}/{path}", host.to_ascii_lowercase()),
            tag: tag.to_owned(),
        })
    }

    fn registry(&self) -> (&str, &str) {
        self.name.split_once('/').unwrap_or((&self.name, ""))
    }
}

/// The resolver of Bicep registry modules.
pub struct Bicep<'registry> {
    registry: &'registry dyn Registry,
}

impl fmt::Debug for Bicep<'_> {
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Bicep").finish_non_exhaustive()
    }
}

impl<'registry> Bicep<'registry> {
    /// A resolver that reads manifests from `registry`.
    #[inline]
    #[must_use]
    pub fn new(registry: &'registry dyn Registry) -> Self {
        Self { registry }
    }

    fn package(&self, reference: &Reference) -> Result<Package, Error> {
        let name = &reference.name;
        let manifest = self
            .registry
            .manifest(&reference.manifest_url(&reference.tag))
            .map_err(|error| Error::new(format!("{name}:{}: {error}", reference.tag)))?;
        let digest = dx_digest::sha256_hex(&manifest);
        let layer = module_layer(name, &manifest)?;
        Ok(Package {
            archives: vec![Archive {
                urls: vec![reference.blob_url(&format!("sha256:{layer}"))],
                sha256: layer,
                ..Archive::default()
            }],
            extra: BTreeMap::from([(
                "bicep_manifest".to_owned(),
                serde_json::json!({
                    "sha256": digest,
                    "urls": [reference.manifest_url(&format!("sha256:{digest}"))],
                }),
            )]),
            provides: vec![format!("br:{name}:{}", reference.tag)],
            name: name.clone(),
            version: reference.tag.clone(),
            ..Package::default()
        })
    }

    /// The lock spec of a hub.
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

impl Resolver for Bicep<'_> {
    #[inline]
    fn resolve(&self, scratch: &Scratch, old: Option<&Lock>) -> Result<Resolution, Error> {
        let mut packages = Vec::new();
        for reference in read_references(scratch)? {
            let kept = old.and_then(|lock| {
                lock.packages.iter().find(|package| {
                    (package.name.as_str(), package.version.as_str())
                        == (reference.name.as_str(), reference.tag.as_str())
                })
            });
            packages.push(match kept {
                Some(package) => package.clone(),
                None => self.package(&reference)?,
            });
        }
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

fn strings(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut chars = text.chars().peekable();
    while let Some(current) = chars.next() {
        match current {
            '/' if chars.peek() == Some(&'/') => {
                for next in chars.by_ref() {
                    if next == '\n' {
                        break;
                    }
                }
            }
            '/' if chars.peek() == Some(&'*') => {
                let _skipped = chars.next();
                let mut star = false;
                for next in chars.by_ref() {
                    if star && next == '/' {
                        break;
                    }
                    star = next == '*';
                }
            }
            '\'' => {
                let mut value = String::new();
                while let Some(next) = chars.next() {
                    match next {
                        '\\' => value.extend(chars.next()),
                        '\'' => break,
                        other => value.push(other),
                    }
                }
                out.push(value);
            }
            _ => {}
        }
    }
    out
}

/// Reads the references out of Bicep source.
///
/// # Errors
/// Fails on a `br:` or `br/public:` string that is not a valid reference.
#[inline]
pub fn references(text: &str) -> Result<Vec<Reference>, Error> {
    strings(text)
        .iter()
        .filter(|value| value.starts_with("br:") || value.starts_with("br/public:"))
        .map(|value| Reference::parse(value))
        .collect()
}

fn hex(digest: &str) -> Option<&str> {
    digest
        .strip_prefix("sha256:")
        .filter(|hex| dx_lock::is_sha256(hex))
}

/// # Errors
/// Fails when the manifest is not an OCI manifest with exactly one Bicep module layer.
fn module_layer(name: &str, manifest: &[u8]) -> Result<String, Error> {
    let value: Value = serde_json::from_slice(manifest)
        .map_err(|error| Error::new(format!("{name}: manifest is not JSON: {error}")))?;
    let layers: Vec<&Value> = value
        .get("layers")
        .and_then(Value::as_array)
        .ok_or_else(|| Error::new(format!("{name}: manifest has no layers")))?
        .iter()
        .filter(|layer| layer.get("mediaType").and_then(Value::as_str) == Some(LAYER))
        .collect();
    let &[layer] = layers.as_slice() else {
        return Err(Error::new(format!(
            "{name}: manifest has {} layers of type {LAYER}, expected 1",
            layers.len()
        )));
    };
    layer
        .get("digest")
        .and_then(Value::as_str)
        .and_then(hex)
        .map(str::to_owned)
        .ok_or_else(|| Error::new(format!("{name}: layer {LAYER} has no sha256 digest")))
}

fn read_references(scratch: &Scratch) -> Result<Vec<Reference>, Error> {
    let entries = fs::read_dir(scratch.set())
        .map_err(|error| Error::new(format!("{}: {error}", scratch.set().display())))?;
    let mut files: Vec<_> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| {
            path.extension()
                .is_some_and(|extension| extension == "bicep")
        })
        .collect();
    files.sort();
    let mut tags: BTreeMap<String, String> = BTreeMap::new();
    for file in files {
        let shown = file
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        let text =
            fs::read_to_string(&file).map_err(|error| Error::new(format!("{shown}: {error}")))?;
        for reference in
            references(&text).map_err(|error| Error::new(format!("{shown}: {error}")))?
        {
            match tags.get(&reference.name) {
                Some(tag) if *tag != reference.tag => {
                    return Err(Error::new(format!(
                        "{shown}: {} is referenced with the tags {tag} and {}",
                        reference.name, reference.tag
                    )));
                }
                _ => {
                    let _previous = tags.insert(reference.name, reference.tag);
                }
            }
        }
    }
    Ok(tags
        .into_iter()
        .map(|(name, tag)| Reference { name, tag })
        .collect())
}

/// Runs the lock command with `args` and returns its exit code.
#[inline]
#[must_use]
pub fn run_process(args: &[String]) -> i32 {
    let Some(hub) = dx_families::hub("bicep") else {
        let _written = writeln!(io::stderr(), "bicep has no registry entry");
        return 2;
    };
    let spec = Bicep::spec(hub);
    dx_lock::run_process(&spec, &Bicep::new(&Site::new()), args)
}
