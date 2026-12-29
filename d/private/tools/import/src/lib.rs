use d_lock::Range;
use dx_import::code::{self, Left, Listed, Package, Project};
use dx_import::{Imported, Request, Unmoved, without_login};
use dx_lock::Error;
use dx_sdlang::Tag;
use serde_json::{Map, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;

const STATE: &str = "dub.selections.json";
const DEFAULT: &str = "default";
const OPTIONAL: &str = "optional";
const SETTINGS: &[&str] = &["name", "targetType"];
const LISTS: &[&str] = &[
    "debugVersions",
    "dflags",
    "importPaths",
    "lflags",
    "libs",
    "sourcePaths",
    "stringImportPaths",
    "versions",
];
const DESCRIPTIVE: &[&str] = &[
    "authors",
    "copyright",
    "description",
    "homepage",
    "license",
    "version",
];
const BLOCKS: &[&str] = &["configuration", "subPackage"];
const SUB_CONFIGURATION: &str = "subConfiguration";

#[inline]
pub fn import(request: &Request) -> Result<Imported, Error> {
    let mut recipes = Vec::new();
    for file in &request.files {
        let text = fs::read_to_string(request.root.join(file))
            .map_err(|error| Error::new(format!("{file}: {error}")))?;
        let tags =
            dx_sdlang::parse(&text).map_err(|error| Error::new(format!("{file}: {error}")))?;
        recipes.push((file.clone(), tags));
    }
    let (manifest, unmoved) = manifest(&recipes)?;
    Ok(Imported {
        extra: code::state(request, |_| Some(STATE), STATE)?,
        manifest,
        unmoved,
        ..Imported::default()
    })
}

fn manifest(recipes: &[(String, Vec<Tag>)]) -> Result<(String, Vec<Unmoved>), Error> {
    let own: BTreeSet<&str> = recipes
        .iter()
        .flat_map(|(_, tags)| named(tags, "name"))
        .collect();
    let mut projects: Vec<(String, Project)> = recipes
        .iter()
        .map(|(file, tags)| {
            let mut project = Project::default();
            packages(tags, &own, &mut project);
            if !file.contains('/') {
                dropped(tags, &mut project);
            }
            (file.clone(), project)
        })
        .collect();
    let needed: BTreeSet<String> = projects
        .iter()
        .flat_map(|(_, project)| &project.packages)
        .filter(|package| package.options.is_empty())
        .map(|package| package.name.clone())
        .collect();
    for (_, project) in &mut projects {
        project
            .packages
            .retain(|package| package.options.is_empty() || !needed.contains(&package.name));
    }
    let (packages, unmoved) = code::merged(projects, Listed::Once);
    let mut recipe = Map::new();
    if let Some((_, tags)) = recipes.iter().find(|(file, _)| !file.contains('/')) {
        for &key in SETTINGS {
            if let Some(value) = named(tags, key).first() {
                let _new = recipe.insert(key.to_owned(), Value::from(*value));
            }
        }
        settings(tags, &mut recipe);
    }
    let dependencies: Map<String, Value> = packages
        .into_iter()
        .map(|package| {
            let version = Value::from(package.requirement);
            let value = if package.options.is_empty() {
                version
            } else {
                let mut fields: Map<String, Value> = package
                    .options
                    .into_iter()
                    .map(|flag| (flag, Value::from(true)))
                    .collect();
                let _new = fields.insert("version".to_owned(), version);
                Value::from(fields)
            };
            (package.name, value)
        })
        .collect();
    let _new = recipe.insert("dependencies".to_owned(), Value::from(dependencies));
    let text = serde_json::to_string_pretty(&recipe)
        .map_err(|error| Error::new(format!("dub.json: {error}")))?;
    Ok((format!("{text}\n"), unmoved))
}

fn settings(tags: &[Tag], recipe: &mut Map<String, Value>) {
    let mut lists: BTreeMap<String, Vec<&str>> = BTreeMap::new();
    for tag in tags {
        if !LISTS.contains(&tag.name.as_str()) || tag.values.is_empty() {
            continue;
        }
        let key = match tag.attributes.get("platform") {
            Some(platform) => format!("{}-{platform}", tag.name),
            None => tag.name.clone(),
        };
        lists
            .entry(key)
            .or_default()
            .extend(tag.values.iter().map(String::as_str));
    }
    for (key, values) in lists {
        let _new = recipe.insert(key, Value::from(values));
    }
    let picked: Map<String, Value> = tags
        .iter()
        .filter_map(sub_configuration)
        .map(|(package, pick)| (package.to_owned(), Value::from(pick)))
        .collect();
    if !picked.is_empty() {
        let _new = recipe.insert("subConfigurations".to_owned(), Value::from(picked));
    }
}

fn sub_configuration(tag: &Tag) -> Option<(&str, &str)> {
    match tag.values.as_slice() {
        [package, pick]
            if tag.name == SUB_CONFIGURATION && !tag.attributes.contains_key("platform") =>
        {
            Some((package, pick))
        }
        _ => None,
    }
}

fn dropped(tags: &[Tag], project: &mut Project) {
    for tag in tags {
        let name = tag.name.as_str();
        let kept = if BLOCKS.contains(&name) {
            tag.children
                .iter()
                .all(|child| matches!(child.name.as_str(), "dependency" | "name"))
        } else {
            name == "dependency"
                || SETTINGS.contains(&name)
                || LISTS.contains(&name)
                || DESCRIPTIVE.contains(&name)
                || sub_configuration(tag).is_some()
        };
        if !kept {
            let mut what = name.to_owned();
            for value in &tag.values {
                what.push(' ');
                what.push_str(value);
            }
            project.unmoved.push(Left {
                line: Some(tag.line),
                next: "add it to dub.json".to_owned(),
                what,
            });
        }
    }
}

fn named<'tags>(tags: &'tags [Tag], key: &str) -> Vec<&'tags str> {
    tags.iter()
        .filter(|tag| tag.name == key && !tag.attributes.contains_key("platform"))
        .flat_map(|tag| tag.values.iter().map(String::as_str))
        .collect()
}

