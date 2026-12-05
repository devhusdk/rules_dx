//! Runs WASI modules under a staged runtime.
#![expect(
    clippy::disallowed_methods,
    reason = "runs local tools that exit on their own"
)]
use dx_test_scratch::TempDir;
use dx_testing::resolve_runfiles;
use std::collections::BTreeMap;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const RUNFILES_ENV: [&str; 3] = [
    "RUNFILES_DIR",
    "RUNFILES_MANIFEST_FILE",
    "RUNFILES_MANIFEST_ONLY",
];

#[must_use]
fn runtime_argv(
    declared_env: &BTreeMap<String, String>,
    preopens: &[(PathBuf, String)],
    module: &Path,
    args: &[String],
) -> Vec<String> {
    let mut command = vec!["run".to_owned()];
    for (name, value) in declared_env {
        command.push("--env".to_owned());
        command.push(format!("{name}={value}"));
    }
    for (host, guest) in preopens.iter().map(|pair| (&pair.0, &pair.1)) {
        command.push("--dir".to_owned());
        command.push(format!("{}::{guest}", host.display()));
    }
    command.push(module.display().to_string());
    command.extend(args.iter().cloned());
    command
}

fn stage_preopen(host_rel: &str) -> Result<TempDir, String> {
    let host = resolve_runfiles(host_rel);
    let name = host
        .file_name()
        .ok_or_else(|| format!("preopened file {} has no file name", host.display()))?;
    let stage = dx_test_scratch::scratch("wasi-preopen")?;
    let _bytes = fs::copy(&host, stage.path().join(name))
        .map_err(|error| format!("cannot stage preopened file {}: {error}", host.display()))?;
    Ok(stage)
}

fn command(
    runtime: &Path,
    module: &Path,
    args: &[String],
    env: &BTreeMap<String, String>,
    preopens: &[(String, PathBuf)],
) -> Result<(Command, Vec<TempDir>), String> {
    let managed = env::var("DX_WASI_MANAGED_RUNTIME")
        .map_or_else(|_| runtime.to_path_buf(), |rel| resolve_runfiles(&rel));
    let stages: Vec<TempDir> = preopens
        .iter()
        .map(|pair| stage_preopen(&pair.1.to_string_lossy()))
        .collect::<Result<_, _>>()?;
    let mounts: Vec<(PathBuf, String)> = stages
        .iter()
        .zip(preopens)
        .map(|(stage, pair)| (stage.path().to_path_buf(), pair.0.clone()))
        .collect();
    let cache = dx_test_scratch::scratch("wasi-cache")?;
    let runtime_path = resolve_runfiles(&runtime.to_string_lossy());
    let module_path = resolve_runfiles(&module.to_string_lossy());
    let mut command = Command::new(runtime_path);
    let _command = command
        .args(runtime_argv(env, &mounts, &module_path, args))
        .env_clear()
        .env("DX_WASI_MANAGED_RUNTIME", &managed)
        .env("XDG_CACHE_HOME", cache.path());
    for name in RUNFILES_ENV {
        if let Some(value) = env::var_os(name) {
            let _command = command.env(name, value);
        }
    }
    let mut guards = stages;
    guards.push(cache);
    Ok((command, guards))
}

/// Runs the module and captures its output.
///
/// # Errors
/// Returns `Err` when a preopened file cannot be staged or the runtime cannot start.
#[inline]
pub fn run(
    runtime: &Path,
    module: &Path,
    args: &[String],
    env: &BTreeMap<String, String>,
    preopens: &[(String, PathBuf)],
) -> Result<Output, String> {
    let (mut command, _guards) = command(runtime, module, args, env, preopens)?;
    command
        .output()
        .map_err(|error| format!("the WASI runtime cannot execute: {error}"))
}

/// Runs the module with inherited stdio and returns its exit code.
///
/// # Errors
/// Returns `Err` when a preopened file cannot be staged or the runtime cannot start.
#[inline]
pub fn run_inherited(
    runtime: &Path,
    module: &Path,
    args: &[String],
    env: &BTreeMap<String, String>,
    preopens: &[(String, PathBuf)],
) -> Result<i32, String> {
    let (mut command, _guards) = command(runtime, module, args, env, preopens)?;
    let status = command
        .status()
        .map_err(|error| format!("the WASI runtime cannot execute: {error}"))?;
    Ok(status.code().unwrap_or(1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn argv_grants_only_declared_env_and_preopens() {
        let env = BTreeMap::from([
            ("B".to_owned(), "two".to_owned()),
            ("A".to_owned(), "one=1".to_owned()),
        ]);
        let preopens = vec![(PathBuf::from("/stage/0"), "/data".to_owned())];
        let argv = runtime_argv(
            &env,
            &preopens,
            Path::new("mod.wasm"),
            &["x".to_owned(), "--env".to_owned()],
        );
        assert_eq!(
            argv,
            [
                "run",
                "--env",
                "A=one=1",
                "--env",
                "B=two",
                "--dir",
                "/stage/0::/data",
                "mod.wasm",
                "x",
                "--env",
            ]
        );
    }

    #[test]
    fn argv_without_capabilities_names_only_the_module() {
        let argv = runtime_argv(&BTreeMap::new(), &[], Path::new("m.wasm"), &[]);
        assert_eq!(argv, ["run", "m.wasm"]);
    }
}
