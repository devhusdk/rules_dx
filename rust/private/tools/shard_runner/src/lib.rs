use core::time::Duration;
use std::env;
use std::ffi::OsString;
use std::fs::File;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

use dx_process_core::capture::run_checked;
use dx_process_core::lifecycle::{self, CleanupBudget, EnvPolicy, StreamOutcome, StreamSpec};

const BATCH_BYTES: usize = 24 * 1024;

const LIST_TIMEOUT: Duration = Duration::from_mins(5);

const HIDDEN_ENV: &str = "DX_RUNTIME_TOOL";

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
    let binary = test_binary()?;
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

fn open_runfiles() -> io::Result<dx_path::Resolver> {
    let resolved = dx_path::Resolver::for_environment();
    if env::var_os("RUNFILES_MANIFEST_FILE").is_some_and(|value| !value.is_empty()) {
        return resolved;
    }
    resolved.or_else(|error| {
        env::current_exe()
            .and_then(|exe| dx_path::Resolver::for_executable(&exe))
            .map_err(|_unlocated| error)
    })
}

fn test_binary() -> Result<PathBuf, String> {
    let key = env::var("DX_TEST_BINARY")
        .map_err(|error| format!("DX_TEST_BINARY is not set: {error}"))?;
    let resolver = open_runfiles().map_err(|error| format!("cannot open runfiles: {error}"))?;
    resolver
        .lookup(&key)
        .ok()
        .filter(|path| path.exists())
        .ok_or_else(|| format!("{key} is not in the runfiles"))
}

fn status(binary: &Path, args: Vec<OsString>) -> Result<ExitCode, String> {
    let command_line = std::iter::once(binary.as_os_str().to_owned())
        .chain(args)
        .collect();
    let vars = env::vars_os()
        .filter(|(name, _)| name != HIDDEN_ENV)
        .collect();
    let cwd = env::current_dir().map_err(|error| format!("no working directory: {error}"))?;
    let spec = StreamSpec::new(
        command_line,
        cwd,
        EnvPolicy::Controlled { vars },
        lifecycle::stream_group(),
    );
    let outcome = lifecycle::run_streamed(spec, CleanupBudget::STANDARD, &|| None)
        .map_err(|error| format!("cannot run {}: {error}", binary.display()))?;
    let code = match outcome {
        StreamOutcome::Exited(exit) => exit.code(),
        _ => None,
    };
    Ok(match code {
        Some(0) => ExitCode::SUCCESS,
        Some(other) => ExitCode::from(u8::try_from(other).unwrap_or(1)),
        None => ExitCode::FAILURE,
    })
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
}
