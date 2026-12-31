extern crate alloc;

mod evaluate;
mod files;
mod paket;
mod settings;
mod xml;

use alloc::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io;
use std::path::Path;

use dx_import::code::{self, Left, Listed, Package, Project};
use dx_import::{Imported, Request, Unmoved};
use dx_lock::{Error, Scratch};
use dx_lockfiles::packages_props::{FILE as PROPS, is_package_version};
use dx_manifest::{Format as _, New, PackagesProps};
use dx_version_order::NugetVersion;
use evaluate::{Evaluation, Evaluator, Item};
use serde::Deserialize;
use settings::{Finished, MSTEST, Settings};
use xml::Element;

const CONFIG: &str = "packages.config";
const EXCLUDE: &str = "to leave out a folder, write `# dx:exclude` in its BUILD.bazel";
const FSHARP_CORE: &str = "FSharp.Core";
const NUGET_CONFIG: &str = "nuget.config";
const NUGET_HOSTS: [&str; 3] = ["api.nuget.org", "nuget.org", "www.nuget.org"];
const PAKET: &str = "paket.dependencies";
const PAKET_REFERENCES: &str = "paket.references";
const PROJECTS: [&str; 2] = ["csproj", "fsproj"];

#[derive(Debug, Deserialize)]
struct NugetLock {
    dependencies: BTreeMap<String, BTreeMap<String, Locked>>,
}

#[derive(Debug, Deserialize)]
struct Locked {
    resolved: Option<String>,
}

const TEST_RUNNERS: [(&str, &str, &str); 2] = [
    ("nunit", "3.0.0", "NUnitLite"),
    ("xunit", "2.0.0", "xunit.runner.utility"),
];

type Versions = BTreeMap<String, String>;

#[derive(Default)]
struct Found {
    files: BTreeMap<String, Project>,
    frameworks: BTreeMap<String, String>,
    global: BTreeSet<String>,
    has_many_frameworks: bool,
    sdk_fsharp_core: Vec<(String, String)>,
    unversioned: Vec<(String, String, Left)>,
}

struct Source<'run> {
    file: &'run str,
    is_old: bool,
    locked: Versions,
    root: &'run Path,
}

impl Source<'_> {
    fn defined_here(&self, item: &Item) -> Option<String> {
        let path = Path::new(&item.defined_in).strip_prefix(self.root).ok()?;
        path.to_str().map(|path| path.replace('\\', "/"))
    }
}

impl Found {
    fn evaluated(&mut self, source: &Source<'_>, evaluation: &Evaluation) {
        let items = &evaluation.items;
        let central: Versions = items
            .versions
            .iter()
            .map(|item| (key(&item.identity), item.version.clone()))
            .collect();
        self.global
            .extend(items.global.iter().map(|item| key(&item.identity)));
        for item in &items.versions {
            if let Some(file) = source.defined_here(item) {
                self.package(source, &file, &item.identity, &item.version);
            }
        }
        for item in items.packages.iter().chain(&items.global) {
            if item.is_implicitly_defined.eq_ignore_ascii_case("true") {
                continue;
            }
            let version = [&item.version_override, &item.version]
                .into_iter()
                .chain(central.get(&key(&item.identity)))
                .find(|version| !version.is_empty())
                .map_or("", String::as_str);
            let here = source.defined_here(item);
            let is_sdk_choice = here.is_none()
                && key(&item.identity) == key(FSHARP_CORE)
                && version == evaluation.properties.fsharp_core;
            if is_sdk_choice {
                self.sdk_fsharp_core
                    .push((source.file.to_owned(), version.to_owned()));
            } else {
                let file = here.unwrap_or_else(|| source.file.to_owned());
                self.package(source, &file, &item.identity, version);
            }
        }
        for item in &items.downloads {
            if let Some(file) = source.defined_here(item) {
                self.package(source, &file, &item.identity, &item.version);
            }
        }
        for item in &items.cli_tools {
            if let Some(file) = source.defined_here(item) {
                self.left(
                    &file,
                    format!("the command-line tool {} {}", item.identity, item.version),
                    "install its newer form with `dotnet tool install`".to_owned(),
                );
            }
        }
        for item in &items.libraries {
            let path = item.hint_path.replace('\\', "/");
            let is_from_package = source.is_old && path.split('/').any(|part| part == "packages");
            if let Some(file) = source.defined_here(item)
                && !path.is_empty()
                && !is_from_package
            {
                self.left(
                    &file,
                    format!("the local library {path}"),
                    "write a Bazel target for the file and list it in `deps`".to_owned(),
                );
            }
        }
        let framework = evaluation.properties.framework();
        if !framework.is_empty() {
            let _first = self
                .frameworks
                .entry(framework)
                .or_insert_with(|| source.file.to_owned());
        }
    }

