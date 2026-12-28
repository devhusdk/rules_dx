use core::time::Duration;
use std::env;
use std::ffi::OsString;
use std::fs::File;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

use dx_path_resolve::launched_test_binary;
use dx_process_core::capture::run_checked;
use dx_process_core::lifecycle::run_command_streamed;

const BATCH_BYTES: usize = 24 * 1024;

const LIST_TIMEOUT: Duration = Duration::from_mins(5);

const HIDDEN_ENV: &str = "DX_RUNTIME_TOOL";

const BINARY_PREFIX: &str = "CARGO_BIN_EXE_";

#[derive(Debug, PartialEq)]
struct Shard {
    index: usize,
    total: usize,
}

impl Shard {
    fn from_env() -> Result<Option<Self>, String> {
        Self::parse(
            env::var("TEST_SHARD_INDEX").ok().as_deref(),
            env::var("TEST_TOTAL_SHARDS").ok().as_deref(),
        )
    }

    fn parse(index_text: Option<&str>, total_text: Option<&str>) -> Result<Option<Self>, String> {
        let (Some(index_str), Some(total_str)) = (index_text, total_text) else {
            return Ok(None);
        };
        let index: usize = index_str
            .parse()
            .map_err(|error| format!("TEST_SHARD_INDEX={index_str} is not a number: {error}"))?;
        let total: usize = total_str
            .parse()
            .map_err(|error| format!("TEST_TOTAL_SHARDS={total_str} is not a number: {error}"))?;
        if index >= total {
            return Err(format!(
                "TEST_SHARD_INDEX={index} is not below TEST_TOTAL_SHARDS={total}"
            ));
        }
        Ok(Some(Self { index, total }))
    }

    fn select<'name>(&self, names: &[&'name str]) -> Vec<&'name str> {
        names
            .iter()
            .enumerate()
            .filter(|&(position, _)| position.checked_rem(self.total) == Some(self.index))
            .map(|(_, name)| *name)
            .collect()
    }
}

