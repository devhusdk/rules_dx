use alloc::collections::{BTreeMap, BTreeSet};
use quality_plan_types::entry::RunnerError;
use quality_request::entry::{ClasspathJar, ClasspathRole, read_classpath_list, read_tool_list};
use quality_request::request::RequestTool;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

#[derive(Debug, Default)]
pub(crate) struct SourcePaths<'src> {
    execs: BTreeSet<&'src str>,
    rels: BTreeSet<&'src str>,
}

impl<'src> SourcePaths<'src> {
    pub(crate) fn has_rel(&self, rel: &str) -> bool {
        self.rels.contains(rel)
    }

    pub(crate) fn of(sources: &'src [(String, String)]) -> Self {
        Self {
            execs: sources.iter().map(|pair| pair.1.as_str()).collect(),
            rels: sources.iter().map(|pair| pair.0.as_str()).collect(),
        }
    }
}

fn jar_key(short_path: &str) -> String {
    let (dir, base) = short_path.rsplit_once('/').unwrap_or(("", short_path));
    let name = base.strip_prefix("header_").unwrap_or(base);
    let name = ["-hjar.jar", "-ijar.jar"]
        .iter()
        .find_map(|suffix| name.strip_suffix(suffix))
        .map_or_else(|| name.to_owned(), |stem| format!("{stem}.jar"));
    format!("{dir}/{name}")
}

pub(crate) fn auxiliary_classpath(tool_id: &str, jars: &[ClasspathJar]) -> Vec<(String, String)> {
    let of = |role: ClasspathRole| jars.iter().filter(move |jar| jar.role == role);
    let owned: BTreeSet<&str> = of(ClasspathRole::Owned)
        .map(|jar| jar.exec.as_str())
        .collect();
    let mut keys: BTreeSet<String> = BTreeSet::new();
    let mut owners: BTreeSet<&str> = BTreeSet::new();
    let mut auxiliary: BTreeMap<&str, &ClasspathJar> = BTreeMap::new();
    for jar in of(ClasspathRole::Owned).chain(of(ClasspathRole::Runtime)) {
        if jar.role == ClasspathRole::Runtime {
            if owned.contains(jar.exec.as_str()) {
                continue;
            }
            _ = auxiliary.insert(&jar.exec, jar);
        }
        _ = keys.insert(jar_key(&jar.short_path));
        if !jar.owner.is_empty() {
            _ = owners.insert(&jar.owner);
        }
    }
    for jar in of(ClasspathRole::Compile) {
        if owned.contains(jar.exec.as_str())
            || auxiliary.contains_key(jar.exec.as_str())
            || keys.contains(&jar_key(&jar.short_path))
            || (!jar.owner.is_empty() && owners.contains(jar.owner.as_str()))
        {
            continue;
        }
        let _unused = auxiliary.insert(&jar.exec, jar);
    }
    for jar in of(ClasspathRole::Extra) {
        if !owned.contains(jar.exec.as_str()) {
            let _unused = auxiliary.entry(&jar.exec).or_insert(jar);
        }
    }
    auxiliary
        .values()
        .copied()
        .chain(of(ClasspathRole::Fallback))
        .enumerate()
        .map(|(index, jar)| {
            let basename = jar
                .short_path
                .rsplit_once('/')
                .map_or(jar.short_path.as_str(), |(_, base)| base);
            (
                format!("dx-{tool_id}/aux/{index}-{basename}"),
                jar.exec.clone(),
            )
        })
        .collect()
}

pub(crate) fn dep_entries(
    tool_id: &str,
    entry: &RequestTool,
    sources: &SourcePaths<'_>,
    staged: &mut BTreeSet<String>,
) -> Result<Vec<(String, String)>, RunnerError> {
    let mut listed = Vec::new();
    for list in &entry.dep_lists {
        listed.extend(read_tool_list(tool_id, list)?);
    }
    let mut classpath = Vec::new();
    for list in &entry.classpath_lists {
        classpath.extend(read_classpath_list(tool_id, list)?);
    }
    listed.extend(auxiliary_classpath(tool_id, &classpath));
    let mut dep_execs: BTreeSet<String> = BTreeSet::new();
    let mut out = Vec::new();
    for (rel, exec) in listed {
        if sources.rels.contains(rel.as_str())
            || sources.execs.contains(exec.as_str())
            || dep_execs.contains(&exec)
            || !staged.insert(rel.clone())
        {
            continue;
        }
        let _unused = dep_execs.insert(exec.clone());
        out.push((rel, exec));
    }
    Ok(out)
}

pub(crate) fn site_packages(dir: PathBuf) -> PathBuf {
    let lib = dir.join("lib");
    if let Ok(entries) = fs::read_dir(&lib) {
        let mut found: Vec<PathBuf> = entries
            .filter_map(Result::ok)
            .map(|entry| entry.path().join("site-packages"))
            .filter(|path| path.is_dir())
            .collect();
        found.sort();
        if let Some(first) = found.into_iter().next() {
            return first;
        }
    }
    dir
}

pub(crate) fn stage_tool_file(
    tool_id: &str,
    rel: &str,
    exec: &str,
    out: &mut Vec<(String, Vec<u8>)>,
) -> Result<(), RunnerError> {
    let unreadable = |error: io::Error| RunnerError::UnreadableToolFile {
        detail: error.to_string(),
        rel: rel.to_owned(),
        tool: tool_id.to_owned(),
    };
    for (name, file) in dx_tool_sys::tree::files_as(rel, Path::new(exec)).map_err(unreadable)? {
        out.push((name, fs::read(file).map_err(unreadable)?));
    }
    Ok(())
}

#[cfg(test)]
#[path = "entry_tests.rs"]
mod tests;
