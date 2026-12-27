use crate::Env;
use crate::api_compat::{
    ApiCheckError, ApiCheckMode, Baseline, Outcome, changes_or_failure, conclude, export_git_dir,
    fetch_with, highest_below, previous_git_tag, workspace_dir,
};
use crate::http;
use crate::run;
use crate::run::{
    DeployRun, OwnerGate, PUBLISH_CHILD_ENV_KEEP, Refusal, Secrets, deploy_build_mode, exit_text,
    placeholder_refusal, resolve_version, run_publish, scrubbed_command,
};
use crate::stage::{
    StageError, package_relative_paths, stage_mapped, tempfile_stage_dir, which_on_path,
};
use core::error;
use core::fmt;
use dx_atomic_fs::path_io::{self, PathIoError};
use dx_ecosystems::Ecosystem;
use dx_path::host::Os;
use dx_path_resolve::lookup;
use dx_process_core::capture::RunError;
use std::env::JoinPathsError;
use std::ffi::OsStr;
use std::fs;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};

const PUB_CHILD_ENV_EXTRA: &[&str] = &["PUB_CACHE", "PUB_HOSTED_URL", "FLUTTER_ROOT"];

const PUB_FAILURE_LINES: usize = 40;

pub(crate) const PUB_GATE: OwnerGate = OwnerGate {
    tool: "pub_deploy",
    action: "publish",
    credentials: &["PUB_API_TOKEN"],
    approved: "PUB_PUBLISH_APPROVED",
};

type Tools = (PathBuf, PathBuf);

#[derive(Debug)]
enum PubError {
    ApiCheck(ApiCheckError),
    Apitool(RunError),
    BadFlutterDart {
        path: PathBuf,
    },
    BaselineExport(ApiCheckError),
    FlutterSdk(io::Error),
    InvalidBaseline {
        baseline: String,
    },
    Io(PathIoError),
    JoinPaths(JoinPathsError),
    NameMismatch {
        found: Option<String>,
        target: String,
    },
    NoChangelog,
    NoChangelogHeading {
        version: String,
    },
    Refused(Refusal),
    Run(RunError),
    Stage(StageError),
    TempDir(io::Error),
    ToolFailed {
        lines: Vec<String>,
        status: String,
        step: &'static str,
    },
    ToolNotFound {
        tool: &'static str,
    },
}

struct PubRelease<'src> {
    name: &'src str,
    registry_url: &'src str,
    version: &'src str,
}

struct FlutterTools {
    apitool: PathBuf,
    dart: PathBuf,
    root: PathBuf,
}

#[derive(Debug)]
pub(crate) struct PubApiCheck<'api> {
    pub apitool_rloc: &'api str,
    pub baseline: &'api str,
    pub dart_rloc: &'api str,
    pub flutter_apitool_rloc: &'api str,
    pub flutter_dart_rloc: &'api str,
    pub flutter_root_rloc: &'api str,
    pub mode: &'api str,
    pub package_dir: &'api str,
}

impl fmt::Display for PubError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::Stage(ref source) => write!(f, "pub_deploy: {source}"),
            Self::Io(ref source) => write!(f, "pub_deploy: {source}"),
            Self::TempDir(ref source) => write!(f, "pub_deploy: {source}"),
            Self::Refused(ref source) => write!(f, "{source}"),
            Self::NameMismatch {
                ref found,
                ref target,
            } => write!(
                f,
                "pub_deploy: {} is {}, target is {target}; refusing",
                manifest_name(),
                found.as_deref().unwrap_or("(missing)")
            ),
            Self::NoChangelog => {
                f.write_str("pub_deploy: package has no CHANGELOG.md; pub.dev wants one")
            }
            Self::NoChangelogHeading { ref version } => write!(
                f,
                "pub_deploy: CHANGELOG.md has no heading for version {version}"
            ),
            Self::Run(ref source) => write!(f, "pub_deploy: {source}"),
            Self::ToolFailed {
                step,
                ref status,
                ref lines,
            } => {
                write!(f, "pub_deploy: {step} failed with {status}")?;
                for line in lines {
                    write!(f, "\npub: {line}")?;
                }
                Ok(())
            }
            Self::ToolNotFound { tool } => {
                write!(
                    f,
                    "pub_deploy: '{tool}' CLI not found on PATH; install it, or run dx deploy without --apply to only stage the files"
                )
            }
            Self::InvalidBaseline { ref baseline } => {
                write!(f, "pub_deploy: invalid api_baseline '{baseline}'")
            }
            Self::FlutterSdk(ref source) => write!(f, "pub_deploy: flutter SDK: {source}"),
            Self::BadFlutterDart { ref path } => {
                write!(f, "pub_deploy: bad flutter dart {}", path.display())
            }
            Self::BaselineExport(ref source) => {
                write!(f, "pub_deploy: api compat: {source}")
            }
            Self::JoinPaths(ref source) => write!(f, "pub_deploy: {source}"),
            Self::Apitool(ref source) => write!(f, "pub_deploy: dart_apitool: {source}"),
            Self::ApiCheck(ref source) => write!(f, "{source}"),
        }
    }
}

impl error::Error for PubError {
    fn source(&self) -> Option<&(dyn error::Error + 'static)> {
        match *self {
            Self::ApiCheck(ref source) | Self::BaselineExport(ref source) => Some(source),
            Self::Apitool(ref source) | Self::Run(ref source) => Some(source),
            Self::FlutterSdk(ref source) | Self::TempDir(ref source) => Some(source),
            Self::Io(ref source) => Some(source),
            Self::JoinPaths(ref source) => Some(source),
            Self::Refused(ref source) => Some(source),
            Self::Stage(ref source) => Some(source),
            Self::BadFlutterDart { .. }
            | Self::InvalidBaseline { .. }
            | Self::NameMismatch { .. }
            | Self::NoChangelog
            | Self::NoChangelogHeading { .. }
            | Self::ToolFailed { .. }
            | Self::ToolNotFound { .. } => None,
        }
    }
}