    fn conditional(&mut self, file: &str, all: &[Evaluation], elements: &[Element]) {
        let kept: BTreeSet<String> = all
            .iter()
            .flat_map(|evaluation| &evaluation.items.packages)
            .map(|item| key(&item.identity))
            .collect();
        for element in elements {
            let name = element.attribute("include");
            if element.path.ends_with("/packagereference")
                && !name.is_empty()
                && !name.contains(['$', '@', '%', '*', ';'])
                && !kept.contains(&key(name))
            {
                self.left(
                    file,
                    format!("the package {name}, which MSBuild leaves out on this machine"),
                    "if a condition needs it elsewhere, add it and `select()` it in `deps`"
                        .to_owned(),
                );
            }
        }
    }

    fn left(&mut self, file: &str, what: String, next: String) {
        self.files
            .entry(file.to_owned())
            .or_default()
            .unmoved
            .push(Left {
                line: None,
                next,
                what,
            });
    }

    fn package(&mut self, source: &Source<'_>, file: &str, name: &str, version: &str) {
        let chosen = requirement(version, source.locked.get(&key(name)).map(String::as_str));
        if let Some(requirement) = chosen {
            self.project(file, |project| {
                project.packages.push(Package {
                    name: name.to_owned(),
                    requirement,
                    ..Package::default()
                });
            });
        } else {
            self.unversioned.push((
                file.to_owned(),
                key(name),
                Left {
                    line: None,
                    next: format!("choose one with `dx add --apply nuget:{name} <version>`"),
                    what: if version
                        .trim_matches(['[', ']', '(', ')', ',', ' '])
                        .is_empty()
                    {
                        format!("the package {name}, which has no version")
                    } else {
                        format!("the package {name}, which has no single version but {version}")
                    },
                },
            ));
        }
    }

    fn project(&mut self, file: &str, change: impl FnOnce(&mut Project)) {
        change(self.files.entry(file.to_owned()).or_default());
    }

