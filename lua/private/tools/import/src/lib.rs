extern crate alloc;

use alloc::collections::BTreeMap;
use dx_import::code::{self, Listed, Project};
use dx_import::{Imported, Request, Unmoved};
use dx_lock::Error;
use dx_rockspec::Rockspec;
use std::path::Path;

const HEAD: &[&str] = &[
    "rockspec_format",
    "package",
    "version",
    "source",
    "description",
    "supported_platforms",
];
const LISTS: &[&str] = &["dependencies", "build_dependencies", "test_dependencies"];

#[inline]
pub fn import(lua: &Path, request: &Request) -> Result<Imported, Error> {
    let (manifest, unmoved) = manifest(code::driver(request, lua, &[])?)?;
    Ok(Imported {
        manifest,
        unmoved,
        ..Imported::default()
    })
}

fn manifest(mut projects: Vec<(String, Project)>) -> Result<(String, Vec<Unmoved>), Error> {
    projects.sort_by_key(|(file, _)| file.contains('/'));
    let mut settings = BTreeMap::new();
    let mut others = Vec::new();
    for (at, (file, project)) in projects.iter_mut().enumerate() {
        let own = core::mem::take(&mut project.settings);
        if at == 0 {
            settings = own;
        } else {
            others.push(Unmoved {
                file: file.clone(),
                line: None,
                next: "copy the fields that you still need by hand".to_owned(),
                what: "the source, the description and the build of this rock".to_owned(),
            });
        }
    }
    let (packages, mut unmoved) = code::merged(projects, Listed::PerGroup);
    unmoved.extend(others);
    let mut listed: BTreeMap<(&str, &str), Vec<String>> = BTreeMap::new();
    for package in &packages {
        for group in &package.groups {
            let (list, platform) = group.split_once(' ').unwrap_or((group, ""));
            let rock = format!("{} {}", package.name, package.requirement);
            listed
                .entry((list, platform))
                .or_default()
                .push(format!("{:?}", rock.trim_end()));
        }
    }
    let mut lines = Vec::new();
    for &name in HEAD {
        if let Some(value) = settings.remove(name) {
            lines.push(format!("{name} = {value}\n"));
        }
    }
    for &name in LISTS {
        let held: Vec<_> = listed
            .iter()
            .filter(|((list, _), _)| *list == name)
            .map(|((_, platform), rocks)| (*platform, rocks))
            .collect();
        if held.is_empty() {
            continue;
        }
        lines.push(format!("{name} = {{\n"));
        let plain = held.iter().filter(|(platform, _)| platform.is_empty());
        lines.extend(plain.flat_map(|(_, rocks)| rocks.iter().map(|rock| format!("  {rock},\n"))));
        let tied: Vec<String> = held
            .iter()
            .filter(|(platform, _)| !platform.is_empty())
            .map(|(platform, rocks)| format!("    {platform} = {{ {} }},\n", rocks.join(", ")))
            .collect();
        if !tied.is_empty() {
            lines.push(format!("  platforms = {{\n{}  }},\n", tied.concat()));
        }
        lines.push("}\n".to_owned());
    }
    lines.extend(
        settings
            .iter()
            .map(|(name, value)| format!("{name} = {value}\n")),
    );
    Ok((code::checked(&Rockspec, lines.concat())?, unmoved))
}

#[must_use]
#[inline]
pub fn run_process(args: &[String]) -> i32 {
    dx_lock::with_tools("lua_import", ["--lua"], args, |[lua], rest| {
        dx_import::run_process("lua_import", rest, |request| import(&lua, request))
    })
}
