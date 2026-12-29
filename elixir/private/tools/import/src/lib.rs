extern crate alloc;

mod rebar;

use alloc::collections::BTreeMap;
use dx_import::code::{self, Listed, Package, Project};
use dx_import::{Imported, Request, Unmoved};
use dx_lock::Error;
use dx_mix_exs::MixExs;
use std::path::Path;

const STATE: &str = "mix.lock";
const HEAD: &[&str] = &["app", "version"];
const FUNCTION: &str = "def ";

#[inline]
pub fn import(elixir: &Path, request: &Request) -> Result<Imported, Error> {
    let (erlang, mix): (Vec<_>, Vec<_>) = request
        .files
        .iter()
        .cloned()
        .partition(|file| rebar::is_config(file));
    let mix = Request {
        files: mix,
        root: request.root.clone(),
    };
    let mut projects = code::driver(&mix, elixir, &[])?;
    for file in &erlang {
        projects.push((file.clone(), rebar::project(&request.root, file)?));
    }
    let git = rebar::git_packages(&projects);
    if mix.files.is_empty()
        && projects
            .iter()
            .all(|(_, project)| project.packages.is_empty())
    {
        let (_, mut unmoved) = code::merged(projects, Listed::Once);
        unmoved.retain(|left| rebar::is_package(&left.what));
        return Ok(Imported {
            unmoved,
            ..Imported::default()
        });
    }
    let (manifest, mut unmoved) = manifest(projects)?;
    let mut extra = code::state(&mix, |_| Some(STATE), STATE)?;
    for lock in extra.values_mut() {
        *lock = lock
            .split_inclusive('\n')
            .filter(|line| !line.contains(": {:git, ") || is_whole_from_github(line))
            .collect();
    }
    if mix.files.is_empty() {
        let (lock, left) = rebar::lock(&request.root, &erlang, &git)?;
        extra.extend(lock.map(|text| (STATE.to_owned(), text)));
        unmoved.extend(left);
    }
    Ok(Imported {
        extra,
        manifest,
        unmoved,
        ..Imported::default()
    })
}

fn is_whole_from_github(line: &str) -> bool {
    line.contains(": {:git, \"https://github.com/")
        && !["sparse: ", "subdir: ", "submodules: "]
            .iter()
            .any(|option| line.contains(option))
}

fn manifest(mut projects: Vec<(String, Project)>) -> Result<(String, Vec<Unmoved>), Error> {
    projects.sort_by_key(|(file, _)| file.contains('/'));
    let mut settings = BTreeMap::new();
    let mut others = Vec::new();
    for (at, (file, project)) in projects.iter_mut().enumerate() {
        let own = core::mem::take(&mut project.settings);
        if at == 0 {
            settings = own;
        } else if !own.is_empty() && !rebar::is_config(file) {
            others.push(Unmoved {
                file: file.clone(),
                line: None,
                next: "copy the settings that you still need by hand".to_owned(),
                what: "the settings of this project".to_owned(),
            });
        }
    }
    let (packages, mut unmoved) = code::merged(projects, Listed::Once);
    unmoved.extend(others);
    let module = settings.remove("defmodule").unwrap_or_default();
    let mut lines = vec![format!(
        "defmodule {module} do\n  use Mix.Project\n\n  def project do\n    [\n"
    )];
    let head = HEAD
        .iter()
        .filter_map(|&name| Some((name.to_owned(), settings.remove(name)?)))
        .collect::<Vec<_>>();
    let (functions, fields): (Vec<_>, Vec<_>) = settings
        .into_iter()
        .partition(|(name, _)| name.starts_with(FUNCTION));
    lines.extend(
        head.into_iter()
            .chain(fields)
            .map(|(name, value)| format!("      {name}: {},\n", indented(&value, "      "))),
    );
    lines.push("      deps: deps()\n    ]\n  end\n".to_owned());
    lines.extend(
        functions.iter().map(|(name, value)| {
            format!("\n  {name} do\n    {}\n  end\n", indented(value, "    "))
        }),
    );
    let listed: Vec<String> = packages.iter().map(package).collect();
    lines.push(if listed.is_empty() {
        "\n  defp deps do\n    []\n  end\nend\n".to_owned()
    } else {
        format!(
            "\n  defp deps do\n    [\n      {}\n    ]\n  end\nend\n",
            listed.join(",\n      ")
        )
    });
    Ok((code::checked(&MixExs, lines.concat())?, unmoved))
}

fn indented(value: &str, indent: &str) -> String {
    value.replace('\n', &format!("\n{indent}"))
}

fn package(package: &Package) -> String {
    let requirement = match package.requirement.as_str() {
        "" => format!("{:?}", MixExs::ANY_VERSION),
        git if git.starts_with("git: ") || git.starts_with("github: ") => git.to_owned(),
        requirement => format!("{requirement:?}"),
    };
    let mut parts = vec![format!(":{}", package.name), requirement];
    let groups: Vec<String> = package
        .groups
        .iter()
        .map(|group| format!(":{group}"))
        .collect();
    match groups.as_slice() {
        [] => {}
        [group] => parts.push(format!("only: {group}")),
        _ => parts.push(format!("only: [{}]", groups.join(", "))),
    }
    parts.extend(
        package
            .options
            .iter()
            .map(|option| indented(option, "      ")),
    );
    format!("{{{}}}", parts.join(", "))
}

#[must_use]
#[inline]
pub fn run_process(args: &[String]) -> i32 {
    dx_lock::with_tools("elixir_import", ["--elixir"], args, |[elixir], rest| {
        dx_import::run_process("elixir_import", rest, |request| import(&elixir, request))
    })
}
