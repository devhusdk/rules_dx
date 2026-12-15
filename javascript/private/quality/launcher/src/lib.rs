#![deny(clippy::indexing_slicing, clippy::string_slice)]

use core::fmt;
use std::env;
use std::ffi::OsString;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

#[derive(Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Descriptor {
    pub entry: String,
    pub node: String,
    pub node_options: Vec<String>,
    pub require: String,
    pub wrapper: String,
}

#[derive(Debug)]
#[non_exhaustive]
pub struct Plan {
    pub args: Vec<String>,
    pub entry: PathBuf,
    pub env_default: Vec<(String, String)>,
    pub env_set: Vec<(String, String)>,
    pub node_args: Vec<String>,
    pub path_prefix: PathBuf,
    pub program: PathBuf,
}

impl Plan {
    #[inline]
    #[must_use]
    pub fn argv(&self) -> Vec<OsString> {
        let mut argv = Vec::new();
        argv.push(self.program.as_os_str().to_owned());
        argv.extend(self.node_args.iter().map(OsString::from));
        argv.push(OsString::from("--"));
        argv.push(self.entry.as_os_str().to_owned());
        argv.extend(self.args.iter().map(OsString::from));
        argv
    }
}

#[inline]
#[must_use]
pub fn descriptor_path(exe: &Path) -> PathBuf {
    let mut name = exe.file_stem().unwrap_or(exe.as_os_str()).to_os_string();
    name.push(".launcher.txt");
    exe.with_file_name(name)
}

#[inline]
pub fn descriptor(path: &Path) -> io::Result<Descriptor> {
    let text = read(path)?;
    let mut entry = None;
    let mut node = None;
    let mut require = None;
    let mut wrapper = None;
    let mut node_options = Vec::new();
    for line in text.lines() {
        let Some((name, value)) = line.split_once('=') else {
            continue;
        };
        let text_value = value.trim().to_owned();
        if text_value.is_empty() {
            continue;
        }
        match name.trim() {
            "entry" => entry = Some(single(path, entry.is_some(), text_value, "entry")?),
            "node" => node = Some(single(path, node.is_some(), text_value, "node")?),
            "require" => require = Some(single(path, require.is_some(), text_value, "require")?),
            "wrapper" => wrapper = Some(single(path, wrapper.is_some(), text_value, "wrapper")?),
            "node_option" => node_options.push(text_value),
            _ => {}
        }
    }
    Ok(Descriptor {
        entry: need(path, entry, "entry")?,
        node: need(path, node, "node")?,
        node_options,
        require: need(path, require, "require")?,
        wrapper: need(path, wrapper, "wrapper")?,
    })
}

#[inline]
pub fn plan(exe: &Path, args: &[String]) -> io::Result<Plan> {
    let cwd = env::current_dir().map_err(|error| {
        bad(format!(
            "cannot read the working directory for {}: {error}",
            exe.display()
        ))
    })?;
    plan_in(exe, args, &cwd)
}

#[inline]
pub fn plan_in(exe: &Path, args: &[String], cwd: &Path) -> io::Result<Plan> {
    let owned = descriptor(&descriptor_path(exe))?;
    let runfiles = dx_path_resolve::Resolver::for_binary(exe)?;
    let entry = resolve(&runfiles, &owned.entry)?;
    let program = resolve(&runfiles, &owned.node)?;
    let patches = resolve(&runfiles, &owned.require)?;
    let wrapper = resolve(&runfiles, &owned.wrapper)?;
    let mut node_args = vec!["--require".to_owned(), lossy(&patches)];
    node_args.extend(owned.node_options.iter().cloned());
    let mut script_args = Vec::new();
    for arg in args {
        if let Some(option) = arg.strip_prefix("--node_options=") {
            node_args.push(option.to_owned());
        } else {
            script_args.push(arg.clone());
        }
    }
    let root = runfiles_root(&runfiles);
    let execroot = lossy(cwd);
    let tree = lossy(&root);
    let binary = lossy(&program);
    // rules_js's bootstrap.cjs splits the roots on Node's path.delimiter,
    // which is ';' on Windows: a ':' join there would leave one root that
    // names neither directory, since both start with a drive letter.
    let roots = env::join_paths([cwd, root.as_path()]).map_err(|error| {
        bad(format!(
            "cannot list {execroot} and {tree} as fs patch roots: {error}"
        ))
    })?;
    Ok(Plan {
        args: script_args,
        entry,
        env_default: vec![
            ("JS_BINARY__PATCH_NODE_FS".to_owned(), "1".to_owned()),
            ("NODE_DISABLE_COMPILE_CACHE".to_owned(), "1".to_owned()),
        ],
        env_set: vec![
            ("JS_BINARY__EXECROOT".to_owned(), execroot),
            ("JS_BINARY__RUNFILES".to_owned(), tree),
            ("JS_BINARY__NODE_BINARY".to_owned(), binary),
            ("JS_BINARY__NODE_PATCHES".to_owned(), lossy(&patches)),
            ("JS_BINARY__NODE_WRAPPER".to_owned(), lossy(&wrapper)),
            ("JS_BINARY__FS_PATCH_ROOTS".to_owned(), roots.to_string_lossy().into_owned()),
        ],
        node_args,
        path_prefix: wrapper
            .parent()
            .map_or_else(|| PathBuf::from(""), Path::to_path_buf),
        program,
    })
}

fn resolve(runfiles: &dx_path_resolve::Resolver, key: &str) -> io::Result<PathBuf> {
    if let Ok(path) = runfiles.lookup(key) {
        return Ok(path);
    }
    let mut ancestor = Path::new(key).parent();
    while let Some(dir) = ancestor {
        let prefix = dir.to_string_lossy();
        if let Ok(base) = runfiles.lookup(prefix.as_ref()) {
            let rest = Path::new(key)
                .strip_prefix(dir)
                .map_err(|error| bad(format!("cannot split {key}: {error}")))?;
            let path = base.join(rest);
            if path.is_file() {
                return Ok(path);
            }
            break;
        }
        ancestor = dir.parent();
    }
    runfiles.lookup(key)
}

fn runfiles_root(runfiles: &dx_path_resolve::Resolver) -> PathBuf {
    let source = runfiles.source();
    if source.is_dir() {
        return source.to_path_buf();
    }
    source
        .parent()
        .map_or_else(|| PathBuf::from(""), Path::to_path_buf)
}

fn lossy(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

fn single(path: &Path, taken: bool, value: String, name: &str) -> io::Result<String> {
    if taken {
        return Err(bad(format!("two {name} lines in {}", path.display())));
    }
    Ok(value)
}

fn need(path: &Path, slot: Option<String>, name: &str) -> io::Result<String> {
    slot.ok_or_else(|| bad(format!("no {name} in {}", path.display())))
}

fn read(path: &Path) -> io::Result<String> {
    fs::read_to_string(path)
        .map_err(|error| bad(format!("cannot read {}: {error}", path.display())))
}

fn bad(message: impl fmt::Display) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message.to_string())
}
