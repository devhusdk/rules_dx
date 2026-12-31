use core::time::Duration;
use std::env;
use std::fs;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

use dx_process_core::capture::run_checked;

const GH_TIMEOUT: Duration = Duration::from_secs(600);

const USAGE: &str = "usage: fill_pins_bin <tag> (--manifest FILE... | --check [--dir DIR]) [--pins PATH] [--repo OWNER/NAME] [--platforms JSON]";

struct Options {
    check: bool,
    dir: Option<PathBuf>,
    manifests: Vec<PathBuf>,
    pins: PathBuf,
    platforms: Option<Vec<String>>,
    repo: String,
    tag: String,
}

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
    let Options {
        check,
        dir,
        manifests,
        pins,
        platforms,
        repo,
        tag,
    } = parse_args(env::args().skip(1))?;
    let text = fill_pins::read(&pins)?;
    if !check {
        let texts = read_manifests(&manifests)?;
        write_file(
            &pins,
            &fill_pins::fill_from_manifests(&tag, &texts, &text, &repo, platforms.as_deref())?,
        )?;
        return Ok(format!("wrote {}", pins.display()));
    }
    let scratch = tempfile::Builder::new()
        .prefix("dx-fill-pins-")
        .tempdir()
        .map_err(|error| format!("create scratch dir: {error}"))?;
    let work_dir = dir.unwrap_or_else(|| scratch.path().to_path_buf());
    let fetch = |target: &Path| {
        if target == scratch.path() {
            download(&tag, &format!("{repo}_prebuilts"), target)
        } else {
            Ok(())
        }
    };
    let verify = |manifest: &Path, bundle: &Path| verify(&tag, &repo, manifest, bundle);
    fill_pins::check(
        fill_pins::Check {
            tag: &tag,
            dir: &work_dir,
            current: &text,
            repo: &repo,
            platforms: platforms.as_deref(),
        },
        || fetch(&work_dir),
        verify,
    )
    .map(|()| format!("{} matches {tag}", pins.display()))
}

fn parse_args<I: Iterator<Item = String>>(mut args: I) -> Result<Options, String> {
    let tag = args.next().ok_or(USAGE)?;
    let mut options = Options {
        check: false,
        dir: None,
        manifests: Vec::new(),
        pins: PathBuf::from("cli/prebuilt/pins.bzl"),
        platforms: None,
        repo: "devhusdk/rules_dx".to_owned(),
        tag,
    };
    while let Some(flag) = args.next() {
        if flag == "--check" {
            options.check = true;
            continue;
        }
        let value = args.next().ok_or_else(|| format!("{flag} needs a value"))?;
        match flag.as_str() {
            "--dir" => options.dir = Some(PathBuf::from(value)),
            "--pins" => options.pins = PathBuf::from(value),
            "--repo" => options.repo = value,
            "--platforms" => {
                options.platforms = Some(
                    serde_json::from_str(&value)
                        .map_err(|error| format!("--platforms: {error}"))?,
                );
            }
            "--manifest" => options.manifests.push(PathBuf::from(value)),
            _ => return Err(format!("unknown flag {flag}")),
        }
    }
    if !options.check && options.manifests.is_empty() {
        return Err("pass --manifest or --check".to_owned());
    }
    if !options.manifests.is_empty() && (options.check || options.dir.is_some()) {
        return Err("--manifest cannot be combined with --check or --dir".to_owned());
    }
    Ok(options)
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
        let _with_pattern: &mut Command = command.args(["--pattern", name]);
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
