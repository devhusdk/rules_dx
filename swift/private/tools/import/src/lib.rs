extern crate alloc;

use alloc::collections::BTreeMap;
use dx_import::code::{self, Left, Listed, Package, Project};
use dx_import::{Imported, Request, Unmoved};
use dx_lock::Error;
use dx_manifest::Format as _;
use dx_package_swift::PackageSwift;
use serde::Deserialize;
use std::fs;
use std::path::Path;

const STATE: &str = "Package.resolved";
const DEFAULT_TRAITS: &str = ".defaults";
const SOURCE_FOLDERS: &[&str] = &["Sources", "Source", "src", "srcs"];
const TEST_FOLDERS: &[&str] = &["Tests", "Sources", "Source", "src", "srcs"];
const ROOT_MANIFEST: &str = "Package.swift";

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Dumped {
    c_language_standard: Option<String>,
    cxx_language_standard: Option<String>,
    dependencies: Vec<Dependency>,
    name: String,
    platforms: Vec<serde_json::Value>,
    products: Vec<serde_json::Value>,
    swift_language_versions: Option<Vec<String>>,
    targets: Vec<Target>,
    tools_version: ToolsVersion,
    #[serde(default)]
    traits: Vec<Declared>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Declared {
    #[serde(default)]
    enabled_traits: Vec<String>,
    name: String,
}

#[derive(Deserialize)]
struct Target {
    #[serde(default)]
    exclude: Vec<String>,
    #[serde(rename = "type")]
    kind: String,
    name: String,
    path: Option<String>,
    #[serde(default)]
    resources: Vec<Resource>,
    #[serde(default)]
    settings: Vec<serde_json::Value>,
    sources: Option<Vec<String>>,
}

#[derive(Deserialize)]
struct Resource {
    path: String,
    rule: BTreeMap<String, serde_json::Value>,
}

impl Resource {
    fn is_copy(&self) -> bool {
        self.rule.contains_key("copy")
    }
}

#[derive(Deserialize)]
struct ToolsVersion {
    #[serde(rename = "_version")]
    version: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
enum Dependency {
    FileSystem([Folder; 1]),
    Registry([Registered; 1]),
    SourceControl([Repository; 1]),
}

#[derive(Deserialize)]
struct Folder {
    identity: String,
}

#[derive(Deserialize)]
struct Registered {
    identity: String,
    requirement: Requirement,
    traits: Option<Vec<Trait>>,
}

#[derive(Deserialize)]
struct Repository {
    identity: String,
    location: Location,
    requirement: Requirement,
    traits: Option<Vec<Trait>>,
}

#[derive(Deserialize)]
struct Location {
    remote: Option<[Remote; 1]>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Remote {
    url_string: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
enum Requirement {
    Branch([String; 1]),
    Exact([String; 1]),
    Range([Range; 1]),
    Revision([String; 1]),
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Range {
    lower_bound: String,
    upper_bound: String,
}

#[derive(Deserialize)]
struct Trait {
    condition: Option<Condition>,
    name: String,
}

#[derive(Deserialize)]
struct Condition {
    traits: Vec<String>,
}

#[inline]
pub fn import(swift: &Path, request: &Request) -> Result<Imported, Error> {
    let mut conditional = BTreeMap::new();
    for file in &request.files {
        let text = fs::read_to_string(request.root.join(file))
            .map_err(|error| Error::new(format!("{file}: {error}")))?;
        if let Some(line) = system_condition(&text) {
            let _previous = conditional.insert(file.clone(), line);
        }
    }
    if let (Some(&line), [only]) = (conditional.get(ROOT_MANIFEST), request.files.as_slice()) {
        return Ok(Imported {
            unmoved: vec![Unmoved {
                file: only.clone(),
                line: Some(line),
                what: "what it declares only on some systems".to_owned(),
                next: "so it stays as written".to_owned(),
            }],
            ..Imported::default()
        });
    }
    let mut targets = Vec::new();
    let mut projects = code::projects(
        request,
        |scratch, _, _| {
            let mut run = scratch.msvc_command(swift);
            let _args = run
                .args(["package", "--disable-sandbox", "--scratch-path"])
                .arg(scratch.tmp().join("build"))
                .arg("dump-package");
            run
        },
        |written| {
            serde_json::from_slice(written)
                .map(|mut dumped: Dumped| {
                    targets.push(core::mem::take(&mut dumped.targets));
                    project(dumped)
                })
                .map_err(|error| Error::new(format!("Swift gave no package list: {error}")))
        },
    )?;
    for (file, project) in &mut projects {
        if let Some(&line) = conditional.get(file) {
            project.unmoved.push(Left {
                line: Some(line),
                next: "write them in your BUILD files".to_owned(),
                what: "the targets and dependencies it declares only on other systems".to_owned(),
            });
        }
    }
    let targets = moved_targets(&request.root, &mut projects, targets);
    let (manifest, unmoved) = manifest(projects, &targets)?;
    Ok(Imported {
        extra: code::state(request, |_| Some(STATE), STATE)?,
        manifest,
        unmoved,
        ..Imported::default()
    })
}

fn system_condition(text: &str) -> Option<u32> {
    (1..)
        .zip(text.lines())
        .find(|(_, line)| {
            let line = line.trim_start();
            (line.starts_with("#if") || line.starts_with("#elseif")) && line.contains("os(")
        })
        .map(|(number, _)| number)
}

fn project(dumped: Dumped) -> Project {
    let mut project = Project {
        settings: [
            ("name".to_owned(), dumped.name),
            ("tools".to_owned(), dumped.tools_version.version),
        ]
        .into(),
        ..Project::default()
    };
    if let Some(versions) = &dumped.swift_language_versions {
        let _previous = project
            .settings
            .insert("modes".to_owned(), language_modes(versions));
    }
    if !dumped.traits.is_empty() {
        let _previous = project
            .settings
            .insert("traits".to_owned(), declared_traits(dumped.traits));
    }
    let standards: Vec<String> = [dumped.c_language_standard, dumped.cxx_language_standard]
        .into_iter()
        .flatten()
        .collect();
    if !standards.is_empty() {
        project.unmoved.push(Left {
            line: None,
            next: "write them as `-std` in the `copts` of your C and C++ targets".to_owned(),
            what: format!("the language standards {}", standards.join(", ")),
        });
    }
    for dependency in dumped.dependencies {
        let (name, requirement, traits) = match dependency {
            Dependency::Registry([found]) => (found.identity, found.requirement, found.traits),
            Dependency::SourceControl([found]) => {
                if let Some([remote]) = found.location.remote {
                    (remote.url_string, found.requirement, found.traits)
                } else {
                    project.unmoved.push(folder(&found.identity));
                    continue;
                }
            }
            Dependency::FileSystem([found]) => {
                project.unmoved.push(folder(&found.identity));
                continue;
            }
        };
        let mut options = Vec::new();
        let requirement = match requirement {
            Requirement::Branch([branch]) => {
                options.push(format!("branch: {branch:?}"));
                String::new()
            }
            Requirement::Revision([revision]) => {
                options.push(format!("revision: {revision:?}"));
                String::new()
            }
            Requirement::Exact([version]) => format!("= {version}"),
            Requirement::Range([range]) => {
                format!(">= {}, < {}", range.lower_bound, range.upper_bound)
            }
        };
        let traits: Option<Vec<String>> =
            traits.map(|traits| traits.iter().map(Trait::code).collect());
        if let Some(traits) = traits.filter(|traits| *traits != [DEFAULT_TRAITS]) {
            options.push(format!("traits: [{}]", traits.join(", ")));
        }
        project.packages.push(Package {
            name,
            options,
            requirement,
            ..Package::default()
        });
    }
    let parts: Vec<&str> = [
        ("products", dumped.products.is_empty()),
        ("platforms", dumped.platforms.is_empty()),
    ]
    .into_iter()
    .filter_map(|(name, is_empty)| (!is_empty).then_some(name))
    .collect();
    if !parts.is_empty() {
        project.unmoved.push(Left {
            line: None,
            next: "write them as Swift targets in your BUILD files".to_owned(),
            what: format!("the {}", parts.join(", ")),
        });
    }
    project
}

fn declared_traits(mut declared: Vec<Declared>) -> String {
    declared.sort_by_key(|found| (found.name != "default", found.name.clone()));
    let codes: Vec<String> = declared
        .into_iter()
        .map(|mut found| {
            found.enabled_traits.sort();
            if found.name == "default" {
                format!(".default(enabledTraits: {:?})", found.enabled_traits)
            } else if found.enabled_traits.is_empty() {
                format!("{:?}", found.name)
            } else {
                format!(
                    ".trait(name: {:?}, enabledTraits: {:?})",
                    found.name, found.enabled_traits
                )
            }
        })
        .collect();
    codes.join(", ")
}

fn language_modes(versions: &[String]) -> String {
    let cases: Vec<String> = versions
        .iter()
        .map(|version| match version.as_str() {
            "4" | "5" | "6" => format!(".v{version}"),
            "4.2" => ".v4_2".to_owned(),
            _ => format!(".version({version:?})"),
        })
        .collect();
    cases.join(", ")
}

fn folder(name: &str) -> Left {
    Left {
        line: None,
        next: "it is a folder, so list its target in the `deps` of your BUILD target".to_owned(),
        what: format!("the package {name}"),
    }
}

impl Trait {
    fn code(&self) -> String {
        match &self.condition {
            None if self.name == "default" => DEFAULT_TRAITS.to_owned(),
            None => format!("{:?}", self.name),
            Some(condition) => format!(
                ".trait(name: {:?}, condition: .when(traits: {:?}))",
                self.name, condition.traits
            ),
        }
    }
}

fn moved_targets(
    root: &Path,
    projects: &mut [(String, Project)],
    listed: Vec<Vec<Target>>,
) -> Vec<String> {
    let mut all: Vec<_> = projects.iter_mut().zip(listed).collect();
    all.sort_by_key(|((file, _), _)| file.contains('/'));
    let mut moved = BTreeMap::new();
    for ((file, project), targets) in all {
        let folder = file.rsplit_once('/').map_or("", |(folder, _)| folder);
        let mut left = Vec::new();
        let mut set = Vec::new();
        let mut resources = Vec::new();
        let tests = targets.iter().filter(|target| target.is_test()).count();
        let others = targets.len().saturating_sub(tests);
        for target in targets {
            let alone = 1 == if target.is_test() { tests } else { others };
            match target.code(root, folder, alone) {
                Some(code) if !moved.contains_key(&target.name) => {
                    if !target.settings.is_empty() {
                        set.push(target.name.clone());
                    }
                    if target.resources.iter().any(|found| !found.is_copy()) {
                        resources.push(target.name.clone());
                    }
                    let _new = moved.insert(target.name, code);
                }
                _ => left.push(target.name),
            }
        }
        for (what, names, next) in [
            ("the targets", left, "write them in your BUILD files"),
            (
                "the build settings of",
                set,
                "write them on the Swift targets in your BUILD files",
            ),
            (
                "the processed or embedded resources of",
                resources,
                "list them in the resources of the Swift targets in your BUILD files",
            ),
        ] {
            if !names.is_empty() {
                project.unmoved.push(Left {
                    line: None,
                    next: next.to_owned(),
                    what: format!("{what} {}", names.join(", ")),
                });
            }
        }
    }
    moved.into_values().collect()
}

impl Target {
    fn is_test(&self) -> bool {
        self.kind == "test"
    }

    fn code(&self, root: &Path, folder: &str, alone: bool) -> Option<String> {
        let (call, folders) = match self.kind.as_str() {
            "executable" => ("executableTarget", SOURCE_FOLDERS),
            "regular" => ("target", SOURCE_FOLDERS),
            "test" => ("testTarget", TEST_FOLDERS),
            _ => return None,
        };
        let mut parts = vec![format!("name: {:?}", self.name)];
        if folder.is_empty() {
            parts.extend(self.path.iter().map(|path| format!("path: {path:?}")));
        } else {
            let own = folders
                .iter()
                .map(|parent| format!("{parent}/{}", self.name));
            let path = self.path.clone().or_else(|| {
                let shared = folders.iter().filter(|_| alone);
                own.chain(shared.map(|&parent| parent.to_owned()))
                    .find(|path| root.join(folder).join(path).is_dir())
            })?;
            parts.push(format!("path: {:?}", format!("{folder}/{path}")));
        }
        if !self.exclude.is_empty() {
            parts.push(format!("exclude: {:?}", self.exclude));
        }
        if let Some(sources) = &self.sources {
            parts.push(format!("sources: {sources:?}"));
        }
        let copied: Vec<String> = self
            .resources
            .iter()
            .filter(|resource| resource.is_copy())
            .map(|resource| format!(".copy({:?})", resource.path))
            .collect();
        if !copied.is_empty() {
            parts.push(format!("resources: [{}]", copied.join(", ")));
        }
        Some(format!(".{call}({})", parts.join(", ")))
    }
}

fn manifest(
    mut projects: Vec<(String, Project)>,
    targets: &[String],
) -> Result<(String, Vec<Unmoved>), Error> {
    projects.sort_by_key(|(file, _)| file.contains('/'));
    let setting = |project: &Project, name: &str| project.settings.get(name).cloned();
    let name = projects
        .first()
        .and_then(|(_, project)| setting(project, "name"))
        .unwrap_or_default();
    let tools = projects
        .iter()
        .filter_map(|(_, project)| setting(project, "tools"))
        .max_by_key(|version| {
            version
                .split('.')
                .map(|part| part.parse().unwrap_or_default())
                .collect::<Vec<u64>>()
        })
        .unwrap_or_default();
    let modes = projects
        .first()
        .and_then(|(_, project)| setting(project, "modes"));
    let traits = projects
        .first()
        .and_then(|(_, project)| setting(project, "traits"));
    for (_, project) in projects.iter_mut().skip(1) {
        if project.settings.contains_key("traits") {
            project.unmoved.push(Left {
                line: None,
                next: "declare the ones you use in the root Package.swift".to_owned(),
                what: "the traits".to_owned(),
            });
        }
    }
    let mut named: Vec<String> = Vec::new();
    for package in projects
        .iter_mut()
        .flat_map(|(_, project)| &mut project.packages)
    {
        let same = named
            .iter()
            .find(|other| PackageSwift.same_name(other, &package.name));
        if let Some(same) = same {
            package.name.clone_from(same);
        } else {
            named.push(package.name.clone());
        }
    }
    let (packages, unmoved) = code::merged(projects, Listed::Once);
    let mut lines = vec![format!(
        "// swift-tools-version: {tools}\nimport PackageDescription\n\nlet package = Package(\n    name: {name:?},\n"
    )];
    if let Some(traits) = traits {
        lines.push(format!("    traits: [{traits}],\n"));
    }
    if packages.is_empty() {
        lines.push("    dependencies: [],\n".to_owned());
    } else {
        lines.push("    dependencies: [\n".to_owned());
        for package in &packages {
            lines.push(format!("        {},\n", written(package)?));
        }
        lines.push("    ],\n".to_owned());
    }
    if targets.is_empty() {
        lines.push("    targets: []".to_owned());
    } else {
        lines.push("    targets: [\n".to_owned());
        lines.extend(targets.iter().map(|target| format!("        {target},\n")));
        lines.push("    ]".to_owned());
    }
    if let Some(modes) = modes {
        let label = if tools
            .split_once('.')
            .is_some_and(|(major, _)| major == "4" || major == "5")
        {
            "swiftLanguageVersions"
        } else {
            "swiftLanguageModes"
        };
        lines.push(format!(",\n    {label}: [{modes}]"));
    }
    lines.push("\n)\n".to_owned());
    Ok((code::checked(&PackageSwift, lines.concat())?, unmoved))
}

fn written(package: &Package) -> Result<String, Error> {
    let label = if package.name.contains(['/', ':']) {
        "url"
    } else {
        "id"
    };
    let mut parts = vec![format!("{label}: {:?}", package.name)];
    if !package.requirement.is_empty() {
        parts.push(
            PackageSwift::requirement_code(&package.requirement)
                .map_err(|error| Error::new(format!("{}: {error}", package.name)))?,
        );
    }
    parts.extend_from_slice(&package.options);
    Ok(format!(".package({})", parts.join(", ")))
}

#[must_use]
#[inline]
pub fn run_process(args: &[String]) -> i32 {
    dx_lock::with_tools("swift_import", ["--swift"], args, |[swift], rest| {
        dx_import::run_process("swift_import", rest, |request| import(&swift, request))
    })
}
