//! Resolves the pub packages of a Dart lock.

#![deny(clippy::indexing_slicing, clippy::string_slice)]

use std::io::{self, Write as _};
use std::path::{Path, PathBuf};

use dx_lock::{RESOLVER_TIMEOUT, Scratch};
use std::env;
use std::fs;

/// MARKER.
pub const MARKER: &str = "# dx inputs sha256: ";

/// UPGRADE ALL.
pub const UPGRADE_ALL: &str = "--upgrade-all";

/// Request.
pub struct Request {
    /// Check.
    pub check: bool,
    /// Dir.
    pub dir: PathBuf,
    /// Lock.
    pub lock: String,
    /// Manifest.
    pub manifest: String,
    /// Path.
    pub path: Option<PathBuf>,
    /// Upgrade.
    pub upgrade: Option<Vec<String>>,
}

/// Outcome.
#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    /// Fresh.
    Fresh,
    /// Stale.
    Stale,
    /// Written.
    Written,
}

/// Parsed.
#[derive(Debug, PartialEq, Eq)]
pub struct Parsed {
    /// Args.
    pub args: dx_lock::Args,
    /// Chmod.
    pub chmod: PathBuf,
    /// Dart.
    pub dart: PathBuf,
    /// Upgrade.
    pub upgrade: Option<Vec<String>>,
}

/// Pub args.
#[must_use]
#[inline]
pub fn pub_args(upgrade: Option<&[String]>) -> Vec<&str> {
    let mut args = vec!["--suppress-analytics", "pub"];
    match upgrade {
        None => args.push("get"),
        Some(names) => {
            args.push("upgrade");
            args.extend(names.iter().map(String::as_str));
        }
    }
    args.push("--no-precompile");
    args
}

fn recorded(lock: &str) -> Option<&str> {
    lock.lines().find_map(|line| line.strip_prefix(MARKER))
}

fn without_marker(lock: &str) -> String {
    lock.split_inclusive('\n')
        .filter(|line| !line.starts_with(MARKER))
        .collect()
}

fn with_marker(lock: &str, digest: &str) -> String {
    let mut out = String::with_capacity(lock.len() + MARKER.len() + digest.len() + 1);
    let mut placed = false;
    for line in lock.split_inclusive('\n') {
        if !placed && !line.starts_with('#') {
            out.push_str(&[MARKER, digest, "\n"].concat());
            placed = true;
        }
        out.push_str(line);
    }
    if !placed {
        out.push_str(&[MARKER, digest, "\n"].concat());
    }
    out
}

/// # Errors
/// Fails when the manifest cannot be read, `pub` fails, the request both checks and upgrades, or
/// the lock cannot be written.
#[inline]
pub fn lock(dart: &Path, request: &Request) -> Result<Outcome, String> {
    let manifest_path = request.dir.join(&request.manifest);
    let manifest = fs::read(&manifest_path)
        .map_err(|error| format!("{}: {error}", manifest_path.display()))?;
    let digest = dx_digest::sha256_hex(&manifest);
    let lock_path = request.dir.join(&request.lock);
    let current = fs::read_to_string(&lock_path).ok();
    let upgrade = request.upgrade.as_deref();
    if request.check && upgrade.is_some() {
        return Err("--check and --upgrade cannot be combined".to_owned());
    }
    if upgrade.is_none() && current.as_deref().and_then(recorded) == Some(digest.as_str()) {
        return Ok(Outcome::Fresh);
    }
    if request.check {
        return Ok(Outcome::Stale);
    }
    let scratch = Scratch::new().map_err(|error| error.to_string())?;
    fs::write(scratch.set().join(&request.manifest), &manifest)
        .map_err(|error| format!("{}: {error}", request.manifest))?;
    if let Some(text) = current.as_ref() {
        fs::write(scratch.set().join(&request.lock), without_marker(text))
            .map_err(|error| format!("{}: {error}", request.lock))?;
    }
    let mut command = scratch.command(dart);
    command.env("PUB_CACHE", scratch.tmp().join("pub-cache"));
    if let Some(path) = request.path.as_ref() {
        command.env("PATH", path);
    }
    if let Some(root) = env::var_os("SYSTEMROOT") {
        command.env("SYSTEMROOT", root);
    }
    let args = pub_args(upgrade);
    let verb = if upgrade.is_some() { "upgrade" } else { "get" };
    command.args(&args);
    Scratch::run(&mut command, RESOLVER_TIMEOUT)
        .map_err(|error| format!("dart pub {verb} failed: {error}"))?;
    let resolved_path = scratch.set().join(&request.lock);
    let resolved = fs::read_to_string(&resolved_path)
        .map_err(|error| format!("dart pub {verb} wrote no {}: {error}", request.lock))?;
    let marked = with_marker(&without_marker(&resolved), &digest);
    fs::write(&lock_path, &marked).map_err(|error| format!("{}: {error}", lock_path.display()))?;
    Ok(Outcome::Written)
}

/// # Errors
/// Fails on a missing tool path, a bad shared flag, or `--upgrade-all` beside `--upgrade`.
#[inline]
pub fn parse(args: &[String]) -> Result<Parsed, dx_lock::Error> {
    let (paths, rest) = dx_lock::tool_paths(args, &["--dart", "--chmod"])?;
    let mut path_iter = paths.into_iter();
    let (Some(dart), Some(chmod)) = (path_iter.next(), path_iter.next()) else {
        return Err(dx_lock::Error::new("--dart and --chmod are required"));
    };
    let all = rest.iter().any(|arg| arg == UPGRADE_ALL);
    let parsed_args = dx_lock::Args::parse(rest.into_iter().filter(|arg| arg != UPGRADE_ALL))?;
    let upgrade = match (all, parsed_args.upgrade.is_empty()) {
        (true, false) => {
            return Err(dx_lock::Error::new(
                "--upgrade-all and --upgrade cannot be combined",
            ));
        }
        (true, true) => Some(Vec::new()),
        (false, false) => Some(parsed_args.upgrade.clone()),
        (false, true) => None,
    };
    Ok(Parsed {
        args: parsed_args,
        chmod,
        dart,
        upgrade,
    })
}

/// Run process.
#[inline]
pub fn run_process(argv: &[String]) -> i32 {
    let Parsed {
        args,
        chmod,
        dart,
        upgrade,
    } = match parse(argv) {
        Ok(parsed) => parsed,
        Err(error) => {
            let _ignored: io::Result<()> = writeln!(io::stderr(), "dart_lock: {error}");
            return 2;
        }
    };
    let Some(hub) = dx_families::hub("pub") else {
        return dx_lock::missing_hub("pub");
    };
    let request = Request {
        check: args.check,
        dir: args.dir,
        lock: hub.lock.clone().unwrap_or_default(),
        manifest: hub.manifest.clone(),
        path: chmod.parent().map(Path::to_path_buf),
        upgrade,
    };
    match lock(&dart, &request) {
        Ok(Outcome::Fresh | Outcome::Written) => 0,
        Ok(Outcome::Stale) => {
            let _ignored: io::Result<()> = writeln!(
                io::stderr(),
                "{} is stale; run dx generate --apply",
                request.lock
            );
            1
        }
        Err(error) => {
            let _ignored: io::Result<()> = writeln!(io::stderr(), "{}: {error}", request.lock);
            2
        }
    }
}
