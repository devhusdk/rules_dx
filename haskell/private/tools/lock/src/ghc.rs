use alloc::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use dx_lock::Error;
use dx_path::host::host_filename;
use serde_json::Value;

const TARGET: &str = "\"target platform string\", \"";

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BootPackage {
    pub depends: Vec<String>,
    pub version: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Platform {
    pub packages: BTreeMap<String, BootPackage>,
    pub triple: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Ghc {
    pub platforms: BTreeMap<String, Platform>,
    pub version: String,
}

#[derive(Debug)]
pub struct GhcTree {
    bindist: PathBuf,
    root: PathBuf,
}

impl GhcTree {
    #[inline]
    #[must_use]
    pub fn bin(&self) -> PathBuf {
        self.root.join("bin")
    }

    #[inline]
    pub fn new(bindist: PathBuf, version: &str, root: PathBuf) -> Result<Self, Error> {
        let tree = Self { bindist, root };
        for dir in ["bin", "lib", "mingw"] {
            let path = tree.root.join(dir);
            fs::create_dir_all(&path).map_err(|error| failed(&path, &error))?;
        }
        for name in ["ghc", "ghc-pkg"] {
            let real = tree
                .bindist
                .join("bin")
                .join(host_filename(&format!("{name}-{version}")));
            let _bytes = fs::copy(&real, tree.bin().join(host_filename(name)))
                .map_err(|error| failed(&real, &error))?;
        }
        tree.link_libraries()?;
        Ok(tree)
    }

    fn link_libraries(&self) -> Result<(), Error> {
        let lib = self.bindist.join("lib");
        for entry in fs::read_dir(&lib).map_err(|error| failed(&lib, &error))? {
            let path = entry.map_err(|error| failed(&lib, &error))?.path();
            let Some(name) = path.file_name() else {
                continue;
            };
            if name == "settings" || name == "package.conf.d" {
                continue;
            }
            let copy = self.root.join("lib").join(name);
            if path.is_dir() {
                #[cfg(unix)]
                std::os::unix::fs::symlink(&path, copy).map_err(|error| failed(&path, &error))?;
            } else {
                let _bytes = fs::copy(&path, copy).map_err(|error| failed(&path, &error))?;
            }
        }
        Ok(())
    }

    #[inline]
    pub fn target(&self, platform: &Platform) -> Result<(), Error> {
        let source = self.bindist.join("lib").join("settings");
        let settings = fs::read_to_string(&source).map_err(|error| failed(&source, &error))?;
        let retargeted = target_settings(&settings, &platform.triple).ok_or_else(|| {
            Error::new(format!(
                "{} names no target platform string",
                source.display()
            ))
        })?;
        let lib = self.root.join("lib");
        let write = |path: PathBuf, text: &str| {
            dx_atomic_fs::write_scratch(&path, text.as_bytes())
                .map_err(|error| failed(&path, &error))
        };
        write(lib.join("settings"), &retargeted)?;
        let database = lib.join("package.conf.d");
        crate::remove_dir(&database)?;
        fs::create_dir_all(&database).map_err(|error| failed(&database, &error))?;
        for (id, conf) in package_confs(&platform.packages) {
            write(database.join(format!("{id}.conf")), &conf)?;
        }
        Ok(())
    }
}

fn failed(path: &Path, error: &io::Error) -> Error {
    Error::new(format!("{}: {error}", path.display()))
}

fn boot_package(value: &Value) -> Option<BootPackage> {
    Some(BootPackage {
        depends: value
            .get("depends")?
            .as_array()?
            .iter()
            .map(|name| name.as_str().map(str::to_owned))
            .collect::<Option<_>>()?,
        version: value.get("version")?.as_str()?.to_owned(),
    })
}

fn platform(value: &Value) -> Option<Platform> {
    Some(Platform {
        packages: value
            .get("packages")?
            .as_object()?
            .iter()
            .map(|(name, package)| Some((name.clone(), boot_package(package)?)))
            .collect::<Option<_>>()?,
        triple: value.get("triple")?.as_str()?.to_owned(),
    })
}

#[inline]
#[must_use]
pub fn locked_ghc(text: &str) -> Option<Ghc> {
    let value: Value = serde_json::from_str(text).ok()?;
    Some(Ghc {
        platforms: value
            .get("platforms")?
            .as_object()?
            .iter()
            .map(|(cell, found)| Some((cell.clone(), platform(found)?)))
            .collect::<Option<_>>()?,
        version: value.get("version")?.as_str()?.to_owned(),
    })
}

#[inline]
#[must_use]
pub fn boot_versions(platforms: &BTreeMap<String, Platform>) -> BTreeMap<String, String> {
    platforms
        .values()
        .flat_map(|platform| &platform.packages)
        .map(|(name, package)| (name.clone(), package.version.clone()))
        .collect()
}

#[inline]
#[must_use]
pub fn target_settings(settings: &str, triple: &str) -> Option<String> {
    let (head, rest) = settings.split_once(TARGET)?;
    let (_, tail) = rest.split_once('"')?;
    Some(format!("{head}{TARGET}{triple}\"{tail}"))
}

#[inline]
#[must_use]
pub fn package_confs(packages: &BTreeMap<String, BootPackage>) -> BTreeMap<String, String> {
    let ids: BTreeMap<&str, String> = packages
        .iter()
        .map(|(name, package)| (name.as_str(), format!("{name}-{}", package.version)))
        .collect();
    packages
        .iter()
        .filter_map(|(name, package)| {
            let id = ids.get(name.as_str())?;
            let depends = package
                .depends
                .iter()
                .filter_map(|dependency| ids.get(dependency.as_str()).map(String::as_str))
                .collect::<Vec<_>>()
                .join(" ");
            let version = &package.version;
            Some((
                id.clone(),
                format!(
                    "name: {name}\nversion: {version}\nid: {id}\nkey: {id}\ndepends: {depends}\n"
                ),
            ))
        })
        .collect()
}
