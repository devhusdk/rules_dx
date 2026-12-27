use dx_import::code::{self, Left, Listed, Package, Project};
use dx_import::{Imported, Request, Unmoved};
use dx_lock::Error;
use dx_manifest::Format as _;
use dx_package_swift::PackageSwift;
use serde::Deserialize;
use std::path::Path;

const STATE: &str = "Package.resolved";
const DEFAULT_TRAITS: &str = ".defaults";

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Dumped {
    dependencies: Vec<Dependency>,
    name: String,
    platforms: Vec<serde_json::Value>,
    products: Vec<serde_json::Value>,
    targets: Vec<serde_json::Value>,
    tools_version: ToolsVersion,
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
    let projects = code::projects(
        request,
        |scratch, _, _| {
            let mut run = scratch.command(swift);
            let _args = run
                .args(["package", "--disable-sandbox", "--scratch-path"])
                .arg(scratch.tmp().join("build"))
                .arg("dump-package");
            run
        },
        |written| {
            serde_json::from_slice(written)
                .map(project)
                .map_err(|error| Error::new(format!("Swift gave no package list: {error}")))
        },
    )?;
    let (manifest, unmoved) = manifest(projects)?;
    Ok(Imported {
        extra: code::state(request, |_| Some(STATE), STATE)?,
        manifest,
        unmoved,
        ..Imported::default()
    })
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
        ("targets", dumped.targets.is_empty()),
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

fn manifest(mut projects: Vec<(String, Project)>) -> Result<(String, Vec<Unmoved>), Error> {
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
    if packages.is_empty() {
        lines.push("    dependencies: [],\n".to_owned());
    } else {
        lines.push("    dependencies: [\n".to_owned());
        for package in &packages {
            lines.push(format!("        {},\n", written(package)?));
        }
        lines.push("    ],\n".to_owned());
    }
    lines.push("    targets: []\n)\n".to_owned());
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