fn manifest_name() -> &'static str {
    Ecosystem::Pub.manifest_name()
}

fn pub_package_paths(package_files: &[PathBuf]) -> io::Result<Vec<(PathBuf, String)>> {
    package_relative_paths(package_files, manifest_name(), "pub package")
}

fn pubspec_field(text: &str, key: &str) -> Option<String> {
    for line in text.lines() {
        let Some(rest) = line
            .strip_prefix(key)
            .and_then(|tail| tail.strip_prefix(':'))
        else {
            continue;
        };
        let value = rest.split(" #").next().unwrap_or("").trim();
        let unquoted = ['"', '\'']
            .iter()
            .find_map(|quote| {
                let inner = value.strip_prefix(*quote)?;
                inner.strip_suffix(*quote)
            })
            .unwrap_or(value);
        return (!unquoted.is_empty()).then(|| unquoted.to_owned());
    }
    None
}

fn pubspec_is_flutter(text: &str) -> bool {
    text.lines().any(|line| line.starts_with("flutter:"))
}

fn pubspec_refusal(text: &str, package_name: &str) -> Option<PubError> {
    let name = pubspec_field(text, "name");
    if name.as_deref() == Some(package_name) {
        return None;
    }
    Some(PubError::NameMismatch {
        found: name,
        target: package_name.to_owned(),
    })
}

fn changelog_refusal(changelog: Option<&str>, version: &str) -> Option<PubError> {
    let Some(text) = changelog else {
        return Some(PubError::NoChangelog);
    };
    let has_heading = text.lines().any(|line| {
        line.starts_with('#')
            && line
                .trim_start_matches('#')
                .split(|ch: char| ch.is_whitespace() || matches!(ch, '[' | ']' | '(' | ')'))
                .any(|word| word.trim_start_matches('v') == version)
    });
    (!has_heading).then(|| PubError::NoChangelogHeading {
        version: version.to_owned(),
    })
}

fn pub_checked_stage(
    mapped: &[(PathBuf, String)],
    staging: &Path,
    package_name: &str,
    version: &str,
) -> Result<(bool, String), PubError> {
    stage_mapped(mapped, staging).map_err(PubError::Stage)?;
    let pubspec = path_io::read_to_string(&staging.join(manifest_name())).map_err(PubError::Io)?;
    if let Some(error) = pubspec_refusal(&pubspec, package_name) {
        return Err(error);
    }
    let resolved = resolve_version(
        "pub_deploy",
        manifest_name(),
        pubspec_field(&pubspec, "version").as_deref(),
        version,
    )
    .map_err(PubError::Refused)?;
    let path = staging.join("CHANGELOG.md");
    let changelog = path_io::if_exists(fs::read_to_string(&path))
        .map_err(|source| PubError::Io(PathIoError::Read { path, source }))?;
    if let Some(error) = changelog_refusal(changelog.as_deref(), &resolved) {
        return Err(error);
    }
    Ok((pubspec_is_flutter(&pubspec), resolved))
}

const fn tool_name(flutter: bool) -> &'static str {
    if flutter { "flutter" } else { "dart" }
}

fn tool_failed(step: &'static str, status: String, out: &[u8], token: &str) -> PubError {
    let text = run::pages_redact(&String::from_utf8_lossy(out), token);
    PubError::ToolFailed {
        step,
        status,
        lines: run::tail_lines(text.lines(), PUB_FAILURE_LINES),
    }
}

fn pub_dry_run(env: &Env, program: &Path, staging: &Path) -> Result<(), PubError> {
    let mut cmd = scrubbed_command(
        env,
        program,
        &[PUBLISH_CHILD_ENV_KEEP, PUB_CHILD_ENV_EXTRA],
        &[],
    );
    let _unused272 = cmd
        .current_dir(staging)
        .args(["pub", "publish", "--dry-run"]);
    let output = run_publish(&mut cmd).map_err(PubError::Run)?;
    if output.success() {
        return Ok(());
    }
    let status = exit_text(&output);
    let mut both = output.stdout;
    both.extend_from_slice(&output.stderr);
    Err(tool_failed("pub publish --dry-run", status, &both, ""))
}

fn pub_publish(
    env: &Env,
    program: &Path,
    staging: &Path,
    cache: &Path,
    registry_url: &str,
    token: &str,
) -> Result<(), PubError> {
    let command = || {
        let mut cmd = scrubbed_command(
            env,
            program,
            &[PUBLISH_CHILD_ENV_KEEP, &["FLUTTER_ROOT"]],
            &[
                ("PUB_CACHE", cache.to_str().unwrap_or("")),
                ("PUB_TOKEN", token),
            ],
        );
        let _unused302 = cmd.current_dir(staging);
        cmd
    };
    let mut add = command();
    let _unused306 = add.args([
        "pub",
        "token",
        "add",
        registry_url,
        "--env-var",
        "PUB_TOKEN",
    ]);
    let added = run_publish(&mut add).map_err(PubError::Run)?;
    if !added.success() {
        let status = exit_text(&added);
        let mut both = added.stdout;
        both.extend_from_slice(&added.stderr);
        return Err(tool_failed("pub token add", status, &both, token));
    }
    let mut publish = command();
    let _unused322 = publish.args(["pub", "publish", "--force"]);
    let output = run_publish(&mut publish).map_err(PubError::Run)?;
    let status = exit_text(&output);
    let success = output.success();
    let mut both = output.stdout;
    both.extend_from_slice(&output.stderr);
    if success {
        return Ok(());
    }
    Err(tool_failed("pub publish", status, &both, token))
}

