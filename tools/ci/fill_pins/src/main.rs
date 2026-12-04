//! Fills or checks the prebuilt pins from a release.

#![deny(clippy::indexing_slicing, clippy::string_slice)]

use core::time::Duration;
use std::env;
use std::fs;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

use dx_process::capture::run_checked;

const GH_TIMEOUT: Duration = Duration::from_secs(600);

const USAGE: &str = "usage: fill_pins_bin <tag> [--check [--filled]] [--dir DIR] [--pins PATH] [--runtimes PATH] [--inputs PATH] [--expect-inputs PATH] [--repo OWNER/NAME] [--manifest FILE]...";

fn main() -> ExitCode {
    match run() {
        Ok(message) => {
            let _ignored: io::Result<()> = writeln!(io::stdout(), "dx-ci: {message}");
            ExitCode::SUCCESS
        }
        Err(message) => {
            let _ignored: io::Result<()> = writeln!(io::stderr(), "dx-ci: {message}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<String, String> {
    if let Some(dir) = env::var_os("BUILD_WORKING_DIRECTORY") {
        env::set_current_dir(&dir)
            .map_err(|error| format!("cannot enter {}: {error}", dir.display()))?;
    }
    let mut args = env::args().skip(1);
    let tag = args.next().ok_or(USAGE)?;
    let mut repo = "devhusdk/rules_dx".to_owned();
    let mut manifests = Vec::new();
    let mut filled = false;
    let mut dir = None;
    let mut pins = PathBuf::from("cli/prebuilt/pins.bzl");
    let mut runtimes = PathBuf::from("cc/llvm/runtimes_prebuilt.json");
    let mut inputs = PathBuf::from("cli/prebuilt/inputs.json");
    let mut check = false;
    let mut expect_inputs = None;
    while let Some(flag) = args.next() {
        if flag == "--check" {
            check = true;
            continue;
        }
        if flag == "--filled" {
            filled = true;
            continue;
        }
        let value = args.next().ok_or_else(|| format!("{flag} needs a value"))?;
        match flag.as_str() {
            "--dir" => dir = Some(PathBuf::from(value)),
            "--pins" => pins = PathBuf::from(value),
            "--runtimes" => runtimes = PathBuf::from(value),
            "--inputs" => inputs = PathBuf::from(value),
            "--expect-inputs" => expect_inputs = Some(PathBuf::from(value)),
            "--repo" => repo = value,
            "--manifest" => manifests.push(PathBuf::from(value)),
            _ => return Err(format!("unknown flag {flag}")),
        }
    }
    if filled && !check {
        return Err("--filled only works with --check".to_owned());
    }
    if expect_inputs.is_some() && (check || !manifests.is_empty()) {
        return Err("--expect-inputs only works when filling from a release".to_owned());
    }
    if !manifests.is_empty() && (check || dir.is_some()) {
        return Err("--manifest cannot be combined with --check or --dir".to_owned());
    }
    let text = fill_pins::read(&pins)?;
    let inputs_text = fill_pins::read(&inputs)?;
    let write = |pinned: fill_pins::Pinned| {
        write_file(&pins, &pinned.pins_bzl)?;
        write_file(&runtimes, &pinned.runtimes)?;
        Ok(format!(
            "wrote {} and {}",
            pins.display(),
            runtimes.display()
        ))
    };
    if !manifests.is_empty() {
        let texts = read_manifests(&manifests)?;
        return write(fill_pins::fill_from_manifests(
            &tag,
            &texts,
            &text,
            &inputs_text,
            &repo,
        )?);
    }
    let scratch = tempfile::Builder::new()
        .prefix("dx-fill-pins-")
        .tempdir()
        .map_err(|error| format!("create scratch dir: {error}"))?;
    let work_dir = dir.unwrap_or_else(|| scratch.path().to_path_buf());
    let fetch = |target: &Path| {
        if target == scratch.path() {
            download(&tag, &repo, target)
        } else {
            Ok(())
        }
    };
    let verify = |manifest: &Path, bundle: &Path| verify(&tag, &repo, manifest, bundle);
    if check {
        let current = fill_pins::Pinned {
            pins_bzl: text,
            runtimes: fill_pins::read(&runtimes)?,
        };
        fill_pins::check(
            &tag,
            &work_dir,
            &current,
            &inputs_text,
            &repo,
            filled,
            || fetch(&work_dir),
            verify,
        )
        .map(|()| format!("{} and {} match {tag}", pins.display(), runtimes.display()))
    } else {
        if let Some(expected) = expect_inputs.as_deref() {
            fill_pins::same_inputs(&tag, &inputs_text, &fill_pins::read(expected)?)?;
        }
        fetch(&work_dir)?;
        write(fill_pins::fill(
            &tag,
            &work_dir,
            &text,
            &inputs_text,
            &repo,
            verify,
        )?)
    }
}

fn read_manifests(manifests: &[PathBuf]) -> Result<Vec<(String, String)>, String> {
    manifests
        .iter()
        .map(|path| Ok((path.display().to_string(), fill_pins::read(path)?)))
        .collect()
}

fn write_file(path: &Path, text: &str) -> Result<(), String> {
    fs::write(path, text).map_err(|error| format!("write {}: {error}", path.display()))
}

fn download(tag: &str, repo: &str, dir: &Path) -> Result<(), String> {
    let mut command = Command::new("gh");
    let _configured: &mut Command = command
        .args(["release", "download", tag, "--repo", repo, "--dir"])
        .arg(dir);
    for name in fill_pins::MANIFESTS.iter().chain([&fill_pins::BUNDLE]) {
        let _configured: &mut Command = command.args(["--pattern", name]);
    }
    run_command(&mut command)
}

fn verify(tag: &str, repo: &str, manifest: &Path, bundle: &Path) -> Result<(), String> {
    let mut command = Command::new("gh");
    let _configured: &mut Command = command
        .args(["attestation", "verify"])
        .arg(manifest)
        .arg("--bundle")
        .arg(bundle)
        .args(["--repo", repo])
        .args([
            "--cert-identity",
            &format!("https://github.com/{repo}/.github/workflows/release.yml@refs/tags/{tag}"),
        ])
        .args([
            "--cert-oidc-issuer",
            "https://token.actions.githubusercontent.com",
        ])
        .args(["--source-ref", &format!("refs/tags/{tag}")])
        .arg("--deny-self-hosted-runners");
    run_command(&mut command)
}

fn run_command(command: &mut Command) -> Result<(), String> {
    run_checked(command, GH_TIMEOUT)
        .map(|_| ())
        .map_err(|error| error.to_string())
}