    fn finished(
        mut self,
        default_framework: &str,
        is_central: bool,
    ) -> Result<(String, Vec<Unmoved>), Error> {
        let named: BTreeSet<(String, String)> = self
            .files
            .iter()
            .flat_map(|(file, project)| {
                project
                    .packages
                    .iter()
                    .map(|package| (file.clone(), key(&package.name)))
            })
            .collect();
        for (file, name, mut left) in core::mem::take(&mut self.unversioned) {
            if let Some((other, _)) = named.iter().find(|(_, moved)| *moved == name)
                && *other != file
            {
                left.next = format!("{other} has a version, which the import took");
            }
            if !named.contains(&(file.clone(), name)) {
                self.project(&file, |project| project.unmoved.push(left));
            }
        }
        if !named.iter().any(|(_, name)| *name == key(FSHARP_CORE)) {
            for (file, version) in core::mem::take(&mut self.sdk_fsharp_core) {
                self.project(&file, |project| {
                    project.packages.push(Package {
                        name: FSHARP_CORE.to_owned(),
                        requirement: version,
                        ..Package::default()
                    });
                });
            }
        }
        for project in self.files.values_mut() {
            let runners: Vec<Package> = TEST_RUNNERS
                .iter()
                .filter_map(|&(library, oldest, runner)| {
                    let asked = project
                        .packages
                        .iter()
                        .find(|package| key(&package.name) == library)
                        .filter(|package| {
                            order(&package.requirement) >= NugetVersion::parse(oldest)
                        })?;
                    Some(Package {
                        name: runner.to_owned(),
                        requirement: asked.requirement.clone(),
                        ..Package::default()
                    })
                })
                .collect();
            project.packages.extend(runners);
        }
        let framework = self.framework(default_framework);
        let mut spelled: BTreeMap<String, String> = BTreeMap::new();
        for package in self
            .files
            .values_mut()
            .flat_map(|project| &mut project.packages)
        {
            let name = spelled
                .entry(key(&package.name))
                .or_insert_with(|| package.name.clone());
            package.name.clone_from(name);
        }
        for project in self.files.values_mut() {
            let mut seen = BTreeSet::new();
            project
                .packages
                .retain(|package| seen.insert((package.name.clone(), package.requirement.clone())));
        }
        let (packages, unmoved) =
            code::merged_by(self.files.into_iter().collect(), Listed::Once, order);
        let mut lines = vec!["<Project>\n".to_owned()];
        let settings: Vec<String> = [
            is_central.then(|| ("ManagePackageVersionsCentrally", "true".to_owned())),
            framework.map(|name| ("TargetFramework", name)),
        ]
        .into_iter()
        .flatten()
        .map(|(name, value)| format!("    <{name}>{value}</{name}>\n"))
        .collect();
        if !settings.is_empty() {
            lines.push(format!(
                "  <PropertyGroup>\n{}  </PropertyGroup>\n",
                settings.concat()
            ));
        }
        lines.push("  <ItemGroup>\n".to_owned());
        for package in packages {
            let kind = if self.global.contains(&key(&package.name)) {
                "GlobalPackageReference"
            } else {
                "PackageVersion"
            };
            lines.push(format!(
                "    <{kind} Include=\"{}\" Version=\"{}\" />\n",
                package.name, package.requirement
            ));
        }
        lines.push("  </ItemGroup>\n</Project>\n".to_owned());
        Ok((code::checked(&PackagesProps, lines.concat())?, unmoved))
    }

    fn framework(&mut self, default: &str) -> Option<String> {
        let windows = self
            .frameworks
            .keys()
            .filter_map(|name| name.split_once('-'))
            .map(|(_, platform)| platform)
            .filter(|platform| platform.starts_with("windows"))
            .max()
            .filter(|_| !self.has_many_frameworks)
            .map(|platform| format!("{default}-{platform}"));
        let taken = windows.as_deref().unwrap_or(default);
        let others: Vec<&str> = self
            .frameworks
            .keys()
            .map(String::as_str)
            .filter(|name| *name != taken)
            .collect();
        let first = others
            .first()
            .and_then(|name| self.frameworks.get(*name))
            .cloned();
        if let Some(file) = first {
            let what = format!("the target frameworks {}", others.join(", "));
            let next = format!(
                "dx locks packages for {taken}; to build for another one, list it in <TargetFrameworks> in {PROPS} and in `target_frameworks` of the BUILD target"
            );
            self.left(&file, what, next);
        }
        windows
    }
}

