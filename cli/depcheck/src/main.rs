//! Depcheck.

use clap::{Parser, Subcommand};
use dx_ecosystems::Language;
use dx_error::DxError;
use std::env;
use std::ffi::OsString;
use std::io::{self, Write as _};
use std::path::PathBuf;
use std::process::ExitCode;

#[derive(Subcommand)]
#[expect(clippy::large_enum_variant, reason = "clap parses one command per run")]
enum Command {
    Consistency {
        #[arg(long, value_parser = dx_depcheck::language_named)]
        ecosystem: Language,
        #[arg(long)]
        manifest: PathBuf,
        #[arg(long)]
        lock: PathBuf,
    },
    Locks {
        #[arg(long)]
        cargo_manifest: PathBuf,
        #[arg(long)]
        cargo_lock: PathBuf,
        #[arg(long)]
        uv_manifest: PathBuf,
        #[arg(long)]
        uv_lock: PathBuf,
        #[arg(long)]
        pnpm_manifest: PathBuf,
        #[arg(long)]
        pnpm_lock: PathBuf,
        #[arg(long)]
        go_manifest: PathBuf,
        #[arg(long)]
        go_lock: PathBuf,
        #[arg(long)]
        maven_artifacts: PathBuf,
        #[arg(long)]
        maven_lock: PathBuf,
        #[arg(long)]
        paket_manifest: PathBuf,
        #[arg(long)]
        paket_lock: PathBuf,
        #[arg(long)]
        ruby_manifest: PathBuf,
        #[arg(long)]
        ruby_lock: PathBuf,
    },
    Usage {
        #[arg(long, value_parser = dx_depcheck::language_named)]
        ecosystem: Language,
        #[arg(long)]
        manifest: PathBuf,
        #[arg(long)]
        sources: PathBuf,
    },
}

// LCOV_EXCL_START - reason: clap schema, issue: 1055
#[derive(Parser)]
#[command(name = "depcheck")]
struct Cli {
    #[command(subcommand)]
    cmd: Command,
}

// LCOV_EXCL_STOP - reason: end clap schema, issue: 1055

fn emit(out: &str, err: &str) {
    let _stdout: io::Result<()> = io::stdout().lock().write_all(out.as_bytes());
    let _stderr: io::Result<()> = io::stderr().lock().write_all(err.as_bytes());
}

// LCOV_EXCL_START - reason: process shim, issue: 1055
fn main() -> ExitCode {
    match run_from(env::args_os()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => error.into(),
    }
}

fn run_from<I, T>(args: I) -> Result<(), DxError>
where
    I: IntoIterator<Item = T>,
    T: Into<OsString> + Clone,
{
    match Cli::parse_from(args).cmd {
        Command::Consistency {
            ecosystem,
            manifest,
            lock,
        } => {
            let mut out = String::new();
            let mut err = String::new();
            let result =
                dx_depcheck::cmd_consistency(ecosystem, &manifest, &lock, &mut out, &mut err);
            emit(&out, &err);
            result
        }
        Command::Usage {
            ecosystem,
            manifest,
            sources,
        } => {
            let mut out = String::new();
            let mut err = String::new();
            let result = dx_depcheck::cmd_usage(ecosystem, &manifest, &sources, &mut out, &mut err);
            emit(&out, &err);
            result
        }
        Command::Locks {
            cargo_manifest,
            cargo_lock,
            uv_manifest,
            uv_lock,
            pnpm_manifest,
            pnpm_lock,
            go_manifest,
            go_lock,
            maven_artifacts,
            maven_lock,
            paket_manifest,
            paket_lock,
            ruby_manifest,
            ruby_lock,
        } => {
            let mut out = String::new();
            let mut err = String::new();
            let result = dx_depcheck::cmd_locks(
                &dx_depcheck::WorkspaceLocks {
                    cargo_manifest: &cargo_manifest,
                    cargo_lock: &cargo_lock,
                    uv_manifest: &uv_manifest,
                    uv_lock: &uv_lock,
                    pnpm_manifest: &pnpm_manifest,
                    pnpm_lock: &pnpm_lock,
                    go_manifest: &go_manifest,
                    go_lock: &go_lock,
                    maven_artifacts: &maven_artifacts,
                    maven_lock: &maven_lock,
                    paket_manifest: &paket_manifest,
                    paket_lock: &paket_lock,
                    ruby_manifest: &ruby_manifest,
                    ruby_lock: &ruby_lock,
                },
                &mut out,
                &mut err,
            );
            emit(&out, &err);
            result
        }
    }
}