fn packages(tags: &[Tag], own: &BTreeSet<&str>, project: &mut Project) {
    for tag in tags {
        if matches!(tag.name.as_str(), "configuration" | "subPackage") {
            packages(&tag.children, own, project);
        }
        let Some(name) = tag.values.first().filter(|_| tag.name == "dependency") else {
            continue;
        };
        let base = name.split(':').next().unwrap_or(name);
        if base.is_empty() || own.contains(base) {
            continue;
        }
        let (what, next) = match (
            tag.attributes.get("path"),
            tag.attributes.get("repository"),
            tag.attributes.get("version"),
        ) {
            (Some(path), _, _) => (
                format!("{name} at path {path}"),
                "add its `d_library` to `deps`",
            ),
            (_, Some(repository), _) => (
                format!("{name} from {}", without_login(repository)),
                "dx takes only packages of code.dlang.org; copy its sources into the repository",
            ),
            (_, _, None) => (
                format!("{name} without a version"),
                "add it to dub.json with a version",
            ),
            (_, _, Some(version)) if Range::parse(version).is_err() => (
                format!("{name} {version}"),
                "add it to dub.json with a released version",
            ),
            (_, _, Some(version)) => {
                let flags = [OPTIONAL, DEFAULT].into_iter().filter(|&flag| {
                    tag.attributes
                        .get(flag)
                        .is_some_and(|value| matches!(value.as_str(), "true" | "on"))
                });
                project.packages.push(Package {
                    line: Some(tag.line),
                    name: name.clone(),
                    options: flags.map(str::to_owned).collect(),
                    requirement: version.clone(),
                    ..Package::default()
                });
                continue;
            }
        };
        project.unmoved.push(Left {
            line: Some(tag.line),
            next: next.to_owned(),
            what,
        });
    }
}

#[must_use]
#[inline]
pub fn run_process(args: &[String]) -> i32 {
    dx_import::run_process("d_import", args, import)
}