#[inline]
pub fn import(dotnet: &Path, framework: &str, request: &Request) -> Result<Imported, Error> {
    let root = request.root.as_path();
    let folders: BTreeSet<&str> = request.files.iter().map(|file| folder(file)).collect();
    let mut found = Found::default();
    let mut settings = Settings::default();
    let mut failures = Vec::new();
    let mut configs = Vec::new();
    let mut evaluated: Vec<(String, bool)> = Vec::new();
    for dir in &folders {
        let listed = names(root, dir)?;
        let named = |name: &str| {
            listed
                .iter()
                .find(|other| other.eq_ignore_ascii_case(name))
                .map(|other| joined(dir, other))
        };
        let config = named(CONFIG);
        let is_old = config.is_some() || named(PAKET_REFERENCES).is_some();
        configs.extend(config);
        if let Some(file) = named(PAKET) {
            failures.extend(found.paket(root, &file).err());
        }
        evaluated.extend(named(PROPS).map(|file| (file, false)));
        evaluated.extend(
            listed
                .iter()
                .filter(|name| is_project(name))
                .map(|name| (joined(dir, name), is_old)),
        );
    }
    let scratch = Scratch::new()?;
    let files: Vec<String> = evaluated.iter().map(|(file, _)| file.clone()).collect();
    let mut evaluations = Evaluator {
        dotnet,
        root,
        scratch: &scratch,
    }
    .all(&files)?;
    for config in configs {
        let is_beside = |file: &str| is_project(file) && folder(file) == folder(&config);
        let mut projects = evaluations
            .iter()
            .filter(|(file, _)| is_beside(file))
            .map(|(_, evaluation)| evaluation)
            .peekable();
        if projects.peek().is_none() {
            match Found::default().packages_config(root, &config) {
                Ok(()) => found.left(
                    &config,
                    "its packages, which no project beside it builds with".to_owned(),
                    "reference them from a project that needs them".to_owned(),
                ),
                Err(error) => failures.push(error),
            }
            continue;
        }
        let is_unused = projects.all(|evaluation| {
            evaluation.as_ref().is_ok_and(|all| {
                all.iter()
                    .all(|one| one.properties.uses_package_references())
            })
        });
        if is_unused {
            for (_, is_old) in evaluated.iter_mut().filter(|(file, _)| is_beside(file)) {
                *is_old = false;
            }
            found.left(
                &config,
                "its packages, which .NET ignores because the project beside it uses PackageReference"
                    .to_owned(),
                "delete the file".to_owned(),
            );
        } else {
            failures.extend(found.packages_config(root, &config).err());
        }
    }
    for (file, is_old) in evaluated {
        match evaluations.remove(&file) {
            Some(Ok(all)) => {
                found.has_many_frameworks |= all
                    .iter()
                    .any(|evaluation| !evaluation.properties.target_frameworks.is_empty());
                let source = Source {
                    file: &file,
                    is_old,
                    locked: locked(root, &file)?,
                    root,
                };
                for evaluation in &all {
                    found.evaluated(&source, evaluation);
                }
                if is_project(&file) {
                    let elements = xml::elements(&read(root, &file)?)
                        .map_err(|error| Error::new(format!("{file}: {error}")))?;
                    settings.project(root, &file, framework, &all, &elements)?;
                    found.conditional(&file, &all, &elements);
                }
            }
            Some(Err(error)) if is_old => found.left(
                &file,
                format!(
                    "the project file, which the .NET SDK can't read: {}",
                    error.to_string().lines().next().unwrap_or_default()
                ),
                "check it for local libraries, which dx did not see".to_owned(),
            ),
            Some(Err(error)) => failures.push(Error::new(format!("{file}: {error}"))),
            None => failures.push(Error::new(format!("{file}: it was not read"))),
        }
    }
    if !failures.is_empty() {
        let mut lines: Vec<String> = failures.iter().map(ToString::to_string).collect();
        lines.push(EXCLUDE.to_owned());
        return Err(Error::new(lines.join("\n")));
    }
    found.sources(root, &folders)?;
    for (file, project) in &found.files {
        let has_mstest = project
            .packages
            .iter()
            .any(|package| MSTEST.contains(&key(&package.name).as_str()));
        if has_mstest && file != PROPS {
            settings.manual(
                file,
                "its MSTest tests, which need an entry point",
                "write a `Main` method that starts them",
            );
        }
    }
    let Finished {
        attributes,
        extra,
        left: manual,
    } = settings.finished(root)?;
    for (file, left) in manual {
        found.project(&file, |project| project.unmoved.push(left));
    }
    let is_central = request.files.iter().any(|file| file == PROPS);
    let (mut manifest, unmoved) = found.finished(framework, is_central)?;
    if is_central {
        manifest = kept(&read(root, PROPS)?, manifest)?;
    }
    Ok(Imported {
        attributes,
        extra,
        manifest,
        unmoved,
        ..Imported::default()
    })
}

