extern crate alloc;

mod lock;
mod manifest;
mod merge;
mod sources;
mod split;

use alloc::collections::BTreeMap;
use dx_import::code::{self, Project};
use dx_import::{Imported, Request, Unmoved};
use dx_lock::Error;
use merge::Merged;
use std::path::PathBuf;
use toml_edit::DocumentMut;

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
    let (mut projects, failed) = read(tools, request, files)?;
    unmoved.extend(failed);
    sources::drop_constraint_files(&request.root, &mut projects);
    let (settings, kept) = Merged::settings(&mut projects);
    unmoved.extend(kept);
    let (merged, mut merge_notes) = settings.with(projects.clone());
    if merged.is_empty() {
        return Ok(Imported {
            unmoved,
            ..Imported::default()
        });
    }
    let mut fitted = fit(tools, &base, merged)?;
    if fitted.lock.as_ref().is_err_and(lock::has_no_solution) {
        let left = leave_unfit(tools, &base, &settings, &mut projects)?;
        if !left.is_empty() {
            unmoved.extend(left);
            let (rest, notes) = settings.with(projects.clone());
            if rest.is_empty() {
                return Ok(Imported {
                    unmoved,
                    ..Imported::default()
                });
            }
            fitted = fit(tools, &base, rest)?;
            merge_notes = notes;
        }
    }
    if excludes(tools, &base, &settings, &projects, &fitted) {
        match split::split(tools, &base, &settings, projects) {
            Ok(None) => {}
            Ok(Some((apart, notes))) => {
                let again = fit(tools, &base, apart)?;
                if again.lock.is_ok() {
                    fitted = again;
                    merge_notes = notes;
                }
            }
            Err(error) => fitted.lock = Err(error),
        }
    }
    unmoved.extend(merge_notes);
    unmoved.extend(fitted.unmoved);
    let extra = match fitted.lock {
        Ok(lock) => lock
            .map(|text| (lock::FILE.to_owned(), text))
            .into_iter()
            .collect(),
        Err(_) if fitted.merged.locked.is_empty() => BTreeMap::new(),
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
        manifest: fitted.manifest,
        unmoved,
        ..Imported::default()
    })
}

fn leave_unfit(
    tools: &Tools,
    base: &DocumentMut,
    settings: &Merged,
    projects: &mut sources::Files,
) -> Result<Vec<Unmoved>, Error> {
    let mut unfit = Vec::new();
    for (folder, files) in sources::by_folder(projects.clone()) {
        if !folder.is_empty()
            && sources::only_requirements(&files)
            && !split::fits(tools, base, settings.with_every_requirement(files.clone()))?
        {
            unfit.extend(files.into_iter().map(|(file, _)| file));
        }
    }
    projects.retain(|(file, _)| !unfit.contains(file));
    let version = &settings.python_version;
    Ok(unfit
        .into_iter()
        .map(|file| Unmoved {
            file,
            line: None,
            next: "add its packages by hand".to_owned(),
            what: format!("its packages, because no versions of them fit Python {version}"),
        })
        .collect())
}

fn excludes(
    tools: &Tools,
    base: &DocumentMut,
    settings: &Merged,
    projects: &[(String, Project)],
    fitted: &Fitted,
) -> bool {
    if fitted.lock.is_err() {
        return fitted.lock.as_ref().is_err_and(lock::has_no_solution);
    }
    let all = settings.with_every_requirement(projects.to_vec());
    all.asks_twice() && split::fits(tools, base, all).is_ok_and(|fits| !fits)
}

struct Fitted {
    lock: Result<Option<String>, Error>,
    manifest: String,
    merged: Merged,
    unmoved: Option<Unmoved>,
}

fn fit(tools: &Tools, base: &DocumentMut, mut merged: Merged) -> Result<Fitted, Error> {
    let manifest = manifest::text(base.clone(), &merged)?;
    let lock = lock::uv_lock(tools, &merged, &manifest);
    if lock.as_ref().is_err_and(lock::has_no_solution) {
        merged.only_this_python = true;
        let narrow = manifest::text(base.clone(), &merged)?;
        if let Ok(found) = lock::uv_lock(tools, &merged, &narrow) {
            let version = &merged.python_version;
            let unmoved = Some(Unmoved {
                file: MANIFEST.to_owned(),
                line: None,
                next: format!("no versions of the packages fit there; dx runs Python {version}"),
                what: format!("Python versions after {version}"),
            });
            return Ok(Fitted {
                lock: Ok(found),
                manifest: narrow,
                merged,
                unmoved,
            });
        }
    }
    Ok(Fitted {
        lock,
        manifest,
        merged,
        unmoved: None,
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
        match code::driver(&one, &tools.driver, &[]) {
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
