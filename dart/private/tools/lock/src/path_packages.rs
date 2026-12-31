use std::collections::BTreeSet;
use std::path::{Component, Path, PathBuf};

use dx_lock::{Error, MarkedSet, Scratch};
use yaml_serde::Value as Yaml;

const SECTIONS: [&str; 3] = ["dependencies", "dev_dependencies", "dependency_overrides"];

pub(super) fn stage(set: &MarkedSet, scratch: &Scratch) -> Result<PathBuf, Error> {
    let start = joined(Path::new(""), &set.dir);
    let folders = reachable(set, &start)?;
    if folders.len() == 1 {
        return Ok(scratch.set().to_path_buf());
    }
    let mut ancestor = start.clone();
    for folder in &folders {
        while !folder.starts_with(&ancestor) && ancestor.pop() {}
    }
    let tree = scratch.set().join("tree");
    let staged = |folder: &Path| {
        folder
            .strip_prefix(&ancestor)
            .map(|rel| tree.join(rel))
            .map_err(|_outside| Error::new(format!("{} is on another drive", folder.display())))
    };
    for folder in folders.iter().filter(|folder| **folder != start) {
        copy(
            &folder.join(&set.manifest),
            &staged(folder)?.join(&set.manifest),
        )?;
    }
    let work = staged(&start)?;
    for name in [&set.manifest, &set.lock] {
        let from = scratch.set().join(name);
        if from.is_file() {
            copy(&from, &work.join(name))?;
        }
    }
    Ok(work)
}

pub(super) fn copy(from: &Path, to: &Path) -> Result<(), Error> {
    let failed = |error: std::io::Error| Error::new(format!("{}: {error}", from.display()));
    let bytes = std::fs::read(from).map_err(failed)?;
    if let Some(parent) = to.parent() {
        std::fs::create_dir_all(parent).map_err(failed)?;
    }
    dx_atomic_fs::write_scratch(to, &bytes).map_err(failed)
}

fn reachable(set: &MarkedSet, start: &Path) -> Result<BTreeSet<PathBuf>, Error> {
    let mut found = BTreeSet::from([start.to_path_buf()]);
    let mut queue = vec![start.to_path_buf()];
    while let Some(folder) = queue.pop() {
        for path in path_dependencies(&folder.join(&set.manifest))? {
            let next = joined(&folder, &path);
            if next.join(&set.manifest).is_file() && found.insert(next.clone()) {
                queue.push(next);
            }
        }
    }
    Ok(found)
}

fn path_dependencies(manifest: &Path) -> Result<Vec<PathBuf>, Error> {
    let text = std::fs::read_to_string(manifest)
        .map_err(|error| Error::new(format!("{}: {error}", manifest.display())))?;
    let Ok(root) = yaml_serde::from_str::<Yaml>(&text) else {
        return Ok(Vec::new());
    };
    Ok(SECTIONS
        .iter()
        .filter_map(|section| root.get(section)?.as_mapping())
        .flat_map(|packages| packages.iter())
        .filter_map(|(_name, package)| package.get("path")?.as_str())
        .map(PathBuf::from)
        .filter(|path| path.is_relative())
        .collect())
}

fn joined(base: &Path, rel: &Path) -> PathBuf {
    let mut joined = base.to_path_buf();
    for part in rel.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => {
                let _at_root = joined.pop();
            }
            Component::Prefix(_) | Component::RootDir | Component::Normal(_) => joined.push(part),
        }
    }
    joined
}
