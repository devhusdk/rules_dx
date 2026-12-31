use alloc::collections::{BTreeMap, BTreeSet};
use core::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use dx_lock::{Error, RESOLVER_TIMEOUT, Scratch};
use dx_lockfiles::packages_props::{FILE, Props, normal_version};
use dx_version_order::NugetVersion;
use quick_xml::events::Event;
use quick_xml::{Reader, XmlVersion};
use serde::Deserialize;

const CONFIG: &str = "nuget.config";

const PACKAGES: &str = "packages";

const PROJECT: &str = "packages.csproj";

const ROUNDS: usize = 32;

const UNREFERENCED_TYPES: [&str; 2] = ["DotnetPlatform", "DotnetTool"];

const SETTINGS: [(&str, &str); 13] = [
    ("AutomaticallyUseReferenceAssemblyPackages", "false"),
    ("DisableImplicitFrameworkReferences", "true"),
    ("EnableWindowsTargeting", "true"),
    ("ImportDirectoryBuildProps", "false"),
    ("ImportDirectoryBuildTargets", "false"),
    ("ImportDirectoryPackagesProps", "false"),
    ("ManagePackageVersionsCentrally", "false"),
    ("NuGetAudit", "false"),
    ("RestoreFallbackFolders", ""),
    ("RestorePackagesWithLockFile", "true"),
    ("RestoreUseStaticGraphEvaluation", "false"),
    ("UseSharedCompilation", "false"),
    ("WarningsAsErrors", "NU1603"),
];

pub(crate) type Resolved = BTreeMap<String, (String, Vec<String>)>;

#[derive(Debug, Deserialize)]
struct NugetLock {
    dependencies: BTreeMap<String, BTreeMap<String, Locked>>,
}

#[derive(Debug, Deserialize)]
struct Locked {
    #[serde(default)]
    dependencies: BTreeMap<String, String>,
    resolved: String,
}

#[derive(Debug, Default, Eq, PartialEq)]
pub(crate) struct Nuspec {
    pub(crate) id: String,
    pub(crate) is_unreferenced: bool,
}

#[derive(Debug)]
pub(crate) struct Folder {
    id: String,
    path: PathBuf,
    version: String,
}

impl Folder {
    pub(crate) fn archive(&self) -> PathBuf {
        self.path
            .join(format!("{}.{}.nupkg", self.id, self.version))
    }

    pub(crate) fn nuspec(&self) -> Result<Nuspec, Error> {
        let path = self.path.join(format!("{}.nuspec", self.id));
        let failed = |error: &str| Error::new(format!("{} {}: {error}", self.id, self.version));
        let text = fs::read_to_string(path).map_err(|error| failed(&error.to_string()))?;
        nuspec(&text).map_err(|error| failed(&error))
    }
}

pub(crate) struct Project<'run> {
    dir: PathBuf,
    dotnet: &'run Path,
    packages: PathBuf,
    props: &'run Props,
    scratch: &'run Scratch,
}

impl<'run> Project<'run> {
    pub(crate) fn folder(&self, id: &str, version: &str) -> Folder {
        let lower = id.to_ascii_lowercase();
        let release = version.to_ascii_lowercase();
        Folder {
            path: self.packages.join(&lower).join(&release),
            id: lower,
            version: release,
        }
    }

    pub(crate) fn new(
        scratch: &'run Scratch,
        dotnet: &'run Path,
        source: &str,
        props: &'run Props,
    ) -> Result<Self, Error> {
        let project = Self {
            dir: scratch.tmp().join("restore"),
            dotnet,
            packages: scratch.tmp().join(PACKAGES),
            props,
            scratch,
        };
        fs::create_dir_all(&project.dir)
            .map_err(|error| Error::new(format!("{}: {error}", project.dir.display())))?;
        project.write("global.json", "{}\n")?;
        project.write(
            CONFIG,
            &format!(
                "<configuration><packageSources><clear /><add key=\"source\" value=\"{source}\" /></packageSources></configuration>\n"
            ),
        )?;
        Ok(project)
    }

