extern crate alloc;

mod metadata;
mod restore;

use alloc::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{self, Cursor};
use std::path::{Path, PathBuf};

use base64::Engine as _;
use base64::engine::general_purpose;
use dx_lock::{Archive, Error, Lock, Package, Resolution, Resolver, Scratch, Spec};
use dx_lockfiles::packages_props;
use restore::{Folder, Project};
pub use restore::{dotnet, run_dotnet};
use serde_json::Value;

pub const SOURCE: &str = "https://api.nuget.org/v3/index.json";

const FLAT: &str = "https://api.nuget.org/v3-flatcontainer";

const LIMITS: dx_archive::Limits = dx_archive::Limits {
    max_entries: 1 << 16,
    max_entry_bytes: 512 << 20,
    max_total_bytes: 2 << 30,
};

#[derive(Debug)]
pub struct Nuget {
    dotnet: PathBuf,
    framework: PathBuf,
    manifest: String,
    source: String,
}

impl Nuget {
    #[must_use]
    #[inline]
    pub fn new(spec: &Spec, dotnet: PathBuf, framework: PathBuf, source: &str) -> Self {
        Self {
            dotnet,
            framework,
            manifest: spec.manifest.first().cloned().unwrap_or_default(),
            source: source.to_owned(),
        }
    }
}

impl Resolver for Nuget {
    #[inline]
    fn resolve(
        &self,
        scratch: &Scratch,
        _old: Option<&Lock>,
        _known: Option<&Lock>,
    ) -> Result<Resolution, Error> {
        let mut props =
            read(&scratch.set().join(&self.manifest), &self.manifest).and_then(|text| {
                packages_props::parse(&text)
                    .map_err(|error| Error::new(format!("{}: {error}", self.manifest)))
            })?;
        if props.packages.is_empty() {
            return Ok(Resolution::default());
        }
        if props.frameworks.is_empty() {
            let framework = read(&self.framework, "the default target framework")?;
            props.frameworks.push(framework.trim().to_owned());
        }
        let project = Project::new(scratch, &self.dotnet, &self.source, &props)?;
        let packages = project
            .packages()?
            .into_iter()
            .map(|(id, (version, deps))| {
                let folder = project.folder(&id, &version);
                package(&folder, version, deps)
            })
            .collect::<Result<Vec<_>, Error>>()?;
        Ok(Resolution { packages })
    }

    #[inline]
    fn toolchain_inputs(&self) -> Vec<PathBuf> {
        vec![self.framework.clone()]
    }
}

fn read(path: &Path, shown: &str) -> Result<String, Error> {
    fs::read_to_string(path).map_err(|error| Error::new(format!("{shown}: {error}")))
}

fn package(folder: &Folder, version: String, deps: Vec<String>) -> Result<Package, Error> {
    let archive = folder.archive();
    let bytes = fs::read(&archive)
        .map_err(|error| Error::new(format!("{}: {error}", archive.display())))?;
    let name = folder.nuspec()?.id;
    let provides = import_names(&bytes).map_err(|error| Error::new(format!("{name}: {error}")))?;
    Ok(Package {
        archives: vec![Archive {
            kind: "zip".to_owned(),
            sha256: dx_digest::sha256_hex(&bytes),
            urls: vec![archive_url(&name, &version)],
            ..Archive::default()
        }],
        deps,
        extra: BTreeMap::from([("nuget_sha512".to_owned(), Value::String(sha512(&bytes)))]),
        name,
        provides,
        version,
        ..Package::default()
    })
}

fn archive_url(name: &str, version: &str) -> String {
    let id = name.to_ascii_lowercase();
    let lower = version.to_ascii_lowercase();
    format!("{FLAT}/{id}/{lower}/{id}.{lower}.nupkg")
}

#[inline]
pub fn import_names(bytes: &[u8]) -> Result<Vec<String>, Error> {
    let mut names = BTreeSet::new();
    dx_archive::visit(
        Cursor::new(bytes),
        dx_archive::Format::Zip,
        LIMITS,
        |name, kind, body| {
            let Some(stem) = assembly(name).filter(|_| kind == dx_archive::EntryKind::File) else {
                return Ok(());
            };
            let mut content = Vec::new();
            let _size = body.read_to_end(&mut content)?;
            names.extend(metadata::public_namespaces(&content).ok_or_else(|| {
                io::Error::other(format!("{name} is not an assembly .NET can read"))
            })?);
            let _new = names.insert(stem.to_owned());
            Ok(())
        },
    )
    .map_err(|error| Error::new(error.to_string()))?;
    Ok(names.into_iter().collect())
}

fn assembly(path: &str) -> Option<&str> {
    let (_, file) = path.strip_prefix("lib/")?.rsplit_once('/')?;
    let (stem, extension) = file.rsplit_once('.')?;
    extension.eq_ignore_ascii_case("dll").then_some(stem)
}

fn sha512(bytes: &[u8]) -> String {
    format!(
        "sha512-{}",
        general_purpose::STANDARD.encode(dx_digest::sha512(bytes))
    )
}

#[inline]
#[must_use]
pub fn run_process(args: &[String]) -> i32 {
    dx_lock::with_tools(
        "csharp_lock",
        ["--dotnet", "--target-framework"],
        args,
        |[dotnet, framework], rest| {
            dx_lock::run_hub("nuget", Spec::from, rest, |_, spec, _http| {
                Box::new(Nuget::new(spec, dotnet, framework, SOURCE))
            })
        },
    )
}