#[inline]
#[must_use]
pub fn main() -> ExitCode {
    match run() {
        Ok(code) => code,
        Err(message) => {
            drop(writeln!(io::stderr(), "dx shard runner: {message}"));
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<ExitCode, String> {
    let binary = launched_test_binary()?;
    let args: Vec<OsString> = env::args_os().skip(1).collect();
    let Some(shard) = Shard::from_env()? else {
        return status(&binary, args);
    };
    if let Some(status_file) = env::var_os("TEST_SHARD_STATUS_FILE") {
        drop(
            File::create(&status_file)
                .map_err(|error| format!("cannot touch TEST_SHARD_STATUS_FILE: {error}"))?,
        );
    }
    let listing = run_checked(
        Command::new(&binary)
            .env_remove(HIDDEN_ENV)
            .args(&args)
            .args(["--list", "--format", "terse"]),
        LIST_TIMEOUT,
    )
    .map_err(|error| format!("cannot list {}: {error}", binary.display()))?;
    let listed = listing.stdout_text();
    let names = shard.select(&test_names(&listed));
    let mut code = ExitCode::SUCCESS;
    for batch in batches(&names, BATCH_BYTES) {
        let mut batch_args = args.clone();
        batch_args.push(OsString::from("--exact"));
        batch_args.extend(batch.into_iter().map(OsString::from));
        let batch_code = status(&binary, batch_args)?;
        if batch_code != ExitCode::SUCCESS {
            code = batch_code;
        }
    }
    Ok(code)
}

fn absolute_binaries() -> Vec<(OsString, PathBuf)> {
    let Ok(dir) = env::current_dir() else {
        return Vec::new();
    };
    env::vars_os()
        .filter(|(name, _)| name.to_string_lossy().starts_with(BINARY_PREFIX))
        .map(|(name, path)| (name, dir.join(path)))
        .collect()
}

fn status(binary: &Path, args: Vec<OsString>) -> Result<ExitCode, String> {
    run_command_streamed(
        Command::new(binary)
            .env_remove(HIDDEN_ENV)
            .envs(absolute_binaries())
            .args(args),
    )
        .map(|exit| ExitCode::from(exit.byte()))
        .map_err(|error| format!("cannot run {}: {error}", binary.display()))
}

fn test_names(listing: &str) -> Vec<&str> {
    listing
        .lines()
        .filter_map(|line| {
            line.strip_suffix(": test")
                .or_else(|| line.strip_suffix(": benchmark"))
        })
        .collect()
}

fn batches<'name>(names: &[&'name str], limit: usize) -> Vec<Vec<&'name str>> {
    let mut out: Vec<Vec<&str>> = Vec::new();
    let mut size = 0usize;
    for name in names {
        let cost = name.len().saturating_add(1);
        match out.last_mut() {
            Some(batch) if size.saturating_add(cost) <= limit => batch.push(name),
            _ => {
                out.push(vec![name]);
                size = 0;
            }
        }
        size = size.saturating_add(cost);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_shard_env() {
        assert_eq!(Shard::parse(None, None), Ok(None));
        assert_eq!(Shard::parse(Some("1"), None), Ok(None));
        assert_eq!(
            Shard::parse(Some("1"), Some("3")),
            Ok(Some(Shard { index: 1, total: 3 }))
        );
        assert_eq!(
            Shard::parse(Some("3"), Some("3")),
            Err("TEST_SHARD_INDEX=3 is not below TEST_TOTAL_SHARDS=3".to_owned())
        );
        assert_eq!(
            Shard::parse(Some("x"), Some("3")),
            Err("TEST_SHARD_INDEX=x is not a number: invalid digit found in string".to_owned())
        );
    }

    #[test]
    fn selects_round_robin() {
        let names = ["a", "b", "c", "d", "e"];
        assert_eq!(Shard { index: 0, total: 2 }.select(&names), ["a", "c", "e"]);
        assert_eq!(Shard { index: 1, total: 2 }.select(&names), ["b", "d"]);
        assert_eq!(
            Shard { index: 4, total: 6 }.select(&names[..2]),
            Vec::<&str>::new()
        );
    }

    #[test]
    fn reads_terse_listing() {
        let listing = "a::one: test\nb::two: benchmark\nnot a test line\nc: test\n";
        assert_eq!(test_names(listing), ["a::one", "b::two", "c"]);
    }

    #[test]
    fn batches_by_length() {
        assert_eq!(batches(&[], 10), Vec::<Vec<&str>>::new());
        assert_eq!(
            batches(&["aaaa", "bbbb", "cc"], 10),
            [vec!["aaaa", "bbbb"], vec!["cc"]]
        );
        assert_eq!(
            batches(&["toolongname", "a"], 4),
            [vec!["toolongname"], vec!["a"]]
        );
    }

    #[cfg(unix)]
    mod launched {
        use super::*;
        use dx_testing::CommandExt as _;
        use std::collections::BTreeSet;
        use std::process::{self, Output};

        const RUNNER: &str = "DX_SHARD_TEST_RUNNER";

        const FAKE_TESTS: &str = r#"#!/bin/sh
here=${0%/*}
case "$*" in
  *--list*) exec /bin/cat "$here/names" ;;
esac
printf 'batch\n' >> "$here/$TEST_SHARD_INDEX.ran"
printf '%s\n' "$@" >> "$here/$TEST_SHARD_INDEX.ran"
case "$*" in
  *broken*) exit 101 ;;
esac
"#;

        #[test]
        fn as_the_runner() {
            if env::var_os(RUNNER).is_some() {
                process::exit(i32::from(main() != ExitCode::SUCCESS));
            }
        }

        fn launch(dir: &Path, names: &[String], index: &str) -> Output {
            let tests = dir.join("tests");
            dx_testing::executable_script(&tests, FAKE_TESTS);
            dx_testing::write(
                &dir.join("names"),
                format!("{}: test\n", names.join(": test\n")),
            );
            Command::new(env::current_exe().unwrap())
                .args(["tests::launched::as_the_runner", "--exact"])
                .env_remove("RUNFILES_MANIFEST_FILE")
                .env(RUNNER, "1")
                .env("DX_TEST_BINARY", &tests)
                .env("RUNFILES_DIR", dir)
                .env("TEST_SHARD_INDEX", index)
                .env(
                    "TEST_SHARD_STATUS_FILE",
                    dir.join(format!("{index}.status")),
                )
                .env("TEST_TOTAL_SHARDS", "2")
                .run_output()
                .unwrap()
        }

        #[test]
        fn the_shards_run_every_test_once_and_an_early_failure_is_kept() {
            let scratch = dx_test_scratch::tempdir("shards");
            let dir = scratch.path();
            let mut names: Vec<String> = (0..600)
                .map(|number| format!("case_{number:0>100}"))
                .collect();
            names.push("case_broken".to_owned());
            names.swap(0, 600);
            let mut ran = Vec::new();
            for (index, passed) in [("0", false), ("1", true)] {
                let output = launch(dir, &names, index);
                assert_eq!(output.status.success(), passed, "shard {index}: {output:?}");
                assert!(dir.join(format!("{index}.status")).exists());
                let log = dx_testing::read(&dir.join(format!("{index}.ran")));
                assert!(log.matches("batch\n").count() > 1, "shard {index}");
                ran.extend(
                    log.lines()
                        .filter(|line| line.starts_with("case_"))
                        .map(str::to_owned),
                );
            }
            assert_eq!(ran.len(), names.len());
            assert_eq!(
                ran.into_iter().collect::<BTreeSet<_>>(),
                names.into_iter().collect()
            );
        }
    }
}