    pub(crate) fn packages(&self) -> Result<Resolved, Error> {
        let mut downloads = String::new();
        for entry in &self.props.packages {
            item(
                &mut downloads,
                "PackageDownload",
                &entry.name,
                &format!("[{}]", entry.version),
            );
        }
        let _downloaded: NugetLock = self.restore(&downloads)?;
        let mut references = BTreeMap::new();
        let mut unreferenced = Resolved::new();
        for entry in &self.props.packages {
            let version = normal_version(&entry.version);
            let nuspec = self.folder(&entry.name, &version).nuspec()?;
            if nuspec.is_unreferenced {
                unreferenced.extend([(nuspec.id, (version, Vec::new()))]);
            } else {
                let range = if entry.exact {
                    format!("[{version}]")
                } else {
                    version
                };
                references.extend([(entry.name.to_ascii_lowercase(), (nuspec.id, range))]);
            }
        }
        if references.is_empty() {
            return Ok(unreferenced);
        }
        for _ in 0..ROUNDS {
            let mut items = String::new();
            for (id, version) in references.values() {
                item(&mut items, "PackageReference", id, version);
            }
            let (mut resolved, raised) = merge(self.restore(&items).map_err(one_set)?);
            if raised.is_empty() {
                resolved.append(&mut unreferenced);
                return Ok(resolved);
            }
            for (id, version) in raised {
                references.extend([(id.to_ascii_lowercase(), (id, version))]);
            }
        }
        Err(Error::new(format!(
            "the target frameworks {} still need different versions of a package after {ROUNDS} restores; name that package in {FILE}",
            self.props.frameworks.join(", "),
        )))
    }

    fn restore(&self, items: &str) -> Result<NugetLock, Error> {
        let mut settings = format!(
            "<TargetFrameworks>{}</TargetFrameworks>",
            self.props.frameworks.join(";")
        );
        for (name, value) in SETTINGS {
            let _written = write!(settings, "<{name}>{value}</{name}>");
        }
        self.write(
            PROJECT,
            &format!(
                "<Project><PropertyGroup>{settings}</PropertyGroup><Import Project=\"Sdk.props\" Sdk=\"Microsoft.NET.Sdk\" /><ItemGroup>{items}</ItemGroup><Import Project=\"Sdk.targets\" Sdk=\"Microsoft.NET.Sdk\" /></Project>\n"
            ),
        )?;
        let _output: Vec<u8> = run_dotnet(
            dotnet(self.scratch, self.dotnet)
                .current_dir(&self.dir)
                .args([
                    "restore",
                    PROJECT,
                    "--force-evaluate",
                    "--configfile",
                    CONFIG,
                ]),
        )?;
        let lock = self.dir.join("packages.lock.json");
        let failed = |error: &str| Error::new(format!("packages.lock.json: {error}"));
        let text = fs::read_to_string(&lock).map_err(|error| failed(&error.to_string()))?;
        serde_json::from_str(&text).map_err(|error| failed(&error.to_string()))
    }

    fn write(&self, name: &str, text: &str) -> Result<(), Error> {
        dx_atomic_fs::write_scratch(&self.dir.join(name), text.as_bytes())
            .map_err(|error| Error::new(format!("{name}: {error}")))
    }
}

#[inline]
#[must_use]
pub fn dotnet(scratch: &Scratch, program: &Path) -> Command {
    let mut command = scratch.command(program);
    let _set = command
        .env("DOTNET_CLI_TELEMETRY_OPTOUT", "1")
        .env("DOTNET_CLI_UI_LANGUAGE", "en")
        .env("DOTNET_GENERATE_ASPNET_CERTIFICATE", "false")
        .env("DOTNET_NOLOGO", "1")
        .env("DOTNET_SYSTEM_GLOBALIZATION_INVARIANT", "1")
        .env("MSBUILDDISABLENODEREUSE", "1")
        .env("NUGET_PACKAGES", scratch.tmp().join(PACKAGES));
    command
}

#[inline]
pub fn run_dotnet(command: &mut Command) -> Result<Vec<u8>, Error> {
    Scratch::run(command, RESOLVER_TIMEOUT)
        .map_err(|error| Error::new(problems(&error.to_string())))
}

