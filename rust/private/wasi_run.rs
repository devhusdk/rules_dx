use dx_test_scratch::TempDir;
use dx_testing::CommandExt as _;
use dx_testing::{resolve_runfiles, rlocation_key};
use std::collections::{BTreeMap, BTreeSet};
use std::env;
use std::fs;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

// Why: without SystemRoot, cmd.exe exits 1 before it runs a batch file.
const PASSED_ENV: [&str; 4] = [
    "RUNFILES_DIR",
    "RUNFILES_MANIFEST_FILE",
    "RUNFILES_MANIFEST_ONLY",
    "SystemRoot",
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

fn copy_followed(from: &Path, to: &Path) -> io::Result<()> {
    if !fs::metadata(from)?.is_dir() {
        return fs::copy(from, to).map(drop);
    }
    fs::create_dir_all(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        copy_followed(&entry.path(), &to.join(entry.file_name()))?;
    }
    Ok(())
}

fn stage_data(data: &BTreeSet<String>) -> Result<TempDir, String> {
    let stage = dx_test_scratch::scratch("wasi-data")?;
    for rel in data {
        let target = stage.path().join(rlocation_key(rel));
        target
            .parent()
            .map_or(Ok(()), fs::create_dir_all)
            .and_then(|()| copy_followed(&resolve_runfiles(rel), &target))
            .map_err(|error| format!("cannot stage data file {rel}: {error}"))?;
    }
    Ok(stage)
}

fn output(
    runtime: &Path,
    module: &Path,
    args: &[String],
    env: &BTreeMap<String, String>,
    mounts: &[(PathBuf, String)],
) -> Result<Output, String> {
    let cache = dx_test_scratch::scratch("wasi-cache")?;
    let runtime_path = resolve_runfiles(&runtime.to_string_lossy());
    let module_path = resolve_runfiles(&module.to_string_lossy());
    let mut command = Command::new(runtime_path);
    let _unused = command
        .args(runtime_argv(env, mounts, &module_path, args))
        .env_clear()
        .env("XDG_CACHE_HOME", cache.path());
    for name in PASSED_ENV {
        if let Some(value) = env::var_os(name) {
            let _set = command.env(name, value);
        }
    }
    command
        .run_output()
        .map_err(|error| format!("the WASI runtime cannot execute: {error}"))
}

#[inline]
pub fn run(
    runtime: &Path,
    module: &Path,
    args: &[String],
    env: &BTreeMap<String, String>,
    preopens: &[(String, PathBuf)],
) -> Result<Output, String> {
    let stages: Vec<TempDir> = preopens
        .iter()
        .map(|pair| stage_preopen(&pair.1.to_string_lossy()))
        .collect::<Result<_, _>>()?;
    let mounts: Vec<(PathBuf, String)> = stages
        .iter()
        .zip(preopens)
        .map(|(stage, pair)| (stage.path().to_path_buf(), pair.0.clone()))
        .collect();
    output(runtime, module, args, env, &mounts)
}

#[inline]
pub fn run_and_print(
    runtime: &Path,
    module: &Path,
    args: &[String],
    env: &BTreeMap<String, String>,
    data: &BTreeSet<String>,
) -> Result<i32, String> {
    let stage = stage_data(data)?;
    let mounts = if data.is_empty() {
        Vec::new()
    } else {
        vec![(stage.path().to_path_buf(), "/".to_owned())]
    };
    let output = output(runtime, module, args, env, &mounts)?;
    io::stdout()
        .write_all(&output.stdout)
        .and_then(|()| io::stderr().write_all(&output.stderr))
        .map_err(|error| format!("cannot print the WASI runtime's output: {error}"))?;
    Ok(output.status.code().unwrap_or(1))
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

    #[test]
    fn staged_directory_keeps_nested_files() {
        let from = dx_test_scratch::tempdir("wasi-from");
        let to = dx_test_scratch::tempdir("wasi-to");
        dx_test_scratch::write_file(from.path(), "sub/a.txt", "a");
        copy_followed(from.path(), &to.path().join("tree")).unwrap();
        assert_eq!(dx_test_scratch::read_file(to.path(), "tree/sub/a.txt"), "a");
    }
}
