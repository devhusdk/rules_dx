mod conan;
mod modules;
mod vcpkg;
mod version;

use dx_import::{Imported, Request, Unmoved};
use dx_lock::{Download, Error, HttpFetch};
use modules::Module;
use std::collections::BTreeMap;
use std::fs;
use version::{Want, compare, pick, upstream};

const NOT_LISTED: &str = "the Bazel Central Registry does not have it; build it with cmake_library or another rule of @rules_dx//cc:defs.bzl";

#[derive(Clone, Debug)]
struct Wish {
    file: String,
    line: Option<u32>,
    name: String,
    shown: String,
    want: Want,
}

impl Wish {
    fn left(&self, next: String) -> Unmoved {
        Unmoved {
            file: self.file.clone(),
            line: self.line,
            next,
            what: self.shown.clone(),
        }
    }
}

#[derive(Default)]
struct Found {
    unmoved: Vec<Unmoved>,
    wishes: Vec<Wish>,
}

impl Found {
    fn leave(&mut self, file: &str, line: Option<u32>, what: String, next: &str) {
        self.unmoved.push(Unmoved {
            file: file.to_owned(),
            line,
            next: next.to_owned(),
            what,
        });
    }
}

fn choose(module: &Module, wishes: Vec<Wish>, unmoved: &mut Vec<Unmoved>) -> Option<String> {
    let is_fixed = wishes.iter().any(|wish| wish.want != Want::Newest);
    let mut picks = Vec::new();
    for wish in wishes {
        if is_fixed && wish.want == Want::Newest {
            continue;
        }
        picks.push((pick(&module.versions, &wish.want)?, wish));
    }
    let version = picks
        .iter()
        .map(|(picked, _)| picked.version.clone())
        .max_by(|left, right| dx_module_bazel::compare_module_versions(left, right))?;
    for (picked, wish) in &picks {
        if compare(&picked.version, &version).is_ne() {
            unmoved.push(wish.left(format!(
                "MODULE.bazel has {}, which another entry asks for",
                upstream(&version)
            )));
        } else if !picked.is_asked {
            unmoved.push(wish.left(format!(
                "the Bazel Central Registry does not have that version, so MODULE.bazel has {}",
                upstream(&version)
            )));
        }
    }
    Some(version)
}

#[inline]
pub fn import(request: &Request, download: &dyn Download) -> Result<Imported, Error> {
    let mut found = Found::default();
    for file in &request.files {
        let path = request.root.join(file);
        let read = |name: &str| {
            fs::read_to_string(path.with_file_name(name))
                .map_err(|error| Error::new(format!("{file}: {error}")))
        };
        let beside = |name: &str| path.with_file_name(name).is_file();
        let name = file
            .rsplit_once('/')
            .map_or(file.as_str(), |(_, name)| name);
        match name {
            "vcpkg.json" if beside("portfile.cmake") => {}
            "vcpkg.json" => vcpkg::read(&mut found, &path, file, &read(name)?, download)?,
            _ if file.split('/').any(|dir| dir == "test_package") => {}
            _ => {
                let lock = if beside("conan.lock") {
                    conan::locked(&read("conan.lock")?)
                        .map_err(|error| Error::new(format!("{file}: conan.lock: {error}")))?
                } else {
                    BTreeMap::new()
                };
                if name == "conanfile.py" {
                    conan::recipe(&mut found, file, &read(name)?, &lock)?;
                } else {
                    conan::list(&mut found, file, &read(name)?, &lock);
                }
            }
        }
    }
    let mut packages: BTreeMap<String, Vec<Wish>> = BTreeMap::new();
    for wish in found.wishes {
        packages.entry(wish.name.clone()).or_default().push(wish);
    }
    let mut unmoved = found.unmoved;
    let mut wanted: BTreeMap<String, (Module, Vec<Wish>)> = BTreeMap::new();
    for (name, wishes) in packages {
        let Some(module) = modules::find(&name, download)? else {
            unmoved.extend(wishes.iter().map(|wish| wish.left(NOT_LISTED.to_owned())));
            continue;
        };
        wanted
            .entry(module.name.clone())
            .or_insert_with(|| (module, Vec::new()))
            .1
            .extend(wishes);
    }
    let mut chosen = BTreeMap::new();
    for (name, (module, wishes)) in wanted {
        if let Some(version) = choose(&module, wishes, &mut unmoved) {
            drop(chosen.insert(name, version));
        }
    }
    Ok(Imported {
        modules: chosen,
        unmoved,
        ..Imported::default()
    })
}

#[inline]
#[must_use]
pub fn run_process(args: &[String]) -> i32 {
    dx_import::run_process("cc_import", args, |request| {
        import(request, &HttpFetch::new())
    })
}
