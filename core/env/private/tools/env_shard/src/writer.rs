use crate::proto::{DxEnvEntry, DxEnvShard};
use dx_shard_writer::ShardKind;
use std::ffi::OsString;

struct EnvKind;

impl ShardKind for EnvKind {
    const ENTRY_SHAPE: &'static str = crate::ENTRY_SHAPE;
    const GROUP_FLAG: &'static str = "integration";
    const PROGRAM: &'static str = "env_shard_writer";
    const USAGE: &'static str = "usage: env_shard_writer --producer LABEL --integration LANG --entry KEY|VALUE[|EXEC_PATH] [--entry ...] --output OUT";

    type Entry = DxEnvEntry;
    type Error = crate::Error;
    type Shard = DxEnvShard;

    fn encode(shard: &DxEnvShard) -> Result<Vec<u8>, crate::Error> {
        crate::encode_validated(shard)
    }

    fn parse_entry(raw: &str) -> Option<DxEnvEntry> {
        crate::parse_entry(raw)
    }

    fn shard(producer: String, group: String, entries: Vec<DxEnvEntry>) -> DxEnvShard {
        crate::shard(producer, group, entries)
    }
}

#[must_use]
#[inline]
pub fn run_process(args: &[OsString]) -> i32 {
    dx_shard_writer::run_process::<EnvKind>(args)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::decode_validated;
    use dx_shard_writer::{WriterError, run};
    use dx_testing::{CommandExt as _, assert_exit_code};
    use std::fs;
    use std::process::{Command, Output};

    fn args(values: &[&str]) -> Vec<String> {
        values.iter().map(|value| (*value).to_owned()).collect()
    }

    fn minimal(dir: &dx_test_scratch::TempDir, extra: &[&str]) -> Vec<String> {
        let mut argv = args(&[
            "--producer=//core/env:alpha",
            "--integration=rust",
            "--entry=TOKEN|secret",
        ]);
        argv.extend(args(extra));
        argv.push(format!(
            "--output={}",
            dir.path().join("shard.dxenv.pb").display()
        ));
        argv
    }

    fn written(dir: &dx_test_scratch::TempDir) -> DxEnvShard {
        let bytes = fs::read(dir.path().join("shard.dxenv.pb")).expect("shard written");
        decode_validated(&bytes).expect("written shard decodes")
    }

    #[test]
    fn both_entry_arities_round_trip_through_the_writer() {
        for (raw, key, value, exec_path) in [
            ("ONE|1", "ONE", "1", ""),
            ("TWO|2|out/two.txt", "TWO", "2", "out/two.txt"),
        ] {
            let dir = dx_test_scratch::tempdir("dx-env-shard-");
            run::<EnvKind>(&minimal(&dir, &[&format!("--entry={raw}")]))
                .unwrap_or_else(|error| panic!("entry {raw:?} must write: {error}"));
            let shard = written(&dir);
            assert_eq!(shard.producer, "//core/env:alpha");
            assert_eq!(shard.integration, "rust");
            let entry = shard
                .entries
                .into_iter()
                .find(|entry| entry.key == key)
                .unwrap_or_else(|| panic!("entry {raw:?} must survive the round trip"));
            assert_eq!(entry.value, value);
            assert_eq!(entry.exec_path, exec_path);
        }
    }

    #[test]
    fn a_bad_entry_arity_names_the_wanted_shape() {
        let dir = dx_test_scratch::tempdir("dx-env-shard-");
        let error = run::<EnvKind>(&minimal(&dir, &["--entry=only-one-part"]))
            .expect_err("a one-part entry is rejected");
        assert_eq!(
            error.to_string(),
            "bad --entry \"only-one-part\": want KEY|VALUE[|EXEC_PATH]"
        );
    }

    #[test]
    fn a_missing_output_prints_the_env_usage() {
        let error = run::<EnvKind>(&args(&[
            "--producer=//core/env:alpha",
            "--integration=rust",
            "--entry=TOKEN|secret",
        ]))
        .expect_err("a missing output is rejected");
        assert_eq!(
            error,
            WriterError::Usage(
                "usage: env_shard_writer --producer LABEL --integration LANG --entry KEY|VALUE[|EXEC_PATH] [--entry ...] --output OUT"
                    .to_owned()
            )
        );
    }

    #[test]
    fn an_invalid_producer_surfaces_the_codec_error() {
        let dir = dx_test_scratch::tempdir("dx-env-shard-");
        let error = run::<EnvKind>(&minimal(&dir, &["--producer=not-a-label"]))
            .expect_err("a producer without // or @ is rejected");
        assert_eq!(
            error,
            WriterError::Codec("invalid producer \"not-a-label\": want a // or @ label".to_owned())
        );
    }

    #[test]
    fn duplicate_keys_are_rejected_by_the_codec() {
        let dir = dx_test_scratch::tempdir("dx-env-shard-");
        let error = run::<EnvKind>(&minimal(&dir, &["--entry=TOKEN|other"]))
            .expect_err("a duplicate key is rejected");
        assert_eq!(
            error,
            WriterError::Codec("duplicate key for //core/env:alpha \"TOKEN\"".to_owned())
        );
    }

    fn run_binary(argv: &[OsString]) -> Output {
        Command::new(dx_testing::env_file("DX_ENV_SHARD_WRITER"))
            .arg(EnvKind::PROGRAM)
            .args(argv)
            .run_output()
            .expect("run env_shard_writer")
    }

    #[test]
    fn the_binary_writes_the_shard_it_is_given() {
        let dir = dx_test_scratch::tempdir("dx-env-shard-");
        let output = run_binary(
            &minimal(&dir, &[])
                .into_iter()
                .map(OsString::from)
                .collect::<Vec<_>>(),
        );
        assert_exit_code(&output, 0);
        assert_eq!(written(&dir).producer, "//core/env:alpha");
    }

    #[test]
    fn the_binary_exits_with_the_usage_code_on_bad_arguments() {
        for (argument, wanted) in [
            (OsString::from("--bogus"), "unknown argument"),
            (dx_test_scratch::non_utf8_name("", ""), "is not valid UTF-8"),
        ] {
            let output = run_binary(&[argument]);
            assert_exit_code(&output, 2);
            let stderr = String::from_utf8_lossy(&output.stderr);
            assert!(stderr.contains(wanted), "{stderr}");
        }
    }
}
