//! The crate.
#![deny(clippy::indexing_slicing, clippy::string_slice)]

use core::iter;
use std::{fmt::Display, path::PathBuf};

use clap::{Arg, ArgAction, Command, error::ErrorKind};

/// The `ShardKind` trait.
pub trait ShardKind: 'static {
    /// The `PROGRAM` constant.
    const ENTRY_SHAPE: &'static str;
    /// The `GROUP_FLAG` constant.
    const GROUP_FLAG: &'static str;
    /// The `PROGRAM` constant.
    const PROGRAM: &'static str;
    /// The `USAGE` constant.
    const USAGE: &'static str;

    /// The `Entry` type.
    type Entry: Clone + Send + Sync + 'static;
    /// The `Error` type.
    type Error: Display;
    /// The `Shard` type.
    type Shard;

    /// The `encode` function.
    ///
    /// # Errors
    /// Returns an error when the operation fails.
    fn encode(shard: &Self::Shard) -> Result<Vec<u8>, Self::Error>;
    /// The `parse_entry` function.
    fn parse_entry(raw: &str) -> Option<Self::Entry>;
    /// The `shard` function.
    fn shard(producer: String, group: String, entries: Vec<Self::Entry>) -> Self::Shard;
}

/// The `WriterError` enum.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum WriterError {
    /// The `Usage` variant.
    #[error("{0}")]
    Usage(String),
    /// The `Codec` variant.
    #[error("{0}")]
    Codec(String),
    /// The `Io` variant.
    #[error("{0}")]
    Io(String),
}

fn usage<K>() -> WriterError
where
    K: ShardKind,
{
    WriterError::Usage(K::USAGE.to_owned())
}

fn parse_entry_value<K>(raw: &str) -> Result<K::Entry, String>
where
    K: ShardKind,
{
    K::parse_entry(raw).ok_or_else(|| format!("bad --entry {raw:?}: want {}", K::ENTRY_SHAPE))
}

fn single(name: &'static str) -> Arg {
    Arg::new(name)
        .long(name)
        .action(ArgAction::Set)
        .allow_hyphen_values(true)
        .overrides_with(name)
        .value_parser(clap::value_parser!(String))
}

fn command<K>() -> Command
where
    K: ShardKind,
{
    Command::new(K::PROGRAM)
        .disable_help_flag(true)
        .arg(single("producer"))
        .arg(single(K::GROUP_FLAG))
        .arg(
            Arg::new("entry")
                .long("entry")
                .action(ArgAction::Append)
                .allow_hyphen_values(true)
                .value_parser(parse_entry_value::<K>),
        )
        .arg(single("output"))
}

fn parse_error<K>(error: &clap::Error, args: &[String]) -> String
where
    K: ShardKind,
{
    let kind = error.kind();
    if kind == ErrorKind::UnknownArgument {
        format!(
            "unknown argument {:?}\n{}",
            dx_output::unknown_token(error, args),
            K::USAGE
        )
    } else if kind == ErrorKind::InvalidValue {
        K::USAGE.to_owned()
    } else if kind == ErrorKind::ValueValidation {
        let raw = dx_output::rejected_value(error).unwrap_or_default();
        match parse_entry_value::<K>(&raw) {
            Err(message) => message,
            // LCOV_EXCL_START - reason: clap reports the value it rejected, issue: 1055
            Ok(_) => dx_output::first_line(error),
            // LCOV_EXCL_STOP - reason: end clap reports the value it rejected, issue: 1055
        }
    } else {
        // LCOV_EXCL_START - reason: clap kinds this command cannot raise, issue: 1055
        dx_output::first_line(error)
        // LCOV_EXCL_STOP - reason: end clap kinds this command cannot raise, issue: 1055
    }
}