fn kept(written: &str, imported: String) -> Result<String, Error> {
    let Ok(declared) = PackagesProps.read(written) else {
        return Ok(imported);
    };
    let failed = |error: dx_manifest::Error| Error::new(format!("{PROPS}: {error}"));
    let declared: BTreeMap<String, String> = declared
        .dependencies
        .into_iter()
        .map(|package| (key(&package.name), package.requirement))
        .collect();
    let mut text = written.to_owned();
    for package in PackagesProps.read(&imported).map_err(failed)?.dependencies {
        let edited = match declared.get(&key(&package.name)) {
            None => {
                let new = New {
                    group: &package.group,
                    id: "",
                    name: &package.name,
                    requirement: &package.requirement,
                };
                PackagesProps.add(&text, &new)
            }
            Some(lower) if is_lower(lower, &package.requirement) => {
                PackagesProps.set_requirement(&text, &package.name, &package.requirement)
            }
            Some(_) => continue,
        };
        text = edited.map_err(failed)?;
    }
    Ok(text)
}

impl Found {
    fn packages_config(&mut self, root: &Path, file: &str) -> Result<(), Error> {
        let failed = |problem: &str| Error::new(format!("{file}: {problem}"));
        let elements =
            xml::elements(&read(root, file)?).map_err(|error| failed(&error.to_string()))?;
        if elements
            .first()
            .is_some_and(|first| first.path != "packages")
        {
            return Err(failed("line 1: the root element is not <packages>"));
        }
        for element in &elements {
            if element.path != "packages/package" {
                continue;
            }
            let (name, version) = (element.attribute("id"), element.attribute("version"));
            if name.is_empty() || !is_package_version(version) {
                return Err(failed(&format!(
                    "line {}: a package without an id and one version",
                    element.line
                )));
            }
            self.project(file, |project| {
                project.packages.push(Package {
                    line: Some(element.line),
                    name: name.to_owned(),
                    requirement: version.to_owned(),
                    ..Package::default()
                });
            });
        }
        Ok(())
    }

    fn paket(&mut self, root: &Path, file: &str) -> Result<(), Error> {
        let failed = |error: Error| Error::new(format!("{file}: {error}"));
        let lock = joined(folder(file), paket::LOCK);
        let locked = read_if_there(root, &lock)?.unwrap_or_default();
        let read = paket::read(&read(root, file)?, &locked).map_err(failed)?;
        self.project(file, |project| {
            project.packages.extend(read.project.packages);
            project.unmoved.extend(read.project.unmoved);
        });
        for (line, address) in read.sources {
            self.source(file, line, "", &address);
        }
        Ok(())
    }

    fn source(&mut self, file: &str, line: u32, name: &str, address: &str) {
        let shown = without_credentials(address);
        let host = shown
            .split_once("://")
            .map_or("", |(_, rest)| rest.split(['/', ':']).next().unwrap_or(""));
        if NUGET_HOSTS
            .iter()
            .any(|known| host.eq_ignore_ascii_case(known))
        {
            return;
        }
        let what = if name.is_empty() {
            format!("the package source {shown}")
        } else {
            format!("the package source {name} at {shown}")
        };
        self.project(file, |project| {
            project.unmoved.push(Left {
                line: Some(line),
                next: "dx locks only packages from nuget.org; build the packages that come from it in Bazel"
                    .to_owned(),
                what,
            });
        });
    }

    fn sources(&mut self, root: &Path, folders: &BTreeSet<&str>) -> Result<(), Error> {
        let mut dirs = BTreeSet::from([""]);
        for dir in folders {
            let mut rest = *dir;
            while !rest.is_empty() && dirs.insert(rest) {
                rest = folder(rest);
            }
        }
        for dir in dirs {
            let Some(name) = names(root, dir)?
                .into_iter()
                .find(|name| name.eq_ignore_ascii_case(NUGET_CONFIG))
            else {
                continue;
            };
            let file = joined(dir, &name);
            let elements = xml::elements(&read(root, &file)?)
                .map_err(|error| Error::new(format!("{file}: {error}")))?;
            for element in elements {
                if element.path == "configuration/packagesources/add" {
                    self.source(
                        &file,
                        element.line,
                        element.attribute("key"),
                        element.attribute("value"),
                    );
                }
            }
        }
        Ok(())
    }
}

