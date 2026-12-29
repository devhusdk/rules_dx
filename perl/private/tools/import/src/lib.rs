use dx_cpanfile::Cpanfile;
use dx_import::code::{self, Listed, Package, Project};
use dx_import::{Imported, Request, Unmoved};
use dx_lock::Error;
use std::path::Path;

const STATE: &str = "cpanfile.snapshot";

#[inline]
pub fn import(perl: &Path, request: &Request) -> Result<Imported, Error> {
    let (manifest, unmoved) = manifest(code::driver(request, perl, &[])?)?;
    Ok(Imported {
        extra: code::state(request, |_| Some(STATE), STATE)?,
        manifest,
        unmoved,
        ..Imported::default()
    })
}

fn manifest(projects: Vec<(String, Project)>) -> Result<(String, Vec<Unmoved>), Error> {
    let (packages, unmoved) = code::merged(projects, Listed::PerGroup);
    let mut placed: Vec<(&str, &str, &Package)> = packages
        .iter()
        .flat_map(|package| {
            package.groups.iter().filter_map(move |group| {
                let (phase, need) = group.split_once(' ')?;
                Some((if phase == "runtime" { "" } else { phase }, need, package))
            })
        })
        .collect();
    placed.sort_by_key(|(phase, need, package)| (*phase, *need, &package.name));
    let mut lines = vec![Cpanfile::TEMPLATE.to_owned()];
    if placed.first().is_some_and(|(phase, ..)| phase.is_empty()) {
        lines.push("\n".to_owned());
    }
    let mut open = "";
    for (phase, need, package) in placed {
        if phase != open {
            if !open.is_empty() {
                lines.push("};\n".to_owned());
            }
            lines.push(format!("\non '{phase}' => sub {{\n"));
            open = phase;
        }
        let indent = if open.is_empty() { "" } else { "    " };
        let version = if package.requirement.is_empty() {
            String::new()
        } else {
            format!(", '{}'", package.requirement)
        };
        lines.push(format!("{indent}{need} '{}'{version};\n", package.name));
    }
    if !open.is_empty() {
        lines.push("};\n".to_owned());
    }
    Ok((code::checked(&Cpanfile, lines.concat())?, unmoved))
}

#[must_use]
#[inline]
pub fn run_process(args: &[String]) -> i32 {
    dx_lock::with_tools("perl_import", ["--perl"], args, |[perl], rest| {
        dx_import::run_process("perl_import", rest, |request| import(&perl, request))
    })
}
