#![deny(clippy::indexing_slicing, clippy::string_slice)]

use serde::Deserialize;
use std::collections::BTreeMap;
use std::env;
use std::ffi::{OsStr, OsString};
use std::fs;
use std::path;
use std::path::{Component, Path, PathBuf};
#[cfg(unix)]
use std::process::Command;

#[cfg(test)]
mod lib_tests;

pub const CONFIG: &str = "dx_ghc_musl.json";

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    pub library_path: Vec<String>,
    pub loader: String,
    pub tools: BTreeMap<String, Vec<String>>,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Plan {
    pub args: Vec<OsString>,
    pub loader: PathBuf,
}

#[inline]
pub fn repo_root(wrapper_dir: &Path) -> Result<PathBuf, String> {
    let package = wrapper_dir
        .parent()
        .ok_or_else(|| format!("{} has no parent", wrapper_dir.display()))?;
    let parts: Vec<Component<'_>> = package.components().collect();
    if let &[
        ref prefix @ ..,
        Component::Normal(out),
        _,
        Component::Normal(bin),
        Component::Normal(external),
        repo,
    ] = parts.as_slice()
        && out == "bazel-out"
        && bin == "bin"
        && external == "external"
    {
        let root: PathBuf = prefix
            .iter()
            .copied()
            .chain([Component::Normal(OsStr::new("external")), repo])
            .collect();
        return Ok(root);
    }
    Ok(package.to_path_buf())
}

#[inline]
pub fn plan(
    argv0: &Path,
    config: &Config,
    root: &Path,
    args: Vec<OsString>,
) -> Result<Plan, String> {
    let name = argv0
        .file_name()
        .and_then(OsStr::to_str)
        .ok_or_else(|| format!("{} has no file name", argv0.display()))?;
    let extra = config
        .tools
        .get(name)
        .ok_or_else(|| format!("{CONFIG} has no tool {name}"))?;
    let bin = argv0
        .parent()
        .and_then(Path::to_str)
        .ok_or_else(|| format!("{} has no UTF-8 directory", argv0.display()))?;
    let root_text = root
        .to_str()
        .ok_or_else(|| format!("{} is not UTF-8", root.display()))?;
    let library_path = env::join_paths(config.library_path.iter().map(|dir| root.join(dir)))
        .map_err(|error| format!("{CONFIG} library_path: {error}"))?;
    let mut planned = vec![
        OsString::from("--library-path"),
        library_path,
        root.join("bin").join(name).into_os_string(),
    ];
    planned.extend(
        extra
            .iter()
            .map(|arg| OsString::from(arg.replace("{root}", root_text).replace("{bin}", bin))),
    );
    planned.extend(args);
    Ok(Plan {
        args: planned,
        loader: root.join(&config.loader),
    })
}

fn resolve(argv0: &OsStr, args: Vec<OsString>) -> Result<Plan, String> {
    let given = Path::new(argv0);
    if given.parent().is_none_or(|dir| dir.as_os_str().is_empty()) {
        return Err(format!(
            "{} must be started by its path, not from PATH",
            given.display()
        ));
    }
    let absolute =
        path::absolute(given).map_err(|error| format!("{}: {error}", given.display()))?;
    let wrapper_dir = absolute
        .parent()
        .ok_or_else(|| format!("{} has no directory", absolute.display()))?;
    let root = repo_root(wrapper_dir)?;
    let path = root.join(CONFIG);
    let text = fs::read_to_string(&path)
        .map_err(|error| format!("cannot read {}: {error}", path.display()))?;
    let config: Config =
        serde_json::from_str(&text).map_err(|error| format!("{}: {error}", path.display()))?;
    plan(&absolute, &config, &root, args)
}

#[cfg(unix)]
fn exec(plan: &Plan) -> String {
    use std::os::unix::process::CommandExt as _;
    let error = Command::new(&plan.loader).args(&plan.args).exec();
    format!("cannot run {}: {error}", plan.loader.display())
}

#[cfg(not(unix))]
fn exec(plan: &Plan) -> String {
    format!("{} runs only on Linux exec hosts", plan.loader.display())
}

#[must_use]
#[inline]
pub fn run_tool(argv0: &OsStr, args: Vec<OsString>) -> i32 {
    let message = match resolve(argv0, args) {
        Ok(plan) => exec(&plan),
        Err(error) => error,
    };
    eprintln!("ghc_musl: {message}");
    1
}