fn order(requirement: &str) -> Option<NugetVersion> {
    NugetVersion::parse(requirement.trim_matches(['[', ']']))
}

fn is_lower(written: &str, asked: &str) -> bool {
    order(written)
        .zip(order(asked))
        .is_some_and(|(written, asked)| written < asked)
}

fn folder(file: &str) -> &str {
    file.rsplit_once('/').map_or("", |(dir, _)| dir)
}

fn joined(dir: &str, name: &str) -> String {
    if dir.is_empty() {
        name.to_owned()
    } else {
        format!("{dir}/{name}")
    }
}

fn key(name: &str) -> String {
    name.to_ascii_lowercase()
}

fn is_project(name: &str) -> bool {
    name.rsplit_once('.')
        .is_some_and(|(_, extension)| PROJECTS.contains(&key(extension).as_str()))
}

fn names(root: &Path, dir: &str) -> Result<BTreeSet<String>, Error> {
    let path = root.join(dir);
    let failed = |error: io::Error| Error::new(format!("{}: {error}", path.display()));
    let mut found = BTreeSet::new();
    for entry in fs::read_dir(&path).map_err(failed)? {
        found.extend(entry.map_err(failed)?.file_name().into_string().ok());
    }
    Ok(found)
}

fn read(root: &Path, file: &str) -> Result<String, Error> {
    fs::read_to_string(root.join(file)).map_err(|error| Error::new(format!("{file}: {error}")))
}

fn read_if_there(root: &Path, file: &str) -> Result<Option<String>, Error> {
    match fs::read_to_string(root.join(file)) {
        Ok(text) => Ok(Some(text)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(Error::new(format!("{file}: {error}"))),
    }
}

fn locked(root: &Path, project: &str) -> Result<Versions, Error> {
    let file = joined(folder(project), "packages.lock.json");
    let Some(text) = read_if_there(root, &file)? else {
        return Ok(Versions::new());
    };
    let lock: NugetLock = serde_json::from_str(text.trim_start_matches('\u{feff}'))
        .map_err(|error| Error::new(format!("{file}: {error}")))?;
    let mut found = Versions::new();
    for (name, package) in lock.dependencies.into_values().flatten() {
        let Some(version) = package.resolved else {
            continue;
        };
        let newest = found.entry(key(&name)).or_default();
        if NugetVersion::parse(&version) > NugetVersion::parse(newest) {
            *newest = version;
        }
    }
    Ok(found)
}

fn requirement(asked: &str, locked: Option<&str>) -> Option<String> {
    let version = asked.trim();
    if is_package_version(version) {
        return Some(version.to_owned());
    }
    let bounds = version.strip_prefix('[');
    let exact = bounds
        .and_then(|rest| rest.strip_suffix(']'))
        .map(str::trim)
        .filter(|text| is_package_version(text));
    if let Some(exact) = exact {
        return Some(format!("[{exact}]"));
    }
    bounds
        .and_then(|rest| rest.split_once(','))
        .map(|(lowest, _)| lowest.trim())
        .into_iter()
        .chain(locked)
        .rfind(|text| is_package_version(text))
        .map(str::to_owned)
}

fn without_credentials(address: &str) -> String {
    let Some((scheme, rest)) = address.split_once("://") else {
        return address.to_owned();
    };
    let plain = rest.split(['?', '#']).next().unwrap_or_default();
    let (host, path) = plain
        .find('/')
        .and_then(|at| plain.split_at_checked(at))
        .unwrap_or((plain, ""));
    let host = host.rsplit_once('@').map_or(host, |(_, host)| host);
    format!("{scheme}://{host}{path}")
}

#[must_use]
#[inline]
pub fn run_process(args: &[String]) -> i32 {
    dx_lock::with_tools(
        "csharp_import",
        ["--dotnet", "--target-framework"],
        args,
        |[dotnet, framework], rest| {
            dx_import::run_process("csharp_import", rest, |request| {
                let name = fs::read_to_string(&framework).map_err(|error| {
                    Error::new(format!("the default target framework: {error}"))
                })?;
                import(&dotnet, name.trim(), request)
            })
        },
    )
}