fn pub_build_package(
    mapped: &[(PathBuf, String)],
    outdir: &Path,
    package_name: &str,
) -> Result<PathBuf, PubError> {
    let house = outdir.join(format!("{package_name}-package"));
    path_io::create_dir_all(&house).map_err(PubError::Io)?;
    stage_mapped(mapped, &house).map_err(PubError::Stage)?;
    Ok(house)
}

fn apitool_changes(report: &str) -> Option<Vec<String>> {
    fn walk(node: &serde_json::Value, path: &mut Vec<String>, out: &mut Vec<String>) {
        for child in node["children"].as_array().into_iter().flatten() {
            if let Some(description) = child["changeDescription"].as_str() {
                let code = child["changeCode"].as_str().unwrap_or("?");
                let at = if path.is_empty() {
                    String::new()
                } else {
                    format!("{}: ", path.join(" > "))
                };
                out.push(format!("{at}{description} ({code})"));
            } else {
                path.push(child["label"].as_str().unwrap_or("?").to_owned());
                walk(child, path, out);
                drop(path.pop());
            }
        }
    }
    let json: serde_json::Value = serde_json::from_str(report).ok()?;
    let mut out = Vec::new();
    let breaking = json
        .pointer("/report/breakingChanges")
        .cloned()
        .unwrap_or_default();
    walk(&breaking, &mut Vec::new(), &mut out);
    Some(out)
}

fn pub_previous_version(body: &[u8], next: &str) -> Option<String> {
    let json: serde_json::Value = serde_json::from_slice(body).ok()?;
    let versions = json
        .get("versions")?
        .as_array()?
        .iter()
        .filter(|entry| !entry["retracted"].as_bool().unwrap_or(false));
    highest_below(versions.filter_map(|entry| entry["version"].as_str()), next)
}

fn pub_api_check(
    env: &Env,
    client: &dx_http::Client,
    (dart, apitool): (&Path, &Path),
    flutter: Option<&FlutterTools>,
    (package_name, version): (&str, &str),
    (staging, registry_url): (&Path, &str),
    (baseline, package_dir): (&str, &str),
) -> Result<Outcome, PubError> {
    let parsed_baseline = Baseline::parse(baseline).ok_or_else(|| PubError::InvalidBaseline {
        baseline: baseline.to_owned(),
    })?;
    let pubspec = path_io::read_to_string(&staging.join(manifest_name())).map_err(PubError::Io)?;
    let needs_flutter =
        pubspec_is_flutter(&pubspec) || pubspec.lines().any(|line| line.trim() == "sdk: flutter");
    if needs_flutter && flutter.is_none() {
        return Ok(Outcome::Skipped(
            "flutter packages need the pinned flutter SDK".to_owned(),
        ));
    }
    let work = tempfile_stage_dir("pub-api-").map_err(PubError::TempDir)?;
    let tools = match flutter {
        Some(sdk) if needs_flutter => flutter_sdk_tree(&sdk.dart, &work)
            .map(|tree| (tree, sdk.apitool.as_path(), Some(sdk.root.as_path()))),
        _ => Ok((dart.to_path_buf(), apitool, None)),
    };
    let result = tools.and_then(|(tree, kernel, flutter_root)| {
        pub_api_compare(
            env,
            client,
            (&tree, kernel, flutter_root),
            (package_name, version),
            (staging, registry_url),
            (parsed_baseline, package_dir),
            &work,
        )
    });
    dx_atomic_fs::discard_dir(&work);
    result
}

fn link_or_copy(from: &Path, to: &Path) -> io::Result<()> {
    if from.is_dir() {
        fs::create_dir_all(to)?;
        for entry in fs::read_dir(from)? {
            let name = entry?.file_name();
            link_or_copy(&from.join(&name), &to.join(&name))?;
        }
        return Ok(());
    }
    let real = fs::canonicalize(from)?;
    fs::hard_link(&real, to).or_else(|_| fs::copy(&real, to).map(drop))
}

fn link_entry(from: &Path, to: &Path) -> io::Result<()> {
    dx_os_sys_core::fs::link_entry(from, to).or_else(|_| link_or_copy(from, to))
}

fn write_flutter_shim(bin: &Path, dart: &Path, os: Os) -> io::Result<()> {
    let dart = dart.display().to_string();
    if os == Os::Windows {
        if dart.contains(['%', '"', '^', '!', '\r', '\n']) {
            return Err(io::Error::other(format!(
                "unsafe character in dart path {dart}"
            )));
        }
        return fs::write(
            bin.join("flutter.bat"),
            format!("@echo off\r\n\"{dart}\" %*\r\n"),
        );
    }
    let shim = bin.join("flutter");
    let quoted = dx_process_core::shell::quote(&dart);
    fs::write(&shim, format!("#!/bin/sh\nexec {quoted} \"$@\"\n"))?;
    dx_os_sys_core::fs::set_executable(&shim)
}