fn item(items: &mut String, kind: &str, id: &str, version: &str) {
    let _written = write!(items, "<{kind} Include=\"{id}\" Version=\"{version}\" />");
}

#[derive(Debug)]
struct Union {
    deps: BTreeSet<String>,
    name: String,
    version: String,
}

fn merge(lock: NugetLock) -> (Resolved, BTreeMap<String, String>) {
    let mut union: BTreeMap<String, Union> = BTreeMap::new();
    let mut raised = BTreeMap::new();
    for (id, package) in lock.dependencies.into_values().flatten() {
        let found = union
            .entry(id.to_ascii_lowercase())
            .or_insert_with(|| Union {
                deps: BTreeSet::new(),
                name: id,
                version: package.resolved.clone(),
            });
        found.deps.extend(
            package
                .dependencies
                .into_keys()
                .map(|dep| dep.to_ascii_lowercase()),
        );
        if package.resolved != found.version {
            if NugetVersion::parse(&package.resolved) > NugetVersion::parse(&found.version) {
                found.version = package.resolved;
            }
            raised.extend([(found.name.clone(), found.version.clone())]);
        }
    }
    let resolved = union
        .values()
        .map(|found| {
            let deps = found
                .deps
                .iter()
                .filter_map(|dep| union.get(dep).map(|package| package.name.clone()))
                .collect();
            (found.name.clone(), (found.version.clone(), deps))
        })
        .collect();
    (resolved, raised)
}

fn one_set(error: Error) -> Error {
    let why = error.to_string();
    if why.starts_with("NU1605: ") {
        Error::new(format!(
            "{why}\ndx locks {FILE} as one set, so raise each package named above there to the version that needs it"
        ))
    } else {
        error
    }
}

fn problems(output: &str) -> String {
    let mut lines: Vec<&str> = Vec::new();
    for line in output.lines() {
        let found = if let Some((_, problem)) = line.split_once(": error ") {
            problem.rsplit_once(" [").map_or(problem, |(text, _)| text)
        } else if !lines.is_empty() && line.contains(" -> ") {
            line
        } else {
            continue;
        };
        if !lines.contains(&found) {
            lines.push(found);
        }
    }
    if lines.is_empty() {
        output.to_owned()
    } else {
        lines.join("\n")
    }
}

fn nuspec(text: &str) -> Result<Nuspec, String> {
    let mut reader = Reader::from_str(text.trim_start_matches('\u{feff}'));
    let mut path: Vec<String> = Vec::new();
    let mut found = Nuspec::default();
    loop {
        let event = reader.read_event().map_err(|error| error.to_string())?;
        match &event {
            Event::Start(start) | Event::Empty(start) => {
                let name = String::from_utf8_lossy(start.local_name().as_ref()).into_owned();
                if name == "packageType"
                    && let Some(attribute) = start
                        .try_get_attribute("name")
                        .map_err(|error| error.to_string())?
                {
                    let value = attribute
                        .normalized_value(XmlVersion::Implicit1_0)
                        .map_err(|error| error.to_string())?;
                    found.is_unreferenced |= UNREFERENCED_TYPES
                        .iter()
                        .any(|kind| value.eq_ignore_ascii_case(kind));
                }
                if matches!(event, Event::Start(_)) {
                    path.push(name);
                }
            }
            Event::End(_) => drop(path.pop()),
            Event::Text(value)
                if path
                    .iter()
                    .map(String::as_str)
                    .eq(["package", "metadata", "id"]) =>
            {
                let id = value.xml10_content().map_err(|error| error.to_string())?;
                found.id.push_str(id.trim());
            }
            Event::Eof => break,
            Event::CData(_)
            | Event::Comment(_)
            | Event::Decl(_)
            | Event::DocType(_)
            | Event::GeneralRef(_)
            | Event::PI(_)
            | Event::Text(_) => {}
        }
    }
    if found.id.is_empty() {
        return Err("the package names no id".to_owned());
    }
    Ok(found)
}
