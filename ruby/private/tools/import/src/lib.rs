extern crate alloc;

use alloc::collections::{BTreeMap, BTreeSet};
use dx_gemfile::Gemfile;
use dx_import::code::{self, Listed, Package, Project};
use dx_import::{Imported, Request};
use dx_lock::Error;
use std::path::Path;

#[inline]
pub fn import(ruby: &Path, request: &Request) -> Result<Imported, Error> {
    let (manifest, unmoved) = manifest(code::driver(request, ruby, &[&request.root])?)?;
    let state = |file: &str| match file {
        "Gemfile" => Some("Gemfile.lock"),
        "gems.rb" => Some("gems.locked"),
        _ => None,
    };
    Ok(Imported {
        extra: code::state(request, state, "Gemfile.lock")?,
        manifest,
        unmoved,
        ..Imported::default()
    })
}

fn manifest(projects: Vec<(String, Project)>) -> Result<(String, Vec<dx_import::Unmoved>), Error> {
    let (packages, unmoved) = code::merged(projects, Listed::Once);
    let mut blocks: BTreeMap<&BTreeSet<String>, Vec<&Package>> = BTreeMap::new();
    for package in &packages {
        blocks.entry(&package.groups).or_default().push(package);
    }
    let mut lines = vec![Gemfile::TEMPLATE.to_owned()];
    for (groups, listed) in blocks {
        lines.push("\n".to_owned());
        if groups.is_empty() {
            lines.extend(
                listed
                    .into_iter()
                    .map(|package| format!("{}\n", gem(package))),
            );
            continue;
        }
        let names: Vec<String> = groups.iter().map(|group| symbol(group)).collect();
        lines.push(format!("group {} do\n", names.join(", ")));
        lines.extend(
            listed
                .into_iter()
                .map(|package| format!("  {}\n", gem(package))),
        );
        lines.push("end\n".to_owned());
    }
    Ok((code::checked(&Gemfile, lines.concat())?, unmoved))
}

fn symbol(group: &str) -> String {
    if group
        .chars()
        .all(|ch| ch.is_ascii_alphanumeric() || ch == '_')
    {
        format!(":{group}")
    } else {
        format!("{group:?}")
    }
}

fn gem(package: &Package) -> String {
    let mut parts = vec![format!("gem {:?}", package.name)];
    parts.extend(
        package
            .requirement
            .split(", ")
            .filter(|part| !part.is_empty())
            .map(|part| format!("{part:?}")),
    );
    parts.extend_from_slice(&package.options);
    parts.join(", ")
}

#[must_use]
#[inline]
pub fn run_process(args: &[String]) -> i32 {
    dx_lock::with_tools("ruby_import", ["--ruby"], args, |[ruby], rest| {
        dx_import::run_process("ruby_import", rest, |request| import(&ruby, request))
    })
}
