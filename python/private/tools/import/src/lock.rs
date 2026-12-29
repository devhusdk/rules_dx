use crate::merge::Merged;
use crate::{MANIFEST, Tools};
use dx_atomic_fs::write_scratch;
use dx_lock::{Error, RESOLVER_TIMEOUT, Scratch};
use std::env;
use std::fs;
use toml_edit::{ArrayOfTables, DocumentMut, InlineTable, Item, Table, value};

pub(crate) const FILE: &str = "uv.lock";

const PYPI: &str = "https://pypi.org/simple";

fn wanted(merged: &Merged) -> String {
    let url_of = |name: &String| Some(merged.indexes.get(name)?.url.as_str());
    let default = merged.default_index.as_ref().and_then(url_of);
    let mut packages = ArrayOfTables::new();
    for (name, version) in &merged.locked {
        let mut source = InlineTable::new();
        let index = merged.sources.get(name).and_then(url_of).or(default);
        let _registry = source.insert("registry", index.unwrap_or(PYPI).into());
        let mut package = Table::new();
        let _name = package.insert("name", value(name));
        let _version = package.insert("version", value(version));
        let _source = package.insert("source", value(source));
        packages.push(package);
    }
    let mut doc = DocumentMut::new();
    let _format = doc.insert("version", value(1));
    let _python = doc.insert("requires-python", value(merged.python_range()));
    let _packages = doc.insert("package", Item::ArrayOfTables(packages));
    doc.to_string()
}

pub(crate) fn uv_lock(
    tools: &Tools,
    merged: &Merged,
    manifest: &str,
) -> Result<Option<String>, Error> {
    if merged.locked.is_empty() && merged.packages.is_empty() {
        return Ok(None);
    }
    let failed = |error: std::io::Error| Error::new(error.to_string());
    let scratch = Scratch::new()?;
    let folder = scratch.set();
    write_scratch(&folder.join(MANIFEST), manifest.as_bytes()).map_err(failed)?;
    write_scratch(&folder.join(FILE), wanted(merged).as_bytes()).map_err(failed)?;
    let mut run = scratch.command(&tools.uv);
    let _args = run
        .args(["lock", "--no-config", "--no-cache", "--no-python-downloads"])
        .arg("--system-certs")
        .arg("--python")
        .arg(&merged.python)
        .args(&tools.uv_args)
        .env("PATH", env::var_os("PATH").unwrap_or_default())
        .envs(env::vars_os().filter(|(name, _)| {
            name.to_str()
                .is_some_and(|name| name.starts_with("UV_INDEX_"))
        }));
    let _stdout = Scratch::run(&mut run, RESOLVER_TIMEOUT)?;
    fs::read_to_string(folder.join(FILE))
        .map(Some)
        .map_err(failed)
}

pub(crate) fn has_no_solution(error: &Error) -> bool {
    reason(error).contains("No solution found")
}

pub(crate) fn reason(error: &Error) -> String {
    let text = error.to_string();
    let mut lines = text
        .lines()
        .skip_while(|line| !line.starts_with("error: ") && !line.trim_start().starts_with('×'))
        .map(|line| line.trim_start_matches(|c: char| !c.is_ascii_alphanumeric()))
        .map(|line| line.trim_start_matches("error: "))
        .take(2)
        .peekable();
    if lines.peek().is_none() {
        return text;
    }
    lines.collect::<Vec<_>>().join(" ")
}