fn flutter_sdk_tree(flutter_dart: &Path, work: &Path) -> Result<PathBuf, PubError> {
    let fail = PubError::FlutterSdk;
    let sdk = flutter_dart
        .parent()
        .and_then(Path::parent)
        .ok_or_else(|| PubError::BadFlutterDart {
            path: flutter_dart.to_path_buf(),
        })?;
    let bin = work.join("flutter/bin");
    let dart_sdk = bin.join("cache/dart-sdk");
    fs::create_dir_all(dart_sdk.join("bin")).map_err(fail)?;
    for entry in fs::read_dir(sdk).map_err(fail)? {
        let name = entry.map_err(fail)?.file_name();
        if name != "bin" {
            link_entry(&sdk.join(&name), &dart_sdk.join(&name)).map_err(fail)?;
        }
    }
    let dart_name = dx_path::host::host_filename("dart");
    let runtime_name = dx_path::host::host_filename("dartaotruntime");
    let dart = dart_sdk.join("bin").join(&dart_name);
    for entry in fs::read_dir(sdk.join("bin")).map_err(fail)? {
        let name = entry.map_err(fail)?.file_name();
        let from = sdk.join("bin").join(&name);
        let to = dart_sdk.join("bin").join(&name);
        if name == dart_name.as_str() || name == runtime_name.as_str() {
            link_or_copy(&from, &to).map_err(fail)?;
        } else {
            link_entry(&from, &to).map_err(fail)?;
        }
    }
    write_flutter_shim(&bin, &dart, Os::host()).map_err(fail)?;
    Ok(dart)
}