// LCOV_EXCL_STOP - reason: end process shim, issue: 1055

#[cfg(test)]
mod tests {
    use super::*;
    use dx_ecosystems::Ecosystem;
    use dx_error::ErrorKind;
    use std::fs;

    const ECOSYSTEMS: [&str; 26] = [
        "rust",
        "python",
        "js",
        "ts",
        "go",
        "java",
        "kotlin",
        "scala",
        "csharp",
        "fsharp",
        "cc",
        "ruby",
        "perl",
        "zig",
        "julia",
        "dart",
        "php",
        "elixir",
        "erlang",
        "fortran",
        "d",
        "haskell",
        "swift",
        "powershell",
        "lua",
        "ocaml",
    ];

    #[test]
    fn a_consistent_pair_prints_the_ok_line_and_exits_zero() {
        let dir = tempfile::tempdir().expect("scratch");
        let manifest = dir.path().join(Ecosystem::Cargo.manifest_name());
        fs::write(
            &manifest,
            "[package]\nname = \"hello\"\nversion = \"0.0.0\"\nedition = \"2021\"\n\n\
             [dependencies]\nanyhow = \"1\"\n",
        )
        .expect("manifest");
        let lock = dir.path().join(Ecosystem::Cargo.lockfiles()[0].as_str());
        fs::write(
            &lock,
            "version = 4\n\n[[package]]\nname = \"hello\"\nversion = \"0.0.0\"\n\n\
             [[package]]\nname = \"anyhow\"\nversion = \"1.0.0\"\n\
             source = \"registry+https://github.com/rust-lang/crates.io-index\"\n\
             checksum = \"fixture\"\n",
        )
        .expect("lock");
        let result = run_from([
            "depcheck".to_owned(),
            "consistency".to_owned(),
            format!("--manifest={}", manifest.display()),
            format!("--lock={}", lock.display()),
            "--ecosystem=rust".to_owned(),
        ]);
        assert_eq!(result, Ok(()));
    }

    #[test]
    fn clap_rejects_an_unknown_ecosystem_once_and_without_a_repeated_sentence() {
        let err = Cli::try_parse_from([
            "depcheck",
            "consistency",
            "--ecosystem=bogus",
            "--manifest=/m",
            "--lock=/l",
        ])
        .err()
        .expect("unknown ecosystem must be rejected");
        let text = err.to_string();
        assert_eq!(
            text.matches("invalid value").count(),
            1,
            "clap already prefixes the flag, so the parser must not repeat it: {text}"
        );
        assert!(
            text.contains("unknown ecosystem: bogus"),
            "the parser must name the offender: {text}"
        );
    }

    #[test]
    fn consistency_dispatch_reports_a_missing_manifest_instead_of_a_usage_error() {
        let err = run_from([
            "depcheck".to_owned(),
            "consistency".to_owned(),
            "--ecosystem=rust".to_owned(),
            format!(
                "--manifest=/nonexistent/{}",
                Ecosystem::Cargo.manifest_name()
            ),
            format!("--lock=/nonexistent/{}", Ecosystem::Cargo.lockfiles()[0]),
        ])
        .expect_err("missing manifest");
        assert_eq!(err.kind(), ErrorKind::Usage);
    }

    #[test]
    fn every_documented_ecosystem_name_round_trips() {
        for name in ECOSYSTEMS {
            let eco = Language::parse(name).unwrap_or_else(|| panic!("{name} must parse"));
            assert_eq!(eco.name(), name);
        }
    }

    fn lock_args(name: &str) -> Vec<String> {
        let mut args = vec!["depcheck".to_owned(), "locks".to_owned()];
        for flag in [
            "cargo-manifest",
            "cargo-lock",
            "uv-manifest",
            "uv-lock",
            "pnpm-manifest",
            "pnpm-lock",
            "go-manifest",
            "go-lock",
            "maven-artifacts",
            "maven-lock",
            "paket-manifest",
            "paket-lock",
            "ruby-manifest",
            "ruby-lock",
        ] {
            args.push(format!("--{flag}"));
            args.push(format!("/nonexistent/{name}"));
        }
        args
    }

    #[test]
    fn locks_dispatch_reports_the_first_unreadable_lock() {
        let err = run_from(lock_args("missing")).expect_err("missing locks");
        assert_eq!(err.kind(), ErrorKind::Usage);
    }
}
