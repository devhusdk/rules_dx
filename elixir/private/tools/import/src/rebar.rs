use alloc::collections::{BTreeMap, BTreeSet};
use dx_import::Unmoved;
use dx_import::code::{Left, Package, Project};
use dx_lock::Error;
use dx_lockfiles::beam_terms::{Term, erlang, option};
use dx_mix_exs::MixExs;
use std::fs;
use std::io;
use std::path::Path;

const PACKAGE: &str = "the package ";
const APP_SOURCE: &str = ".app.src";
const CONFIG: &str = "rebar.config";
const GIT: &str = "git: ";
const GITHUB: &[&str] = &[
    "https://github.com/",
    "http://github.com/",
    "git://github.com/",
    "ssh://git@github.com/",
    "git@github.com:",
];
const LOCK: &str = "rebar.lock";
const PLUGINS: &[&str] = &["plugins", "project_plugins"];
const SCRIPT: &str = "rebar.config.script";
const ESCRIPT_SETTINGS: &[&str] = &["escript_emu_args", "escript_main_app", "escript_name"];
const SETTINGS_IN_USE: &[&str] = &["deps", "erl_opts", "plugins", "profiles", "project_plugins"];

pub(crate) fn is_config(file: &str) -> bool {
    file == CONFIG || file.ends_with("/rebar.config")
}

fn terms(root: &Path, file: &str) -> Result<Option<Vec<Term>>, Error> {
    let failed = |error: &dyn core::fmt::Display| Error::new(format!("{file}: {error}"));
    match fs::read_to_string(root.join(file)) {
        Ok(text) => erlang(&text).map(Some).map_err(|error| failed(&error)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(failed(&error)),
    }
}

pub(crate) fn is_package(what: &str) -> bool {
    what.starts_with(PACKAGE)
}

fn folder(file: &str) -> &str {
    file.strip_suffix(CONFIG).unwrap_or_default()
}

fn list<'term>(config: &'term [Term], key: &str) -> &'term [Term] {
    option(config, key)
        .and_then(Term::items)
        .unwrap_or_default()
}

pub(crate) fn project(root: &Path, file: &str) -> Result<Project, Error> {
    let config = terms(root, file)?.unwrap_or_default();
    let mut project = Project::default();
    let mut settings = BTreeSet::new();
    for (key, _) in config.iter().filter_map(pair) {
        if !SETTINGS_IN_USE.contains(&key) && !ESCRIPT_SETTINGS.contains(&key) {
            let _new = settings.insert(key.to_owned());
        }
    }
    read(&config, None, &mut project);
    for (name, value) in list(&config, "profiles").iter().filter_map(pair) {
        let profile = value.items().unwrap_or_default();
        read(profile, Some(name), &mut project);
        for (key, _) in profile.iter().filter_map(pair) {
            if !SETTINGS_IN_USE.contains(&key) {
                let _new = settings.insert(format!("{name}.{key}"));
            }
        }
    }
    if !settings.is_empty() {
        project.unmoved.push(Left {
            line: None,
            next: "rebar.config keeps them, and dx generate reads only erl_opts and the escript settings there".to_owned(),
            what: format!(
                "the settings {}",
                settings.into_iter().collect::<Vec<_>>().join(", ")
            ),
        });
    }
    if root.join(folder(file)).join(SCRIPT).exists() {
        project.unmoved.push(Left {
            line: None,
            next: "add the packages that it adds or changes by hand".to_owned(),
            what: format!("the code in {}{SCRIPT}", folder(file)),
        });
    }
    let (name, version) = application(root, file)?;
    let (app, module) = MixExs::names(&name);
    project.settings = [
        ("app", format!(":{app}")),
        ("defmodule", module),
        ("version", format!("{version:?}")),
    ]
    .map(|(key, value)| (key.to_owned(), value))
    .into();
    Ok(project)
}

fn pair(term: &Term) -> Option<(&str, &Term)> {
    match term.items() {
        Some([name, value]) => Some((name.text()?, value)),
        _ => None,
    }
}

fn read(config: &[Term], profile: Option<&str>, project: &mut Project) {
    for dependency in list(config, "deps") {
        match package(dependency) {
            Ok(mut package) => {
                package.groups = profile.map(str::to_owned).into_iter().collect();
                project.packages.push(package);
            }
            Err(left) => project.unmoved.push(left),
        }
    }
    for plugin in PLUGINS.iter().flat_map(|key| list(config, key)) {
        project.unmoved.push(Left {
            line: None,
            next: "dx runs no rebar3 plugins".to_owned(),
            what: format!("the rebar3 plugin {}", name_of(plugin)),
        });
    }
}

