//! A fake resolver that reads a JSON registry and prints a lock resolution.

extern crate alloc;

use alloc::collections::{BTreeMap, BTreeSet};
use core::fmt::Write as _;
use std::env;
use std::fs;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::thread;

use serde_json::{Value, json};

/// Shared null for missing fields.
static NULL: Value = Value::Null;

/// Package names reachable from the roots.
fn closure(index: &Value, roots: &[String]) -> Result<BTreeSet<String>, String> {
    let mut found = BTreeSet::new();
    let mut pending = roots.to_vec();
    while let Some(name) = pending.pop() {
        let entry = field(index, "packages")
            .get(&name)
            .ok_or_else(|| format!("{name} is not in the registry"))?;
        if found.insert(name) {
            pending.extend(names(field(entry, "deps")));
        }
    }
    Ok(found)
}

/// Field of an object, or null.
fn field<'value>(value: &'value Value, key: &str) -> &'value Value {
    value.get(key).unwrap_or(&NULL)
}

/// Runs the fixture resolver.
fn main() -> ExitCode {
    let index = env::args().nth(1).unwrap_or_default();
    if index == "--hang" {
        park_forever();
    }
    match resolve(&index) {
        Ok(resolution) => {
            drop(writeln!(io::stdout(), "{resolution}"));
            ExitCode::SUCCESS
        }
        Err(error) => {
            drop(writeln!(io::stderr(), "fixture_resolver: {error}"));
            ExitCode::FAILURE
        }
    }
}

/// String entries of an array.
fn names(value: &Value) -> Vec<String> {
    value
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|name| name.as_str().map(str::to_owned))
        .collect()
}

/// Blocks forever.
fn park_forever() -> ! {
    loop {
        thread::park();
    }
}

/// Resolves the fixture lock from the index file.
fn resolve(index_path: &str) -> Result<String, String> {
    let cwd = env::current_dir().map_err(|error| error.to_string())?;
    let home = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
    for variable in [home, "XDG_CACHE_HOME", "XDG_CONFIG_HOME", "TMPDIR"] {
        drop(scratch_dir(variable, &cwd)?);
    }
    let read = |path: &Path| -> Result<Value, String> {
        let text =
            fs::read_to_string(path).map_err(|error| format!("{}: {error}", path.display()))?;
        serde_json::from_str(&text).map_err(|error| format!("{}: {error}", path.display()))
    };
    let index = read(Path::new(index_path))?;
    let manifest = read(&cwd.join("fixture.json"))?;
    let required = closure(&index, &names(field(&manifest, "require")))?;
    let dev = closure(&index, &names(field(&manifest, "dev")))?;
    let mut packages = BTreeMap::new();
    for name in dev.union(&required).collect::<Vec<_>>().into_iter().rev() {
        let entry = field(field(&index, "packages"), name);
        let archive = field(entry, "archive").as_str().unwrap_or_default();
        drop(packages.insert(
            name.clone(),
            json!({
                "name": name,
                "version": field(entry, "version"),
                "archives": [{
                    "urls": [format!("https://registry.example/{archive}")],
                    "sha256": field(entry, "sha256").as_str().unwrap_or_default(),
                }],
                "deps": field(entry, "deps"),
                "provides": field(entry, "provides"),
                "dev": !required.contains(name),
            }),
        ));
    }
    let mut state = String::new();
    for (name, package) in &packages {
        let version = field(package, "version").as_str().unwrap_or_default();
        writeln!(state, "{name} {version}").map_err(|error| error.to_string())?;
    }
    fs::write(cwd.join("fixture.state"), state).map_err(|error| error.to_string())?;
    let listed: Vec<&Value> = packages.values().rev().collect();
    Ok(json!({ "packages": listed }).to_string())
}

/// Directory from an environment variable, which must sit next to the working directory.
fn scratch_dir(variable: &str, cwd: &Path) -> Result<PathBuf, String> {
    let dir = PathBuf::from(env::var(variable).map_err(|error| format!("{variable}: {error}"))?);
    let canonical = |path: &Path| {
        fs::canonicalize(path).map_err(|error| format!("{variable}: {}: {error}", path.display()))
    };
    if dir.is_dir() && canonical(&dir)?.parent() == canonical(cwd)?.parent() {
        Ok(dir)
    } else {
        Err(format!(
            "{variable} is {}, outside the scratch directory",
            dir.display()
        ))
    }
}
