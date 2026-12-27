extern crate alloc;

mod lock;
mod manifest;
mod merge;
mod sources;

use alloc::collections::BTreeMap;
use dx_import::code::{self, Project};
use dx_import::{Imported, Request, Unmoved};
use dx_lock::Error;
use merge::Merged;
use std::path::PathBuf;

const MANIFEST: &str = "pyproject.toml";

#[derive(Debug, Default)]
pub struct Tools {
    pub driver: PathBuf,
    pub uv: PathBuf,
    pub uv_args: Vec<String>,
}

#[inline]
pub fn import(tools: &Tools, request: &Request) -> Result<Imported, Error> {
    let base = manifest::base(request)?;
    let (files, mut unmoved) = sources::chosen(request);
    let (projects, failed) = read(tools, request, files)?;
    unmoved.extend(failed);
    let (mut merged, left) = Merged::new(projects);
    unmoved.extend(left);
    if merged.is_empty() {
        return Ok(Imported {
            unmoved,
            ..Imported::default()
        });
    }
    let mut manifest = manifest::text(base.clone(), &merged)?;
    let mut locked = lock::uv_lock(tools, &merged, &manifest);
    if locked.as_ref().is_err_and(lock::has_no_solution) {
        merged.only_this_python = true;
        let narrow = manifest::text(base, &merged)?;
        if let Ok(lock) = lock::uv_lock(tools, &merged, &narrow) {
            unmoved.push(Unmoved {
                file: MANIFEST.to_owned(),
                line: None,
                next: format!(
                    "no versions of the packages fit there; dx runs Python {}",
                    merged.python_version
                ),
                what: format!("Python versions after {}", merged.python_version),
            });
            manifest = narrow;
            locked = Ok(lock);
        }
    }
    let extra = match locked {
        Ok(lock) => lock
            .map(|text| (lock::FILE.to_owned(), text))
            .into_iter()
            .collect(),
        Err(_) if merged.locked.is_empty() => BTreeMap::new(),
        Err(error) => {
            unmoved.push(Unmoved {
                file: MANIFEST.to_owned(),
                line: None,
                next: format!(
                    "dx locks the newest ones that fit; uv said: {}",
                    lock::reason(&error)
                ),
                what: "the versions of the old lock".to_owned(),
            });
            BTreeMap::new()
        }
    };
    Ok(Imported {
        extra,
        manifest,
        unmoved,
        ..Imported::default()
    })
}

type Read = (Vec<(String, Project)>, Vec<Unmoved>);

fn read(tools: &Tools, request: &Request, files: Vec<String>) -> Result<Read, Error> {
    let mut projects = Vec::new();
    let mut failures = Vec::new();
    for file in files {
        let one = Request {
            files: vec![file.clone()],
            root: request.root.clone(),
        };
        match code::driver(&one, &tools.driver) {
            Ok(read) => projects.extend(read),
            Err(error) => failures.push((file, error.to_string())),
        }
    }
    if projects.is_empty() && !failures.is_empty() {
        let reasons: Vec<String> = failures.into_iter().map(|(_, reason)| reason).collect();
        return Err(Error::new(reasons.join("\n")));
    }
    let unread = failures.into_iter().map(|(file, reason)| Unmoved {
        line: None,
        next: "add its packages by hand".to_owned(),
        what: format!("the file could not be read: {reason}"),
        file,
    });
    Ok((projects, unread.collect()))
}

#[must_use]
#[inline]
pub fn run_process(args: &[String]) -> i32 {
    dx_lock::with_tools(
        "python_import",
        ["--driver", "--uv"],
        args,
        |[driver, uv], rest| {
            let tools = Tools {
                driver,
                uv,
                uv_args: Vec::new(),
            };
            dx_import::run_process("python_import", rest, |request| import(&tools, request))
        },
    )
}