fn name_of(entry: &Term) -> &str {
    entry
        .text()
        .or_else(|| entry.items()?.first()?.text())
        .unwrap_or_default()
}

fn package(entry: &Term) -> Result<Package, Left> {
    let name = name_of(entry);
    let left = |next: &str| Left {
        line: None,
        next: next.to_owned(),
        what: format!("{PACKAGE}{name}"),
    };
    let rest = match entry {
        Term::Tuple(items) => items.get(1..).unwrap_or_default(),
        Term::Atom(_) | Term::List(_) | Term::Map(_) | Term::Text(_) => &[],
    };
    let (requirement, source) = match rest {
        [Term::Text(requirement), source @ ..] => (requirement.as_str(), source.first()),
        [source, ..] => ("", Some(source)),
        [] => ("", None),
    };
    let mut package = Package {
        name: name.to_owned(),
        requirement: mix_requirement(requirement),
        ..Package::default()
    };
    match source.map(|source| source.items().unwrap_or_default()) {
        None | Some([]) => {}
        Some([kind, own, ..]) if kind.text() == Some("pkg") => {
            package.options = own
                .text()
                .filter(|own| *own != name)
                .map(|own| format!("hex: :{own}"))
                .into_iter()
                .collect();
        }
        Some([kind, url, reference @ ..]) if kind.text() == Some("git") => {
            if let Some(git) = github(url, reference.first()) {
                package.requirement = git;
                return Ok(package);
            }
            let version = reference
                .first()
                .and_then(tagged_version)
                .unwrap_or("<version>");
            return Err(left(&format!(
                "{}. If Hex has {name}, check yourself that it is the same code. To use it, add {{:{name}, \"{version}\"}} to mix.exs. When dx wrote no mix.exs, write {{{name}, \"{version}\"}} in rebar.config and run dx init --apply again",
                outside("git")
            )));
        }
        Some([kind, ..]) => return Err(left(&outside(kind.text().unwrap_or_default()))),
    }
    if name.is_empty() {
        return Err(left("dx can't read its name"));
    }
    Ok(package)
}

fn outside(kind: &str) -> String {
    let kind = if kind == "git_subdir" { "git" } else { kind };
    format!(
        "it comes from {kind}, and dx takes only packages from Hex and whole repositories from github.com"
    )
}

fn github(url: &Term, reference: Option<&Term>) -> Option<String> {
    let url = url.text()?;
    let path = GITHUB
        .iter()
        .find_map(|host| url.strip_prefix(host))?
        .trim_end_matches('/')
        .trim_end_matches(".git");
    let (owner, repository) = path.split_once('/')?;
    if owner.is_empty() || repository.is_empty() || repository.contains('/') {
        return None;
    }
    let at = format!("{GIT}\"https://github.com/{path}\"");
    let (key, value) = match reference {
        None => return Some(at),
        Some(term) => match pair(term) {
            Some((key @ ("branch" | "ref" | "tag"), value)) => (key, value.text()?),
            Some(_) => return None,
            None => ("ref", term.text()?),
        },
    };
    Some(if value.is_empty() {
        at
    } else {
        format!("{at}, {key}: {value:?}")
    })
}

pub(crate) fn git_packages(projects: &[(String, Project)]) -> BTreeMap<String, String> {
    projects
        .iter()
        .flat_map(|(_, project)| &project.packages)
        .filter_map(|package| {
            let git = package.requirement.strip_prefix(GIT)?;
            Some((package.name.clone(), git.to_owned()))
        })
        .collect()
}

fn git_line(name: &str, git: &str, commit: &str) -> String {
    let (url, asked) = git.split_once(", ").unwrap_or((git, ""));
    format!("  {name:?}: {{:git, {url}, {commit:?}, [{asked}]}},\n")
}

fn tagged_version(reference: &Term) -> Option<&str> {
    let tag = match pair(reference) {
        Some(("tag", tag)) => tag.text()?,
        Some(_) => return None,
        None => reference.text()?,
    };
    let version = tag.strip_prefix('v').unwrap_or(tag);
    let (numbers, _) = version.split_once(['-', '+']).unwrap_or((version, ""));
    (is_plain(numbers) && numbers.split('.').count() == 3).then_some(version)
}