/// The `run` function.
///
/// # Errors
/// Returns an error when the operation fails.
#[inline]
pub fn run<K>(args: &[String]) -> Result<(), WriterError>
where
    K: ShardKind,
{
    let mut matches = command::<K>()
        .try_get_matches_from(iter::once(K::PROGRAM).chain(args.iter().map(|arg| arg as &str)))
        .map_err(|error| WriterError::Usage(parse_error::<K>(&error, args)))?;
    let output = matches.remove_one::<String>("output").map(PathBuf::from);
    let producer = matches
        .remove_one::<String>("producer")
        .ok_or_else(usage::<K>)?;
    let group = matches
        .remove_one::<String>(K::GROUP_FLAG)
        .ok_or_else(usage::<K>)?;
    let entries: Vec<K::Entry> = matches
        .remove_many::<K::Entry>("entry")
        .map(Iterator::collect)
        .unwrap_or_default();
    let bytes = K::encode(&K::shard(producer, group, entries))
        .map_err(|error| WriterError::Codec(error.to_string()))?;
    let target = output.ok_or_else(usage::<K>)?;
    dx_atomic_fs::write_scratch(&target, &bytes)
        .map_err(|error| WriterError::Io(format!("cannot write {}: {error}", target.display())))
}

// LCOV_EXCL_START - reason: process shim, issue: 1055
/// The `run_process` function.
#[inline]
pub fn run_process<K>(args: &[String]) -> i32
where
    K: ShardKind,
{
    dx_output::init_diagnostics(false);
    match run::<K>(args) {
        Ok(()) => 0,
        Err(error) => {
            tracing::error!("{}: {error}", K::PROGRAM);
            1
        }
    }
}
// LCOV_EXCL_STOP - reason: end process shim, issue: 1055

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    struct FakeKind;

    impl ShardKind for FakeKind {
        const ENTRY_SHAPE: &'static str = "A|B";
        const GROUP_FLAG: &'static str = "group";
        const PROGRAM: &'static str = "fake_shard_writer";
        const USAGE: &'static str = "usage: fake_shard_writer --producer LABEL --group G --entry A|B [--entry ...] --output OUT";

        type Entry = (String, String);
        type Error = String;
        type Shard = (String, String, Vec<(String, String)>);

        fn encode(shard: &Self::Shard) -> Result<Vec<u8>, Self::Error> {
            let producer = &shard.0;
            let group = &shard.1;
            let entries = &shard.2;
            if !producer.starts_with("//") {
                return Err(format!("invalid producer {producer:?}"));
            }
            let rendered: Vec<String> = entries
                .iter()
                .map(|entry| format!("{}={}", entry.0, entry.1))
                .collect();
            Ok(format!("{producer} {group} {}", rendered.join(",")).into_bytes())
        }

        fn parse_entry(raw: &str) -> Option<Self::Entry> {
            let (left, right) = raw.split_once('|')?;
            (!right.contains('|')).then(|| (left.to_owned(), right.to_owned()))
        }

        fn shard(producer: String, group: String, entries: Vec<Self::Entry>) -> Self::Shard {
            (producer, group, entries)
        }
    }

    fn args(values: &[&str]) -> Vec<String> {
        values.iter().map(|value| (*value).to_owned()).collect()
    }

    fn scratch() -> tempfile::TempDir {
        tempfile::tempdir().expect("scratch")
    }

    fn out_path(dir: &tempfile::TempDir) -> PathBuf {
        dir.path().join("shard.pb")
    }

    fn out(dir: &tempfile::TempDir) -> String {
        out_path(dir).display().to_string()
    }

    fn written(dir: &tempfile::TempDir) -> String {
        fs::read_to_string(out_path(dir)).expect("shard written")
    }

    fn minimal(dir: &tempfile::TempDir, extra: &[&str]) -> Vec<String> {
        let mut argv = args(&["--producer=//x:alpha", "--group=rust", "--entry=K|v"]);
        argv.extend(args(extra));
        argv.push(format!("--output={}", out(dir)));
        argv
    }

    fn usage_text() -> WriterError {
        WriterError::Usage(FakeKind::USAGE.to_owned())
    }

    #[test]
    fn a_minimal_shard_is_encoded_and_written() {
        let dir = scratch();
        run::<FakeKind>(&minimal(&dir, &["--entry=L|w"])).expect("minimal shard writes");
        assert_eq!(written(&dir), "//x:alpha rust K=v,L=w");
    }

    #[test]
    fn hyphen_leading_values_are_accepted() {
        let dir = scratch();
        let argv = args(&[
            "--producer",
            "//x:alpha",
            "--group",
            "-rust",
            "--entry",
            "-K|-v",
            "--output",
            &out(&dir),
        ]);
        run::<FakeKind>(&argv).expect("hyphen values write");
        assert_eq!(written(&dir), "//x:alpha -rust -K=-v");
    }

    #[test]
    fn a_bad_entry_names_the_wanted_shape_and_writes_nothing() {
        let dir = scratch();
        let error = run::<FakeKind>(&minimal(&dir, &["--entry=only-one-part"]))
            .expect_err("a one-part entry is rejected");
        assert_eq!(
            error,
            WriterError::Usage("bad --entry \"only-one-part\": want A|B".to_owned())
        );
        assert!(!out_path(&dir).exists(), "a rejected entry writes no shard");
    }

    #[test]
    fn an_unknown_argument_is_echoed_above_the_usage() {
        let dir = scratch();
        let error =
            run::<FakeKind>(&minimal(&dir, &["--nope"])).expect_err("unknown flags are rejected");
        assert_eq!(
            error,
            WriterError::Usage(format!("unknown argument \"--nope\"\n{}", FakeKind::USAGE))
        );
    }

    #[test]
    fn a_flag_without_its_value_prints_usage() {
        for argv in [
            vec!["--producer"],
            vec!["--group"],
            vec!["--entry"],
            vec!["--output"],
        ] {
            let error = run::<FakeKind>(&args(&argv)).expect_err("a valueless flag is rejected");
            assert_eq!(error, usage_text(), "{argv:?}");
        }
    }

    #[test]
    fn a_repeated_flag_keeps_the_last_value() {
        let dir = scratch();
        let first = dir.path().join("first.pb");
        let argv = args(&[
            "--producer=//x:alpha",
            "--producer=//x:beta",
            "--group=rust",
            "--group=python",
            "--entry=K|v",
            &format!("--output={}", first.display()),
            &format!("--output={}", out(&dir)),
        ]);
        run::<FakeKind>(&argv).expect("repeated flags resolve to the last value");
        assert_eq!(written(&dir), "//x:beta python K=v");
        assert!(!first.exists(), "only the last output wins");
    }

    #[test]
    fn a_missing_producer_group_or_output_prints_usage() {
        let dir = scratch();
        let base = format!("--output={}", out(&dir));
        for (argv, missing) in [
            (args(&["--group=rust", "--entry=K|v", &base]), "--producer"),
            (
                args(&["--producer=//x:alpha", "--entry=K|v", &base]),
                "--group",
            ),
            (
                args(&["--producer=//x:alpha", "--group=rust", "--entry=K|v"]),
                "--output",
            ),
        ] {
            let error = run::<FakeKind>(&argv).expect_err("an incomplete shard is rejected");
            assert_eq!(error, usage_text(), "{missing}");
        }
        assert!(
            !out_path(&dir).exists(),
            "an incomplete shard writes no file"
        );
    }

    #[test]
    fn the_codec_error_wins_over_a_missing_output() {
        let error = run::<FakeKind>(&args(&[
            "--producer=not-a-label",
            "--group=rust",
            "--entry=K|v",
        ]))
        .expect_err("a bad producer is rejected");
        assert_eq!(
            error,
            WriterError::Codec("invalid producer \"not-a-label\"".to_owned())
        );
    }

    #[test]
    fn a_codec_error_writes_no_file() {
        let dir = scratch();
        let error = run::<FakeKind>(&minimal(&dir, &["--producer=not-a-label"]))
            .expect_err("a bad producer is rejected");
        assert!(matches!(error, WriterError::Codec(_)), "{error:?}");
        assert!(!out_path(&dir).exists(), "a rejected shard writes no file");
    }

    #[test]
    fn an_unwritable_output_surfaces_the_io_error() {
        let dir = scratch();
        let blocked = dir.path().join("blocked");
        fs::create_dir_all(&blocked).expect("a directory blocks the write");
        let argv = args(&[
            "--producer=//x:alpha",
            "--group=rust",
            "--entry=K|v",
            &format!("--output={}", blocked.display()),
        ]);
        let error = run::<FakeKind>(&argv).expect_err("writing over a directory fails");
        let named = format!("cannot write {}: ", blocked.display());
        assert!(
            matches!(&error, &WriterError::Io(ref detail) if detail.starts_with(&named) && detail.len() > named.len()),
            "want an io error naming the directory, got {error:?}"
        );
        assert!(blocked.is_dir(), "the directory survives");
    }
}