fn pub_api_compare(
    env: &Env,
    client: &dx_http::Client,
    (dart, apitool, flutter_root): (&Path, &Path, Option<&Path>),
    (package_name, version): (&str, &str),
    (staging, registry_url): (&Path, &str),
    (baseline, package_dir): (Baseline, &str),
    work: &Path,
) -> Result<Outcome, PubError> {
    let (previous, old) = if baseline == Baseline::Git {
        let workspace = workspace_dir(env);
        let tag = match previous_git_tag(&workspace, version) {
            Ok(Some(tag)) => tag,
            Ok(None) => return Ok(Outcome::FirstRelease),
            Err(error) => return Ok(Outcome::Skipped(error.to_string())),
        };
        let dest = work.join("old");
        match export_git_dir(&workspace, package_dir, &tag, &dest, manifest_name()) {
            Ok(true) => {}
            Ok(false) => {
                return Ok(Outcome::Skipped(format!(
                    "no {} at {package_dir} in {tag}",
                    manifest_name()
                )));
            }
            Err(error) => return Err(PubError::BaselineExport(error)),
        }
        (tag, dest.display().to_string())
    } else {
        let url = format!(
            "{}/api/packages/{package_name}",
            registry_url.trim_end_matches('/')
        );
        let body = match fetch_with(client, &url, 16 << 20) {
            Ok(Some(body)) => body,
            Ok(None) => return Ok(Outcome::FirstRelease),
            Err(error) => return Ok(Outcome::Skipped(error.to_string())),
        };
        match pub_previous_version(&body, version) {
            Some(previous) => {
                let old = format!("pub://{package_name}/{previous}");
                (previous, old)
            }
            None => return Ok(Outcome::FirstRelease),
        }
    };
    let cache = work.join("pub-cache");
    let report = work.join("report.json");
    path_io::create_dir_all(&cache).map_err(PubError::Io)?;
    let path = lookup::join_around(
        dart.parent().map(Path::to_path_buf),
        OsStr::new(&env.or_empty("PATH")),
        [],
    )
    .map_err(PubError::JoinPaths)?;
    let mut vars = vec![
        ("PATH", path.to_str().unwrap_or("")),
        ("PUB_CACHE", cache.to_str().unwrap_or("")),
        ("PUB_HOSTED_URL", registry_url),
    ];
    if let Some(root) = flutter_root {
        vars.push(("FLUTTER_ROOT", root.to_str().unwrap_or("")));
    }
    let output = run_publish(
        scrubbed_command(env, dart, &[PUBLISH_CHILD_ENV_KEEP], &vars)
            .current_dir(work)
            .arg(apitool)
            .args(["diff", "--old", &old, "--new"])
            .arg(staging)
            .args(["--version-check-mode", "none", "--report-format", "json"])
            .arg("--report-file-path")
            .arg(&report),
    )
    .map_err(PubError::Apitool)?;
    let text = format!(
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let parsed = fs::read_to_string(&report)
        .ok()
        .and_then(|raw| apitool_changes(&raw));
    let success = output.success() && parsed.is_some();
    Ok(Outcome::Compared {
        previous,
        changes: changes_or_failure(parsed.unwrap_or_default(), success, "dart_apitool", &text),
    })
}

fn pub_tools(
    run: &DeployRun,
    mode: ApiCheckMode,
    api: &PubApiCheck<'_>,
) -> (Option<Tools>, Option<FlutterTools>) {
    let tools =
        if mode == ApiCheckMode::Off || api.dart_rloc.is_empty() || api.apitool_rloc.is_empty() {
            None
        } else {
            run.resolve(api.dart_rloc)
                .zip(run.resolve(api.apitool_rloc))
        };
    let flutter = if tools.is_none() || api.flutter_dart_rloc.is_empty() {
        None
    } else {
        run.resolve(api.flutter_dart_rloc)
            .zip(run.resolve(api.flutter_apitool_rloc))
            .zip(run.resolve(api.flutter_root_rloc))
            .and_then(|((dart, apitool), manifest)| {
                let root = manifest.parent()?.parent()?.parent()?.to_path_buf();
                Some(FlutterTools {
                    apitool,
                    dart,
                    root,
                })
            })
    };
    (tools, flutter)
}

fn pub_api_gate(
    env: &Env,
    mode: ApiCheckMode,
    (tools, flutter): (Option<&Tools>, Option<&FlutterTools>),
    api: &PubApiCheck<'_>,
    (package_name, registry_url): (&str, &str),
    (staging, version): (&Path, &str),
) -> Result<(), PubError> {
    if mode == ApiCheckMode::Off {
        return Ok(());
    }
    let outcome = match tools {
        Some((dart, apitool)) => match http::client() {
            Ok(client) => pub_api_check(
                env,
                &client,
                (dart, apitool),
                flutter,
                (package_name, version),
                (staging, registry_url),
                (api.baseline, api.package_dir),
            ),
            Err(error) => Ok(Outcome::Skipped(error.to_string())),
        },
        None => Ok(Outcome::Skipped(
            "the Dart SDK or dart_apitool is not available".to_owned(),
        )),
    };
    let checked = outcome?;
    conclude("pub_deploy", mode, version, checked).map_err(PubError::ApiCheck)
}

#[cfg(test)]
fn pub_main(
    env: &Env,
    package_rlocs: &[String],
    package_name: &str,
    version: &str,
    registry_url: &str,
    argv: &[String],
) -> i32 {
    let off = PubApiCheck {
        mode: "off",
        baseline: "registry",
        dart_rloc: "",
        apitool_rloc: "",
        flutter_apitool_rloc: "",
        flutter_dart_rloc: "",
        flutter_root_rloc: "",
        package_dir: "",
    };
    pub_main_checked(
        env,
        package_rlocs,
        package_name,
        version,
        registry_url,
        &off,
        argv,
    )
}

pub(crate) fn pub_main_checked(
    env: &Env,
    package_rlocs: &[String],
    package_name: &str,
    version: &str,
    registry_url: &str,
    api: &PubApiCheck<'_>,
    argv: &[String],
) -> i32 {
    let Some(run) = DeployRun::start(
        env,
        "pub_deploy",
        "the package is exactly the files pinned at analysis time",
        argv,
    ) else {
        return 1;
    };
    let mut files = Vec::new();
    for rloc in package_rlocs
        .iter()
        .filter(|candidate| !candidate.is_empty())
    {
        let Some(path) = run.resolve(rloc) else {
            return 1;
        };
        files.push(path);
    }
    let mapped = match pub_package_paths(&files) {
        Ok(mapped) => mapped,
        Err(error) => {
            drop(writeln!(io::stderr(), "pub_deploy: {error}"));
            return 1;
        }
    };
    let Some(mode) = ApiCheckMode::parse(api.mode) else {
        drop(writeln!(
            io::stderr(),
            "pub_deploy: invalid api_compat '{}'",
            api.mode
        ));
        return 1;
    };
    let (tools, flutter) = pub_tools(&run, mode, api);
    let api_check = |stage_dir: &Path, candidate: &str| -> Result<(), PubError> {
        pub_api_gate(
            env,
            mode,
            (tools.as_ref(), flutter.as_ref()),
            api,
            (package_name, registry_url),
            (stage_dir, candidate),
        )
    };
    let live = OwnerGate::requested(|key: &str| env.or_empty(key));
    let secrets = if live {
        let Some(secrets) = PUB_GATE.live_secrets(|key: &str| env.or_empty(key), None) else {
            return 1;
        };
        Some(secrets)
    } else {
        None
    };
    let staging = match tempfile_stage_dir("pub-publish-") {
        Ok(dir) => dir,
        Err(error) => {
            drop(writeln!(io::stderr(), "pub_deploy: {error}"));
            return 1;
        }
    };
    let result = pub_run_checked(
        env,
        &mapped,
        &staging,
        &PubRelease {
            name: package_name,
            version,
            registry_url,
        },
        secrets,
        &api_check,
    );
    dx_atomic_fs::discard_dir(&staging);
    let published_version = match result {
        Ok(done) => done,
        Err(message) => {
            drop(writeln!(io::stderr(), "{message}"));
            return 1;
        }
    };
    if live {
        drop(writeln!(
            io::stdout(),
            "pub_deploy: published {package_name} {published_version}"
        ));
        return 0;
    }
    match pub_build_package(&mapped, run.outdir(), package_name) {
        Ok(house) => {
            drop(writeln!(
                io::stdout(),
                "pub_deploy: staged {package_name} {published_version} (build_mode: {})",
                deploy_build_mode(env)
            ));
            drop(writeln!(io::stdout(), "  package: {}", house.display()));
            0
        }
        Err(message) => {
            drop(writeln!(io::stderr(), "{message}"));
            1
        }
    }
}

fn pub_run_checked(
    env: &Env,
    mapped: &[(PathBuf, String)],
    staging: &Path,
    release: &PubRelease<'_>,
    secrets: Option<Secrets>,
    api_check: &dyn Fn(&Path, &str) -> Result<(), PubError>,
) -> Result<String, PubError> {
    let PubRelease {
        name: package_name,
        version,
        registry_url,
    } = *release;
    let (flutter, resolved) = pub_checked_stage(mapped, staging, package_name, version)?;
    if let Some(error) = secrets
        .as_ref()
        .and_then(|_| placeholder_refusal("pub_deploy", &resolved))
    {
        return Err(PubError::Refused(error));
    }
    api_check(staging, &resolved)?;
    let tool = tool_name(flutter);
    let Some(program) = which_on_path(env, tool) else {
        if secrets.is_some() {
            return Err(PubError::ToolNotFound { tool });
        }
        drop(writeln!(
            io::stdout(),
            "pub_deploy: {tool} not found on PATH; skipped {tool} pub publish --dry-run"
        ));
        return Ok(resolved);
    };
    let Some(live_secrets) = secrets else {
        return pub_dry_run(env, &program, staging).map(|()| resolved);
    };
    pub_dry_run(env, &program, staging)?;
    let cache = tempfile_stage_dir("pub-cache-").map_err(PubError::TempDir)?;
    let published = pub_publish(
        env,
        &program,
        staging,
        &cache,
        registry_url,
        live_secrets.get("PUB_API_TOKEN"),
    );
    dx_atomic_fs::discard_dir(&cache);
    published.map(|()| resolved)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::*;

    const APITOOL_REPORT: &str = include_str!("../testdata/pub/apitool_report.json");

    const PUBSPEC: &str =
        "name: pub_demo # the package\nversion: '1.2.3'\nenvironment:\n  sdk: ^3.0.0\n";

    #[test]
    fn pubspec_must_match_target() {
        assert!(pubspec_refusal(PUBSPEC, "pub_demo").is_none());
        let wrong = pubspec_refusal(PUBSPEC, "other").expect("name refused");
        assert!(
            matches!(&wrong, PubError::NameMismatch { found: Some(found), target }
            if found == "pub_demo" && target == "other")
        );
        assert_eq!(
            wrong.to_string(),
            format!(
                "pub_deploy: {} is pub_demo, target is other; refusing",
                manifest_name()
            )
        );
        let missing = pubspec_refusal("version: 1.2.3\n", "pub_demo").expect("missing");
        assert!(missing.to_string().contains("(missing)"), "{missing}");
        assert!(pubspec_refusal("  name: pub_demo\n", "pub_demo").is_some());
    }

    #[test]
    fn flutter_packages_are_detected() {
        assert!(pubspec_is_flutter(
            "name: a\nflutter:\n  uses-material-design: true\n"
        ));
        assert!(!pubspec_is_flutter(
            "name: a\ndependencies:\n  flutter:\n    sdk: flutter\n"
        ));
    }

    #[test]
    fn changelog_needs_a_version_heading() {
        assert!(changelog_refusal(Some("## 1.2.3\n\n- first\n"), "1.2.3").is_none());
        assert!(changelog_refusal(Some("# [v1.2.3] - 2026\n"), "1.2.3").is_none());
        let unheaded = changelog_refusal(Some("## 1.2.30\n"), "1.2.3").expect("no heading");
        assert!(
            matches!(&unheaded, PubError::NoChangelogHeading { version } if version == "1.2.3")
        );
        assert_eq!(
            unheaded.to_string(),
            "pub_deploy: CHANGELOG.md has no heading for version 1.2.3"
        );
        assert!(changelog_refusal(Some("1.2.3\n"), "1.2.3").is_some());
        let missing = changelog_refusal(None, "1.2.3").expect("missing");
        assert!(matches!(missing, PubError::NoChangelog));
        assert_eq!(
            missing.to_string(),
            "pub_deploy: package has no CHANGELOG.md; pub.dev wants one"
        );
    }

    fn write_package(root: &Path, pubspec: &str, changelog: Option<&str>) -> Vec<String> {
        let mut rlocs = Vec::new();
        let mut put = |rel: &str, body: &str| {
            let path = dx_testing::write_at(root, rel, body);
            rlocs.push(path.display().to_string());
        };
        put(&format!("pkg/{}", manifest_name()), pubspec);
        put("pkg/lib/pub_demo.dart", "int one() => 1;\n");
        if let Some(text) = changelog {
            put("pkg/CHANGELOG.md", text);
        }
        rlocs
    }

    #[test]
    fn the_flutter_shim_is_a_batch_file_on_windows_and_a_script_elsewhere() {
        let scratch = scratch_dir();
        let bin = scratch.path();
        write_flutter_shim(bin, Path::new("C:/dart/dart.exe"), Os::Windows).unwrap();
        assert_eq!(
            fs::read_to_string(bin.join("flutter.bat")).unwrap(),
            "@echo off\r\n\"C:/dart/dart.exe\" %*\r\n"
        );
        assert!(!bin.join("flutter").exists());
        let unsafe_dart = write_flutter_shim(bin, Path::new("C:/100%/dart.exe"), Os::Windows);
        assert!(
            unsafe_dart
                .unwrap_err()
                .to_string()
                .contains("unsafe character")
        );
        for os in [Os::Linux, Os::Macos] {
            write_flutter_shim(bin, Path::new("/sdk/dart"), os).unwrap();
            assert!(
                fs::read_to_string(bin.join("flutter"))
                    .unwrap()
                    .starts_with("#!/bin/sh\nexec ")
            );
        }
    }

    #[test]
    fn pub_main_stages_the_checked_package_and_live_run_needs_approval() {
        let scratch = scratch_dir();
        let rlocs = write_package(scratch.path(), PUBSPEC, Some("## 1.2.3\n- first\n"));
        let outdir = scratch.path().join("out");
        let argv = vec!["launcher".to_owned(), outdir.display().to_string()];
        let runfiles = dx_testing::path_text(scratch.path());
        let env = Env::from([("PATH", ""), ("RUNFILES_DIR", runfiles.as_str())]);
        assert_eq!(
            pub_main(
                &env,
                &rlocs,
                "pub_demo",
                "1.2.3",
                "https://pub.invalid",
                &argv
            ),
            0i32
        );
        assert_eq!(
            pub_main(
                &env,
                &rlocs,
                "pub_demo",
                "9.9.9",
                "https://pub.invalid",
                &argv
            ),
            1i32
        );
        assert_eq!(
            pub_main(&env, &rlocs, "pub_demo", "", "https://pub.invalid", &argv),
            0i32
        );

        let house = outdir.join("pub_demo-package");
        assert!(house.join(manifest_name()).is_file());
        assert!(house.join("lib/pub_demo.dart").is_file());
        assert_needs_approval(
            "pub_dev::tests::pub_main_stages_the_checked_package_and_live_run_needs_approval",
            &PUB_GATE,
            scratch.path(),
            |unapproved| {
                pub_main(
                    unapproved,
                    &rlocs,
                    "pub_demo",
                    "1.2.3",
                    "https://pub.invalid",
                    &argv,
                )
            },
        );
    }

    #[test]
    fn pub_main_refuses_a_package_without_changelog() {
        let scratch = scratch_dir();
        let rlocs = write_package(scratch.path(), PUBSPEC, None);
        let argv = vec![
            "launcher".to_owned(),
            scratch.path().join("out").display().to_string(),
        ];
        let runfiles = dx_testing::path_text(scratch.path());
        let env = Env::from([("PATH", ""), ("RUNFILES_DIR", runfiles.as_str())]);
        assert_eq!(
            pub_main(
                &env,
                &rlocs,
                "pub_demo",
                "1.2.3",
                "https://pub.invalid",
                &argv
            ),
            1i32
        );
    }

    #[test]
    fn a_live_run_without_dart_on_the_path_fails() {
        let scratch = scratch_dir();
        let rlocs = write_package(scratch.path(), PUBSPEC, Some("## 1.2.3\n"));
        let argv = [
            "launcher".to_owned(),
            scratch.path().join("out").display().to_string(),
        ];
        let runfiles = dx_testing::path_text(scratch.path());
        let env = Env::from([
            ("PUB_API_TOKEN", "secret-token"),
            ("PUB_PUBLISH_APPROVED", "1"),
            ("DX_DEPLOY_LIVE", "1"),
            ("PATH", ""),
            ("RUNFILES_DIR", runfiles.as_str()),
        ]);
        assert_eq!(
            pub_main(
                &env,
                &rlocs,
                "pub_demo",
                "1.2.3",
                "https://pub.invalid",
                &argv
            ),
            1i32
        );
    }

    #[test]
    fn apitool_report_lists_each_breaking_change() {
        assert_eq!(
            apitool_changes(APITOOL_REPORT),
            Some(vec![
                "Class Greeter: Field \"count\" removed (CF01)".to_owned(),
                "Class Greeter > Method hello: Parameter \"times\" added (CE02)".to_owned(),
            ])
        );
        assert_eq!(apitool_changes(r#"{"report":{}}"#), Some(vec![]));
        assert_eq!(apitool_changes("not json"), None);
    }

    #[test]
    fn previous_version_skips_retracted_and_prerelease() {
        let body = br#"{"versions":[{"version":"1.0.0"},{"version":"1.2.0","retracted":true},{"version":"2.0.0-dev.1"}]}"#;
        assert_eq!(
            pub_previous_version(body, "3.0.0").as_deref(),
            Some("1.0.0")
        );
        assert_eq!(pub_previous_version(body, "1.0.0"), None);
        assert_eq!(pub_previous_version(b"<html>", "1.0.0"), None);
    }

    fn fake_apitool(root: &Path, report: &Path) -> (PathBuf, PathBuf, PathBuf) {
        let bin = root.join("bin");
        fs::create_dir_all(&bin).expect("bin");
        fs::copy(report, bin.join("report.json"))
            .map(drop)
            .expect("report");
        (
            stub_tool(&bin, "apitool"),
            bin.join("args"),
            bin.join("env"),
        )
    }

    #[test]
    fn api_check_fails_a_breaking_minor_and_passes_a_major_against_the_registry() {
        let scratch = scratch_dir();
        let registry = static_registry(|_| {
            vec![(
                "/api/packages/pub_demo".to_owned(),
                br#"{"versions":[{"version":"0.9.0"},{"version":"1.0.0"},{"version":"1.0.5","retracted":true},{"version":"2.0.0-beta.1"}]}"#.to_vec(),
            )]
        });
        let report = scratch.path().join("captured.json");
        fs::write(&report, APITOOL_REPORT).expect("report");
        let (fake, args_log, env_log) = fake_apitool(scratch.path(), &report);
        let staging = scratch.path().join("stage");
        drop(dx_testing::write_at(&staging, manifest_name(), PUBSPEC));
        let client = http::test_client();
        let run_with =
            |name: &str, version: &str, tree: &Path, flutter_sdk: Option<&FlutterTools>| {
                let env = fake_env(&[
                    ("PUB_API_TOKEN", Some("sekret")),
                    (
                        "BUILD_WORKSPACE_DIRECTORY",
                        Some(scratch.path().to_string_lossy().as_ref()),
                    ),
                ]);
                pub_api_check(
                    &env,
                    &client,
                    (&fake, Path::new("dart_apitool.dill")),
                    flutter_sdk,
                    (name, version),
                    (tree, &registry),
                    ("registry", ""),
                )
                .expect("ran")
            };
        let run = |name: &str, version: &str, tree: &Path| run_with(name, version, tree, None);
        let outcome = run("pub_demo", "1.1.0", &staging);
        assert_eq!(
            outcome,
            Outcome::Compared {
                previous: "1.0.0".to_owned(),
                changes: apitool_changes(APITOOL_REPORT).expect("report"),
            }
        );
        let logged = fs::read_to_string(&args_log).expect("args");
        assert!(
            logged.contains("--old pub://pub_demo/1.0.0")
                && logged.contains("--version-check-mode none")
                && logged.contains("--report-format json"),
            "{logged}"
        );
        let env = fs::read_to_string(&env_log).expect("env");
        assert!(env.contains(&format!("PUB_HOSTED_URL={registry}")), "{env}");
        assert!(env.contains("PUB_CACHE="), "{env}");
        assert!(
            env.contains(&format!("PATH={}", scratch.path().join("bin").display())),
            "{env}"
        );
        assert!(!env.contains("sekret"), "{env}");
        assert!(conclude("pub_deploy", ApiCheckMode::Fail, "1.1.0", outcome).is_err());
        let major = run("pub_demo", "2.0.0", &staging);
        assert!(matches!(
            conclude("pub_deploy", ApiCheckMode::Fail, "2.0.0", major),
            Ok(())
        ));
        assert_eq!(run("missing", "1.0.0", &staging), Outcome::FirstRelease);
        let flutter = scratch.path().join("flutter");
        drop(dx_testing::write_at(
            &flutter,
            manifest_name(),
            "name: pub_demo\ndependencies:\n  flutter:\n    sdk: flutter\n",
        ));
        assert_eq!(
            run("pub_demo", "1.1.0", &flutter),
            Outcome::Skipped("flutter packages need the pinned flutter SDK".to_owned())
        );
        let sdk = scratch.path().join("flutter_sdk/dart-sdk");
        fs::create_dir_all(sdk.join("lib")).expect("lib");
        fs::create_dir_all(sdk.join("bin")).expect("bin");
        fs::copy(&report, sdk.join("bin/report.json"))
            .map(drop)
            .expect("report");
        let pinned = stub_tool(&sdk.join("bin"), "dart");
        let root = scratch.path().join("flutter_root");
        fs::create_dir_all(&root).expect("root");
        let tools = FlutterTools {
            apitool: PathBuf::from("flutter_dart_apitool.dill"),
            dart: pinned,
            root: root.clone(),
        };
        let pinned_sdk = Some(&tools);
        let breaking = run_with("pub_demo", "1.1.0", &flutter, pinned_sdk);
        assert!(conclude("pub_deploy", ApiCheckMode::Fail, "1.1.0", breaking).is_err());
        assert_eq!(fs::read_to_string(root.join("seen")).expect("seen"), "shim");
        let flutter_major = run_with("pub_demo", "2.0.0", &flutter, pinned_sdk);
        assert!(matches!(
            conclude("pub_deploy", ApiCheckMode::Fail, "2.0.0", flutter_major),
            Ok(())
        ));
    }

    fn fake_dart(dir: &Path, exit: i32) -> PathBuf {
        stub_tool(dir, &format!("append-{exit}"))
    }

    #[test]
    fn publish_keeps_the_token_out_of_argv() {
        let scratch = scratch_dir();
        let dart = fake_dart(scratch.path(), 0);
        let stage = scratch.path().join("stage");
        fs::create_dir_all(&stage).expect("stage");
        let cache = scratch.path().join("cache");
        let env = fake_env(&[("DX_LEAK_PROBE", Some("1"))]);
        pub_publish(&env, &dart, &stage, &cache, "https://pub.invalid", "sekret").expect("publish");
        let args = fs::read_to_string(scratch.path().join("args.txt")).expect("args");
        let child_env = fs::read_to_string(scratch.path().join("env.txt")).expect("env");
        assert!(args.contains("--force") && args.contains("--env-var"));
        assert!(!args.contains("sekret"));
        assert!(child_env.contains("PUB_TOKEN=sekret"));
        assert!(child_env.contains(&format!("PUB_CACHE={}", cache.display())));
        assert!(!child_env.contains("DX_LEAK_PROBE"));
    }

    #[test]
    fn tool_failure_is_reported_without_the_token() {
        let scratch = scratch_dir();
        let dart = fake_dart(scratch.path(), 65);
        let stage = scratch.path().join("stage");
        fs::create_dir_all(&stage).expect("stage");
        let error = pub_dry_run(&Env::default(), &dart, &stage).expect_err("dry run fails");
        assert!(matches!(
            error,
            PubError::ToolFailed {
                step: "pub publish --dry-run",
                ..
            }
        ));
        assert!(
            error.to_string().contains("pub publish --dry-run failed"),
            "{error}"
        );
        let token_error = pub_publish(
            &Env::default(),
            &dart,
            &stage,
            &scratch.path().join("c"),
            "https://p.invalid",
            "sekret",
        )
        .expect_err("token add fails");
        assert!(matches!(
            token_error,
            PubError::ToolFailed {
                step: "pub token add",
                ..
            }
        ));
        let message = token_error.to_string();
        assert!(message.contains("pub token add failed") && !message.contains("sekret"));
        assert!(!format!("{token_error:?}").contains("sekret"));
    }

    #[cfg(unix)]
    #[test]
    fn live_run_publishes_the_checked_files_only_when_every_gate_passes() {
        let scratch = scratch_dir();
        let dir = scratch.path();
        let dart = dir.join("dart");
        let checks =
            "case \"$*\" in *--force) cat pubspec.yaml lib/pub_demo.dart > \"$0.sent\";; esac";
        logging_script(&dart, checks);
        let approved = [("PUB_PUBLISH_APPROVED", "1"), ("PUB_API_TOKEN", "fake")];
        let argv = ["prog".to_owned(), dx_testing::path_text(&dir.join("out"))];
        let launch = |version: &str, env: &Env| {
            let rlocs = write_package(
                dir,
                &PUBSPEC.replace("1.2.3", version),
                Some(&format!("## {version}\n")),
            );
            pub_main(
                env,
                &rlocs,
                "pub_demo",
                version,
                "https://pub.invalid",
                &argv,
            )
        };
        let calls = calls_once_approved(&dart, dir, &approved, |env| launch("1.2.3", env));
        assert_eq!(
            calls,
            [
                "pub publish --dry-run",
                "pub token add https://pub.invalid --env-var PUB_TOKEN",
                "pub publish --force",
            ]
        );
        assert_eq!(
            fs::read_to_string(dir.join("dart.sent")).expect("sent"),
            format!("{PUBSPEC}int one() => 1;\n")
        );
        let env = live_env(dir, dir, &approved);
        assert_eq!(launch("0.0.0", &env), 1);
        assert_eq!(script_calls(&dart), calls);
        for (step, reached) in ["--dry-run", "PUB_TOKEN", "--force"].iter().zip(1..) {
            let before = script_calls(&dart).len();
            logging_script(&dart, &format!("case \"$*\" in *{step}) exit 1;; esac"));
            assert_eq!(launch("1.2.3", &env), 1, "{step}");
            assert_eq!(script_calls(&dart).len() - before, reached, "{step}");
        }
    }
}
