use super::Server;
use super::output_bases::link_targets;
use super::paths::resolved;
use dx_atomic_fs::path_io::if_exists;
use dx_path::host::Os;
use dx_process::rc;
use std::fs;
use std::path::{Path, PathBuf};

fn user_name(env_get: &dyn Fn(&str) -> Option<String>) -> String {
    env_get("USER")
        .or_else(|| env_get("USERNAME"))
        .unwrap_or_default()
}

// Why: a remembered root can be the parent of an `--output_base`, such as a project with an `install` directory of its own.
pub(super) fn install_roots(configured: Vec<PathBuf>, servers: &[Server]) -> Vec<PathBuf> {
    let mut roots = configured;
    for root in servers
        .iter()
        .filter_map(|server| server.output_user_root.as_ref())
    {
        if !roots.contains(root) {
            roots.push(root.clone());
        }
    }
    roots
}

pub(super) fn remember_roots(
    file: &Path,
    known: &[PathBuf],
    servers: &[Server],
    skip: Option<&Path>,
) -> Vec<PathBuf> {
    let linked = link_targets(known);
    let seen: Vec<PathBuf> = servers
        .iter()
        .flat_map(|server| {
            let parent = server
                .output_base
                .as_deref()
                .filter(|base| !linked.contains(&resolved(base)))
                .and_then(Path::parent)
                .map(Path::to_path_buf);
            server.output_user_root.clone().into_iter().chain(parent)
        })
        .filter(|root| {
            !known.contains(root)
                && !skip.is_some_and(|dir| root.starts_with(dir))
                && root.is_absolute()
                && root.parent().is_some()
        })
        .collect();
    remember_dirs(file, &seen)
}

pub(super) fn remember_dirs(file: &Path, found: &[PathBuf]) -> Vec<PathBuf> {
    let stored = if_exists(fs::read_to_string(file));
    let listed: Vec<PathBuf> = stored
        .iter()
        .flatten()
        .flat_map(|text| text.lines())
        .map(PathBuf::from)
        .collect();
    let mut remembered: Vec<PathBuf> = listed.iter().filter(|dir| dir.is_dir()).cloned().collect();
    for dir in found {
        if !remembered.contains(dir) && dir.is_dir() {
            remembered.push(dir.clone());
        }
    }
    if stored.is_ok() && remembered != listed {
        let mut lines = String::new();
        for dir in &remembered {
            lines.push_str(&dir.to_string_lossy());
            lines.push('\n');
        }
        let _unused = dx_atomic_fs::write_scratch(file, lines.as_bytes());
    }
    remembered
}

#[inline]
pub fn default_output_roots(env_get: &dyn Fn(&str) -> Option<String>, os: Os) -> Vec<PathBuf> {
    let user = user_name(env_get);
    let mut roots = Vec::new();
    if let Some(cache) = rc::user_cache_dir(env_get) {
        roots.push(cache.join("bazel").join(format!("_bazel_{user}")));
    }
    if os == Os::Windows
        && let Some(home) = dx_host_env::home_path_with(env_get)
    {
        roots.push(home.join(format!("_bazel_{user}")));
    }
    roots.push(PathBuf::from(format!("/private/var/tmp/_bazel_{user}")));
    roots
}

#[inline]
pub fn rc_output_roots(files: Vec<PathBuf>, workspace: &Path) -> Vec<PathBuf> {
    let mut pending = files;
    let mut seen: Vec<PathBuf> = Vec::new();
    let mut roots = Vec::new();
    while let Some(file) = pending.pop() {
        if seen.contains(&file) || seen.len() > 64 {
            continue;
        }
        seen.push(file.clone());
        let Some(text) = rc::read_file(&file) else {
            continue;
        };
        for line in text.lines() {
            let tokens = dx_rc::tokenize(line);
            let mut words = tokens.iter().map(String::as_str);
            match words.next() {
                Some("startup") => {
                    while let Some(token) = words.next() {
                        if token.starts_with('#') {
                            break;
                        }
                        let root = match token {
                            "--output_user_root" => words.next(),
                            _ => token.strip_prefix("--output_user_root="),
                        };
                        if let Some(output_root) = root.map(|dir| workspace.join(dir))
                            && !roots.contains(&output_root)
                        {
                            roots.push(output_root);
                        }
                    }
                }
                Some("import" | "try-import") => {
                    let Some(path) = words.next() else { continue };
                    pending.push(path.strip_prefix("%workspace%").map_or_else(
                        || PathBuf::from(path),
                        |rest| workspace.join(rest.trim_start_matches(['/', '\\'])),
                    ));
                }
                _ => {}
            }
        }
    }
    roots
}