fn mix_requirement(requirement: &str) -> String {
    let mut operator = "";
    requirement
        .split_whitespace()
        .map(|word| {
            let version = word.trim_start_matches(['~', '>', '<', '=', '!']);
            let own = word.strip_suffix(version).unwrap_or_default();
            if !own.is_empty() {
                operator = own;
            }
            if version.is_empty() {
                return word.to_owned();
            }
            let parts = if operator == "~>" { 2 } else { 3 };
            operator = "";
            format!("{own}{}", padded(version, parts))
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn padded(version: &str, parts: usize) -> String {
    let missing = if is_plain(version) {
        parts.saturating_sub(version.split('.').count())
    } else {
        0
    };
    format!("{version}{}", ".0".repeat(missing))
}

fn is_plain(version: &str) -> bool {
    version
        .split('.')
        .all(|part| !part.is_empty() && part.chars().all(|ch| ch.is_ascii_digit()))
}

fn application(root: &Path, file: &str) -> Result<(String, String), Error> {
    let source = format!("{}src", folder(file));
    let failed = |error: io::Error| Error::new(format!("{source}: {error}"));
    let mut names = Vec::new();
    match fs::read_dir(root.join(&source)) {
        Ok(entries) => {
            for entry in entries {
                let name = entry.map_err(failed)?.file_name();
                names.extend(
                    name.to_str()
                        .and_then(|name| name.strip_suffix(APP_SOURCE))
                        .map(str::to_owned),
                );
            }
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(failed(error)),
    }
    let first = "0.1.0".to_owned();
    let Some(name) = names.into_iter().min() else {
        let directory = root.join(folder(file));
        let base = directory.file_name().unwrap_or_default();
        return Ok((base.to_string_lossy().into_owned(), first));
    };
    let described = terms(root, &format!("{source}/{name}{APP_SOURCE}"))?.unwrap_or_default();
    let written = described
        .first()
        .and_then(Term::items)
        .and_then(|application| option(application.get(2)?.items()?, "vsn"))
        .and_then(Term::text)
        .filter(|written| is_plain(written) && written.split('.').count() == 3)
        .map(str::to_owned);
    Ok((name, written.unwrap_or(first)))
}

pub(crate) fn lock(
    root: &Path,
    files: &[String],
    git: &BTreeMap<String, String>,
) -> Result<(Option<String>, Vec<Unmoved>), Error> {
    let mut found = Vec::new();
    for file in files {
        let path = format!("{}{LOCK}", folder(file));
        if let Some(terms) = terms(root, &path)? {
            found.push((path, terms));
        }
    }
    if let [(path, terms)] = found.as_slice() {
        return mix_lock(path, terms, git);
    }
    let left = found
        .into_iter()
        .map(|(file, _)| Unmoved {
            file,
            line: None,
            next: "one lock takes the place of all, and dx picks its versions from mix.exs"
                .to_owned(),
            what: "the locked versions".to_owned(),
        })
        .collect();
    Ok((None, left))
}

fn mix_lock(
    path: &str,
    terms: &[Term],
    git: &BTreeMap<String, String>,
) -> Result<(Option<String>, Vec<Unmoved>), Error> {
    let entries = match terms.first() {
        None => &[][..],
        Some(Term::Tuple(items)) => match items.as_slice() {
            [Term::Text(_), Term::List(entries)] => entries,
            _ => return Err(Error::new(format!("{path}: dx can't read this lock"))),
        },
        Some(Term::List(entries)) => entries,
        Some(Term::Atom(_) | Term::Map(_) | Term::Text(_)) => {
            return Err(Error::new(format!("{path}: dx can't read this lock")));
        }
    };
    let mut lines = Vec::new();
    let mut left = Vec::new();
    for entry in entries {
        let source = entry
            .items()
            .and_then(|items| items.get(1)?.items())
            .unwrap_or_default();
        if let [kind, name, version, ..] = source
            && kind.text() == Some("pkg")
        {
            lines.push(format!(
                "  {:?}: {{:hex, :{}, {:?}}},\n",
                name_of(entry),
                name.text().unwrap_or_default(),
                version.text().unwrap_or_default()
            ));
        } else if let [_, _, reference] = source
            && let Some(("ref", commit)) = pair(reference)
            && let Some(asked) = git.get(name_of(entry))
        {
            lines.push(git_line(
                name_of(entry),
                asked,
                commit.text().unwrap_or_default(),
            ));
        } else {
            let kind = source.first().and_then(Term::text);
            left.push(Unmoved {
                file: path.to_owned(),
                line: None,
                next: match source.get(1) {
                    Some(url) if kind == Some("git") && github(url, None).is_some() => {
                        "mix picks its commit again from the package that needs it".to_owned()
                    }
                    _ => outside(kind.unwrap_or("an unknown source")),
                },
                what: match source.last().and_then(pair) {
                    Some((part, locked)) => format!(
                        "the locked {part} {} of {}",
                        locked.text().unwrap_or_default(),
                        name_of(entry)
                    ),
                    None => format!("the locked version of {}", name_of(entry)),
                },
            });
        }
    }
    let lock = (!lines.is_empty()).then(|| format!("%{{\n{}}}\n", lines.concat()));
    Ok((lock, left))
}
