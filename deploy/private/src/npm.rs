use crate::api_compat::{
    ApiCheckError, ApiCheckMode, Baseline, Outcome, conclude, fetch_to_with, fetch_with,
    highest_below, previous_git_tag, workspace_dir,
};
use crate::archive::{LISTING_LIMITS, archive_extract, basename, tar_archive};
use crate::config::{stderr_line, stdout_line};
use crate::http;
use crate::run::{
    DeployRun, OwnerGate, PUBLISH_CHILD_ENV_KEEP, deploy_build_mode, env_or_empty, exit_text,
    print_redacted, run_publish, scrubbed_command,
};
use crate::stage::{
    package_relative_paths, plain_token_refusal, resolve_runfile, tempfile_stage_dir,
    write_secure_file,
};
use alloc::collections::BTreeMap;
use core::error::Error;
use core::fmt;
use dx_ecosystems::Ecosystem;
use dx_process_core::capture::RunError;
use std::env;
use std::ffi::OsString;
use std::fs;
use std::fs::File;
use std::io;
use std::path::Path;
use std::path::PathBuf;

const NPM_CHILD_ENV_EXTRA: &[&str] = &[
    "CI",
    "NODE_EXTRA_CA_CERTS",
    "NODE_OPTIONS",
    "ComSpec",
    "GITHUB_ACTIONS",
    "GITHUB_WORKFLOW_REF",
    "GITHUB_REPOSITORY",
    "GITHUB_REPOSITORY_ID",
    "GITHUB_REPOSITORY_OWNER_ID",
    "GITHUB_SERVER_URL",
    "GITHUB_EVENT_NAME",
    "GITHUB_REF",
    "GITHUB_SHA",
    "GITHUB_RUN_ID",
    "GITHUB_RUN_ATTEMPT",
    "RUNNER_ENVIRONMENT",
    "ACTIONS_ID_TOKEN_REQUEST_URL",
    "ACTIONS_ID_TOKEN_REQUEST_TOKEN",
    "GITLAB_CI",
    "SIGSTORE_ID_TOKEN",
    "CI_",
    "GITLAB_",
];

pub(crate) const NPM_GATE: OwnerGate = OwnerGate {
    tool: "npm_deploy",
    action: "publish",
    credentials: &["NPM_API_TOKEN"],
    approved: "NPM_PUBLISH_APPROVED",
};

#[derive(Debug)]
pub(crate) enum NpmError {
    ApiCheck(ApiCheckError),
    ApiExtractorFailed { exit: String, stdout: String },
    ApiExtractorRun(RunError),
    Extract(io::Error),
    ManifestJson(serde_json::Error),
    ManifestRead(io::Error),
    NoReport,
    ReadReport(io::Error),
    ReportDir(io::Error),
    TempDir(io::Error),
    WriteConfig(io::Error),
}

#[derive(Debug, serde::Deserialize)]
struct NpmFeed {
    access: String,
    files: Vec<String>,
    name: String,
    provenance: String,
    registry: String,
    sha256: String,
    tag: String,
    #[serde(rename = "tarball")]
    _tarball: String,
}

pub(crate) struct NpmApiCheck<'input> {
    pub(crate) api_extractor: &'input Path,
    pub(crate) baseline: Baseline,
    pub(crate) registry: &'input str,
}

pub(crate) struct NpmApiSettings<'input> {
    pub(crate) api_baseline: &'input str,
    pub(crate) api_compat: &'input str,
    pub(crate) api_extractor_rloc: &'input str,
    pub(crate) node_rloc: &'input str,
    pub(crate) npm_cli_rloc: &'input str,
}

impl fmt::Display for NpmError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::TempDir(ref source) | Self::Extract(ref source) => {
                write!(f, "npm_deploy: {source}")
            }
            Self::ManifestRead(ref source) => {
                write!(f, "npm_deploy: {}: {source}", manifest_name())
            }
            Self::ManifestJson(ref source) => {
                write!(f, "npm_deploy: {}: {source}", manifest_name())
            }
            Self::WriteConfig(ref source) | Self::ReadReport(ref source) => {
                write!(f, "npm_deploy: api compat: {source}")
            }
            Self::ApiExtractorRun(ref source) => {
                write!(f, "npm_deploy: api compat: api-extractor: {source}")
            }
            Self::ApiExtractorFailed {
                ref exit,
                ref stdout,
            } => write!(
                f,
                "npm_deploy: api compat: api-extractor failed with {exit}: {stdout}"
            ),
            Self::ReportDir(ref source) => write!(
                f,
                "npm_deploy: api compat: api-extractor wrote no report: {source}"
            ),
            Self::NoReport => f.write_str("npm_deploy: api compat: api-extractor wrote no report"),
            Self::ApiCheck(ref source) => write!(f, "{source}"),
        }
    }
}

impl Error for NpmError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match *self {
            Self::TempDir(ref source)
            | Self::Extract(ref source)
            | Self::ManifestRead(ref source)
            | Self::WriteConfig(ref source)
            | Self::ReportDir(ref source)
            | Self::ReadReport(ref source) => Some(source),
            Self::ManifestJson(ref source) => Some(source),
            Self::ApiExtractorRun(ref source) => Some(source),
            Self::ApiCheck(ref source) => Some(source),
            Self::ApiExtractorFailed {
                exit: ref _exit,
                stdout: ref _stdout,
            } => None,
            Self::NoReport => None,
        }
    }
}

fn manifest_name() -> &'static str {
    Ecosystem::Npm.manifest_name()
}

pub(crate) fn npm_package_paths(srcs: &[PathBuf]) -> io::Result<Vec<(PathBuf, String)>> {
    package_relative_paths(srcs, manifest_name(), "npm pack")
}

pub(crate) fn npm_access_error(package: &str, access: &str) -> Option<String> {
    let scoped = package.starts_with('@');
    if scoped
        && !package
            .strip_prefix('@')
            .and_then(|rest| rest.split_once('/'))
            .is_some_and(|(scope, name)| {
                !scope.is_empty() && !name.is_empty() && !name.contains('/')
            })
    {
        return Some(format!(
            "npm_deploy: invalid package '{package}': a scoped name is @scope/name"
        ));
    }
    if !scoped && package.contains('/') {
        return Some(format!(
            "npm_deploy: invalid package '{package}': only scoped names contain '/'"
        ));
    }
    match access {
        "public" => None,
        "restricted" if scoped => None,
        "restricted" => Some(format!(
            "npm_deploy: access 'restricted' needs a scoped package, got unscoped '{package}'"
        )),
        _ => Some(format!(
            "npm_deploy: invalid access '{access}': want 'public' or 'restricted'"
        )),
    }
}

fn npm_registry_host(registry: &str) -> &str {
    registry
        .trim_start_matches("https://")
        .trim_start_matches("http://")
        .split('/')
        .next()
        .unwrap_or("")
}

pub(crate) fn npm_provenance_error(
    access: &str,
    registry: &str,
    provenance: &str,
) -> Option<String> {
    match provenance {
        "required" if access != "public" => Some(format!(
            "npm_deploy: provenance 'required' is not supported with access '{access}'; \
             use access 'public' or provenance 'none'"
        )),
        "required" if npm_registry_host(registry) != "registry.npmjs.org" => Some(format!(
            "npm_deploy: provenance 'required' is not supported by registry '{registry}'; \
             use https://registry.npmjs.org or provenance 'none'"
        )),
        "none" | "required" => None,
        _ => Some(format!(
            "npm_deploy: invalid provenance '{provenance}': want 'required' or 'none'"
        )),
    }
}

pub(crate) fn npm_provenance_unavailable(provenance: &str) -> Option<String> {
    if provenance != "required" {
        return None;
    }
    let present = |key: &str| env::var_os(key).is_some_and(|value| !value.is_empty());
    if present("ACTIONS_ID_TOKEN_REQUEST_URL") || present("SIGSTORE_ID_TOKEN") {
        return None;
    }
    Some(
        "npm_deploy: provenance 'required' but no CI identity token is available \
         (ACTIONS_ID_TOKEN_REQUEST_URL or SIGSTORE_ID_TOKEN); publishing nothing"
            .to_owned(),
    )
}

pub(crate) fn npm_publish_args(
    tarball: &Path,
    tag: &str,
    access: &str,
    registry: &str,
    provenance: &str,
) -> Vec<OsString> {
    let mut args: Vec<OsString> = vec![
        "publish".into(),
        tarball.into(),
        "--tag".into(),
        tag.into(),
        "--access".into(),
        access.into(),
    ];
    args.push(if provenance == "required" {
        "--provenance".into()
    } else {
        "--provenance=false".into()
    });
    args.push("--registry".into());
    args.push(registry.into());
    args
}

pub(crate) fn npm_tar_members(tgz_path: &Path) -> io::Result<Vec<String>> {
    let file = File::open(tgz_path)?;
    let mut members = Vec::new();
    dx_archive::visit(
        file,
        dx_archive::Format::TarGz,
        LISTING_LIMITS,
        |name, _, _| {
            members.push(name.to_owned());
            Ok(())
        },
    )?;
    Ok(members)
}

pub(crate) fn npm_npmrc_line(host: &str, token: &str) -> String {
    format!("//{host}/:_authToken={token}\n")
}

pub(crate) fn npm_write_npmrc(host: &str, token: &str) -> io::Result<PathBuf> {
    let dir = tempfile_stage_dir("npm-publish-")?;
    match write_secure_file(&dir, ".npmrc", &npm_npmrc_line(host, token)) {
        Ok(path) => Ok(path),
        Err(error) => {
            dx_atomic_fs::discard_dir(&dir);
            Err(error)
        }
    }
}

fn parse_npm_feed(body: &str) -> io::Result<NpmFeed> {
    serde_json::from_str(body).map_err(|error| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            format!("feed JSON is invalid: {error}"),
        )
    })
}

pub(crate) fn npm_verify_pack(
    tgz_path: &Path,
    feed_path: &Path,
) -> io::Result<(String, String, String, String, String)> {
    let body = fs::read_to_string(feed_path)?;
    let NpmFeed {
        name,
        tag,
        registry,
        access,
        provenance,
        sha256: expected,
        files,
        ..
    } = parse_npm_feed(&body)?;
    let actual = dx_digest::sha256_file_hex(tgz_path)?;
    if !dx_digest::verify(&expected, &actual) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!(
                "checksum mismatch for {} (expected {expected}, actual {actual})",
                tgz_path.display(),
            ),
        ));
    }
    let members = npm_tar_members(tgz_path)?;
    if members != files {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!(
                "pack members mismatch for {}: {members:?}",
                tgz_path.display()
            ),
        ));
    }
    if let Some(error) = npm_access_error(&name, &access)
        .or_else(|| npm_provenance_error(&access, &registry, &provenance))
    {
        return Err(io::Error::new(io::ErrorKind::InvalidData, error));
    }
    Ok((name, tag, registry, access, provenance))
}

pub(crate) fn npm_check_staged(staged_tgz: &Path, feed_path: &Path) -> io::Result<()> {
    let expected = parse_npm_feed(&fs::read_to_string(feed_path)?)?.sha256;
    let actual = dx_digest::sha256_file_hex(staged_tgz)?;
    if !dx_digest::verify(&expected, &actual) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!(
                "checksum mismatch for {} (expected {expected}, actual {actual})",
                staged_tgz.display(),
            ),
        ));
    }
    Ok(())
}

pub(crate) fn npm_find_pack_inputs(
    feed_rloc: &str,
    tarball_rloc: &str,
) -> io::Result<(PathBuf, PathBuf)> {
    let feed_path = resolve_runfile(feed_rloc)?;
    let tgz_path = resolve_runfile(tarball_rloc)?;
    Ok((feed_path, tgz_path))
}

#[inline]
#[must_use]
pub fn npm_pack_main(argv: &[String]) -> i32 {
    let [
        _,
        ref package,
        ref tag,
        ref registry,
        ref access,
        ref provenance,
        ref tgz_out,
        ref feed_out,
        ref srcs @ ..,
    ] = *argv
    else {
        stderr_line(format_args!(
            "usage: npm_pack <package> <tag> <registry> <access> <provenance> <tgz_out> <feed_out> <src...>"
        ));
        return 1;
    };
    if srcs.is_empty() {
        stderr_line(format_args!(
            "usage: npm_pack <package> <tag> <registry> <access> <provenance> <tgz_out> <feed_out> <src...>"
        ));
        return 1;
    }
    let package_owned = package.clone();
    let tag_next = tag.clone();
    let registry_owned = registry.clone();
    let access_owned = access.clone();
    let provenance_owned = provenance.clone();
    let tgz_out_path = PathBuf::from(tgz_out);
    let feed_out_path = PathBuf::from(feed_out);
    let srcs_path: Vec<PathBuf> = srcs.iter().map(PathBuf::from).collect();
    match npm_create_pack(&NpmPack {
        access: &access_owned,
        feed_out: &feed_out_path,
        package: &package_owned,
        provenance: &provenance_owned,
        registry: &registry_owned,
        srcs: &srcs_path,
        tag: &tag_next,
        tgz_out: &tgz_out_path,
    }) {
        Ok(_) => 0,
        Err(error) => {
            stderr_line(format_args!("npm_pack: {error}"));
            1i32
        }
    }
}

pub(crate) fn npm_run_publish(
    node: &Path,
    npm_cli: &Path,
    host: &str,
    token: &str,
    args: &[OsString],
) -> i32 {
    if let Some(refusal) = plain_token_refusal("npm_deploy", token, &[]) {
        stderr_line(format_args!("{refusal}"));
        return 1;
    }
    let npmrc = match npm_write_npmrc(host, token) {
        Ok(path) => path,
        Err(error) => {
            stderr_line(format_args!("npm_deploy: {error}"));
            return 1;
        }
    };
    let output = run_publish(
        scrubbed_command(node, &[PUBLISH_CHILD_ENV_KEEP, NPM_CHILD_ENV_EXTRA], &[])
            .arg(npm_cli)
            .args(args)
            .arg("--userconfig")
            .arg(&npmrc),
    );
    if let Some(dir) = npmrc.parent() {
        dx_atomic_fs::discard_dir(dir);
    }
    match output {
        Ok(out) => {
            print_redacted(&out, token);
            if out.success() {
                0i32
            } else {
                stderr_line(format_args!(
                    "npm_deploy: npm publish failed with {}",
                    exit_text(&out)
                ));
                out.code.unwrap_or(1)
            }
        }
        Err(error) => {
            stderr_line(format_args!("npm_deploy: {error}"));
            1i32
        }
    }
}

fn api_report_declarations(report: &str) -> Vec<&str> {
    report
        .lines()
        .map(str::trim)
        .filter(|line| {
            !line.is_empty()
                && !["//", "```", "#", "("]
                    .iter()
                    .any(|prefix| line.starts_with(prefix))
        })
        .collect()
}

fn api_breaking(published: &str, staged: &str) -> Vec<String> {
    let staged_next = api_report_declarations(staged);
    api_report_declarations(published)
        .into_iter()
        .filter(|line| !staged_next.contains(line))
        .map(str::to_owned)
        .collect()
}

fn package_version_and_types(package_dir: &Path) -> Result<(String, Option<String>), NpmError> {
    let body =
        fs::read_to_string(package_dir.join(manifest_name())).map_err(NpmError::ManifestRead)?;
    let json: serde_json::Value = serde_json::from_str(&body).map_err(NpmError::ManifestJson)?;
    let version = json
        .get("version")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("")
        .to_owned();
    let types = json
        .get("types")
        .and_then(serde_json::Value::as_str)
        .or_else(|| json.get("typings").and_then(serde_json::Value::as_str))
        .map(|types| types.trim_start_matches("./").to_owned());
    Ok((version, types))
}

fn extract_api_report(
    api_extractor: &Path,
    work: &Path,
    package_dir: &Path,
    types: &str,
) -> Result<String, NpmError> {
    let report_dir = work.join("report");
    let config = serde_json::json!({
        "projectFolder": package_dir,
        "mainEntryPointFilePath": package_dir.join(types),
        "compiler": {
            "overrideTsconfig": {
                "compilerOptions": {"skipLibCheck": true},
                "include": [],
            },
        },
        "apiReport": {
            "enabled": true,
            "reportFolder": report_dir,
            "reportTempFolder": work.join("temp"),
        },
        "docModel": {"enabled": false},
        "dtsRollup": {"enabled": false},
        "tsdocMetadata": {"enabled": false},
    });
    let config_path = work.join("api-extractor.json");
    fs::write(&config_path, config.to_string()).map_err(NpmError::WriteConfig)?;
    let output = run_publish(
        scrubbed_command(api_extractor, &[PUBLISH_CHILD_ENV_KEEP], &[])
            .args(["run", "--local", "--config"])
            .arg(&config_path)
            .current_dir(package_dir),
    )
    .map_err(NpmError::ApiExtractorRun)?;
    if !output.success() {
        return Err(NpmError::ApiExtractorFailed {
            exit: exit_text(&output),
            stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
        });
    }
    let report = fs::read_dir(&report_dir)
        .map_err(NpmError::ReportDir)?
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .find(|path| path.to_string_lossy().ends_with(".api.md"))
        .ok_or(NpmError::NoReport)?;
    fs::read_to_string(report).map_err(NpmError::ReadReport)
}

fn npm_published(body: &str) -> Vec<(String, String)> {
    let Ok(json) = serde_json::from_str::<serde_json::Value>(body) else {
        return Vec::new();
    };
    json.get("versions")
        .and_then(serde_json::Value::as_object)
        .into_iter()
        .flatten()
        .filter_map(|(version, meta)| {
            let tarball = meta.pointer("/dist/tarball")?.as_str()?;
            Some((version.clone(), tarball.to_owned()))
        })
        .collect()
}

fn npm_api_check(
    client: &dx_http::Client,
    staged_tgz: &Path,
    name: &str,
    check: &NpmApiCheck<'_>,
) -> Result<(String, Outcome), NpmError> {
    let work = tempfile_stage_dir("npm-api-").map_err(NpmError::TempDir)?;
    let result = npm_api_diff(client, staged_tgz, name, check, &work);
    dx_atomic_fs::discard_dir(&work);
    result
}

fn npm_api_diff(
    client: &dx_http::Client,
    staged_tgz: &Path,
    name: &str,
    check: &NpmApiCheck<'_>,
    work: &Path,
) -> Result<(String, Outcome), NpmError> {
    let staged_dir = work.join("staged");
    drop(archive_extract(staged_tgz, &staged_dir).map_err(NpmError::Extract)?);
    let staged_pkg = staged_dir.join("package");
    let (version, types) = package_version_and_types(&staged_pkg)?;
    let skipped = |why: String| Ok((version.clone(), Outcome::Skipped(why)));
    let Some(types_next) = types else {
        return skipped("package has no types entry".to_owned());
    };
    let url = format!(
        "{}/{}",
        check.registry.trim_end_matches('/'),
        name.replace('/', "%2f")
    );
    let published = match fetch_with(client, &url, 256 << 20) {
        Ok(Some(body)) => npm_published(&String::from_utf8_lossy(&body)),
        Ok(None) => Vec::new(),
        Err(error) => return skipped(error.to_string()),
    };
    let previous = if check.baseline == Baseline::Git {
        match previous_git_tag(&workspace_dir(), &version) {
            Ok(tag) => tag.map(|tag_owned| tag_owned.trim_start_matches('v').to_owned()),
            Err(error) => return skipped(error.to_string()),
        }
    } else {
        highest_below(published.iter().map(|pair| pair.0.as_str()), &version)
    };
    let Some(previous_next) = previous else {
        return Ok((version, Outcome::FirstRelease));
    };
    let Some(entry) = published.iter().find(|pair| pair.0 == previous_next) else {
        return skipped(format!(
            "{name} {previous_next} is not on {}",
            check.registry
        ));
    };
    let tarball = &entry.1;
    let published_tgz = work.join("published.tgz");
    let published_dir = work.join("published");
    match fetch_to_with(client, tarball, &published_tgz, 512 << 20) {
        Ok(true) => {}
        Ok(false) => return skipped(format!("{tarball} not found")),
        Err(error) => return skipped(error.to_string()),
    }
    drop(archive_extract(&published_tgz, &published_dir).map_err(NpmError::Extract)?);
    let published_pkg = published_dir.join("package");
    let (_, published_types) = package_version_and_types(&published_pkg)?;
    let Some(published_types_next) = published_types else {
        return skipped(format!("published {previous_next} has no types entry"));
    };
    let staged_report =
        extract_api_report(check.api_extractor, &staged_dir, &staged_pkg, &types_next)?;
    let published_report = extract_api_report(
        check.api_extractor,
        &published_dir,
        &published_pkg,
        &published_types_next,
    )?;
    let changes = api_breaking(&published_report, &staged_report);
    Ok((
        version,
        Outcome::Compared {
            previous: previous_next,
            changes,
        },
    ))
}

#[cfg(test)]
pub(crate) fn npm_deploy_main(argv: &[String], feed_rloc: &str, tarball_rloc: &str) -> i32 {
    let off = NpmApiSettings {
        api_compat: "off",
        api_baseline: "registry",
        api_extractor_rloc: "",
        node_rloc: "",
        npm_cli_rloc: "",
    };
    npm_deploy_main_checked(argv, feed_rloc, tarball_rloc, &off)
}

pub(crate) fn npm_deploy_main_checked(
    argv: &[String],
    feed_rloc: &str,
    tarball_rloc: &str,
    api: &NpmApiSettings<'_>,
) -> i32 {
    let NpmApiSettings {
        api_compat,
        api_baseline,
        api_extractor_rloc,
        node_rloc,
        npm_cli_rloc,
    } = *api;
    let mode = ApiCheckMode::parse(api_compat);
    let (Some(mode_next), Some(baseline)) = (mode, Baseline::parse(api_baseline)) else {
        stderr_line(format_args!(
            "npm_deploy: invalid api_compat '{api_compat}' or api_baseline '{api_baseline}'"
        ));
        return 1;
    };
    if env::var_os("NPM_PUBLISH_DRY_RUN").is_some() {
        stderr_line(format_args!(
            "npm_deploy: NPM_PUBLISH_DRY_RUN is not supported; publish with dx deploy --apply"
        ));
        return 1;
    }
    let Some(run) = DeployRun::start(
        "npm_deploy",
        "the package is exactly the files pinned at analysis time",
        argv,
    ) else {
        return 1;
    };
    let outdir = run.outdir();
    let (feed_path, tgz_path) = match npm_find_pack_inputs(feed_rloc, tarball_rloc) {
        Ok(pair) => pair,
        Err(error) => {
            stderr_line(format_args!("npm_deploy: {error}"));
            return 1;
        }
    };
    let (name, tag, registry, access, provenance) = match npm_verify_pack(&tgz_path, &feed_path) {
        Ok(triple) => triple,
        Err(error) => {
            stderr_line(format_args!("npm_deploy: {error}"));
            return 1;
        }
    };
    if mode_next != ApiCheckMode::Off {
        let checked = if api_extractor_rloc.is_empty() {
            let outcome = Outcome::Skipped("api-extractor is not available".to_owned());
            conclude("npm_deploy", mode_next, "", outcome).map_err(NpmError::ApiCheck)
        } else {
            let Some(api_extractor) = run.resolve(api_extractor_rloc) else {
                return 1;
            };
            let check = NpmApiCheck {
                baseline,
                registry: &registry,
                api_extractor: &api_extractor,
            };
            http::client()
                .map_err(|source| NpmError::ApiCheck(ApiCheckError::Client { source }))
                .and_then(|client| npm_api_check(&client, &tgz_path, &name, &check))
                .and_then(|(version, outcome)| {
                    conclude("npm_deploy", mode_next, &version, outcome).map_err(NpmError::ApiCheck)
                })
        };
        if let Err(message) = checked {
            stderr_line(format_args!("{message}"));
            return 1;
        }
    }
    let tgz_base = match basename(&tgz_path) {
        Ok(base) => base,
        Err(error) => {
            stderr_line(format_args!("npm_deploy: {error}"));
            return 1;
        }
    };
    let feed_base = match basename(&feed_path) {
        Ok(base) => base,
        Err(error) => {
            stderr_line(format_args!("npm_deploy: {error}"));
            return 1;
        }
    };
    let stem = tgz_base
        .strip_suffix(".tgz")
        .unwrap_or(&tgz_base)
        .to_owned();
    let feed_dir = outdir.join(format!("{stem}-feed"));
    if fs::create_dir_all(&feed_dir).is_err() {
        stderr_line(format_args!(
            "npm_deploy: cannot create {}",
            feed_dir.display()
        ));
        return 1;
    }
    for (src, base) in [(&tgz_path, &tgz_base), (&feed_path, &feed_base)] {
        if dx_atomic_fs::copy_scratch(src, &outdir.join(base)).is_err() {
            stderr_line(format_args!("npm_deploy: cannot copy {}", src.display()));
            return 1;
        }
        if dx_atomic_fs::copy_scratch(src, &feed_dir.join(base)).is_err() {
            stderr_line(format_args!("npm_deploy: cannot copy {}", src.display()));
            return 1;
        }
    }
    let build_mode = deploy_build_mode();
    stdout_line(format_args!(
        "npm_deploy: released {name} (tag {tag}, access {access}, build_mode: {build_mode})"
    ));
    stdout_line(format_args!("  registry: {registry}"));
    stdout_line(format_args!("  provenance: {provenance}"));
    stdout_line(format_args!(
        "  tarball: {}",
        outdir.join(&tgz_base).display()
    ));
    stdout_line(format_args!("  feed: {}", feed_dir.display()));
    if OwnerGate::requested(env_or_empty) {
        let secrets = match NPM_GATE.authorize(env_or_empty) {
            Ok(secrets) => secrets,
            Err(error) => {
                stderr_line(format_args!("{error}"));
                return 1;
            }
        };
        if let Some(error) = npm_provenance_unavailable(&provenance) {
            stderr_line(format_args!("{error}"));
            return 1;
        }
        let staged_tgz = outdir.join(&tgz_base);
        if let Err(error) = npm_check_staged(&staged_tgz, &feed_path) {
            stderr_line(format_args!("npm_deploy: {error}"));
            return 1;
        }
        if node_rloc.is_empty() || npm_cli_rloc.is_empty() {
            stderr_line(format_args!(
                "npm_deploy: no pinned node and npm to publish with"
            ));
            return 1;
        }
        let (Some(node), Some(npm_cli)) = (run.resolve(node_rloc), run.resolve(npm_cli_rloc))
        else {
            return 1;
        };
        let host = npm_registry_host(&registry);
        if host.is_empty() {
            stderr_line(format_args!("npm_deploy: invalid registry '{registry}'"));
            return 1;
        }
        return npm_run_publish(
            &node,
            &npm_cli,
            host,
            secrets.get("NPM_API_TOKEN"),
            &npm_publish_args(&staged_tgz, &tag, &access, &registry, &provenance),
        );
    }
    0i32
}

pub(crate) struct NpmPack<'input> {
    access: &'input str,
    feed_out: &'input Path,
    package: &'input str,
    provenance: &'input str,
    registry: &'input str,
    srcs: &'input [PathBuf],
    tag: &'input str,
    tgz_out: &'input Path,
}

pub(crate) fn npm_create_pack(pack: &NpmPack<'_>) -> io::Result<String> {
    let NpmPack {
        access,
        feed_out,
        package,
        provenance,
        registry,
        srcs,
        tag,
        tgz_out,
    } = *pack;
    if let Some(error) = npm_access_error(package, access)
        .or_else(|| npm_provenance_error(access, registry, provenance))
    {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, error));
    }
    let mut members: BTreeMap<String, (Vec<u8>, u32)> = BTreeMap::new();
    for (src, rel) in npm_package_paths(srcs)? {
        let data = fs::read(&src)?;
        let member = format!("package/{rel}");
        let mode = {
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt as _;
                let bits = fs::metadata(&src)?.permissions().mode();
                if bits & 0o111 != 0 { 0o755 } else { 0o644 }
            }
            #[cfg(not(unix))]
            {
                0o644
            }
        };
        drop(members.insert(member, (data, mode)));
    }
    let tar = tar_archive(members.iter().map(|(member, entry)| {
        let (ref data, ref mode) = *entry;
        (member.as_str(), data.as_slice(), *mode)
    }))?;
    let gz = dx_archive::gzip(&tar)?;
    if let Some(parent) = tgz_out.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)?;
    }
    fs::write(tgz_out, &gz)?;
    let digest = dx_digest::sha256_file_hex(tgz_out)?;
    let names: Vec<String> = members.keys().cloned().collect();
    let tgz_base = basename(tgz_out)?;
    let feed = dx_atomic_fs::json::render_json(&serde_json::json!({
        "access": access,
        "files": names,
        "name": package,
        "provenance": provenance,
        "registry": registry,
        "sha256": digest,
        "tag": tag,
        "tarball": tgz_base,
    }))?;
    if let Some(parent) = feed_out.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)?;
    }
    fs::write(feed_out, feed.as_bytes())?;
    Ok(digest)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::archive::archive_tree;
    use crate::test_support::*;
    use core::slice;
    use dx_process_core::capture;
    use dx_testing::CommandExt as _;
    use flate2::read::GzDecoder;
    #[cfg(unix)]
    use std::fs::Permissions;
    use std::io::Read as _;
    use std::process::Command;

    fn types_package(version: &str, index: &str, dst: &Path) {
        let manifest =
            format!("{{\"name\":\"pkg\",\"version\":\"{version}\",\"types\":\"./index.d.ts\"}}");
        archive_tree(
            &[
                (
                    &format!("package/{}", manifest_name()),
                    manifest.as_bytes(),
                    0o644,
                ),
                ("package/index.d.ts", index.as_bytes(), 0o644),
            ],
            dst,
        )
        .expect("package tarball");
    }

    #[test]
    fn api_check_without_a_published_baseline_is_a_first_release() {
        if env_test_in_child(
            "npm::tests::api_check_without_a_published_baseline_is_a_first_release",
        ) {
            return;
        }
        let scratch = scratch_dir();
        let dir = scratch.path();
        let staged = dir.join("staged.tgz");
        types_package("1.0.0", "export declare function a(): void;\n", &staged);
        let unused = dir.join("api-extractor");
        let repo = dir.join("repo");
        fs::create_dir_all(&repo).expect("repo");
        drop(
            capture::run_checked(
                capture::git(&repo).args(["init", "-q"]),
                capture::DEFAULT_TIMEOUT,
            )
            .expect("git init"),
        );
        let repo_dir = repo.display().to_string();
        let closed = closed_origin();
        let check = NpmApiCheck {
            baseline: Baseline::Git,
            registry: &closed,
            api_extractor: &unused,
        };
        let outcome = with_env(&[("BUILD_WORKSPACE_DIRECTORY", Some(&repo_dir))], || {
            npm_api_check(&http::test_client(), &staged, "pkg", &check)
        });
        assert!(
            matches!(outcome, Ok((ref ver, Outcome::Skipped(_))) if ver == "1.0.0"),
            "an unreachable registry skips: {outcome:?}"
        );
    }

    #[test]
    fn npm_published_reads_versions_and_tarballs() {
        let body = r#"{"name":"pkg","versions":{
            "1.0.0":{"dist":{"tarball":"https://r/pkg/-/pkg-1.0.0.tgz"}},
            "1.1.0-beta.1":{"dist":{"tarball":"https://r/pkg/-/pkg-1.1.0-beta.1.tgz"}},
            "1.2.0":{"dist":{}}}}"#;
        let published = npm_published(body);
        assert_eq!(published.len(), 2);
        assert!(published.contains(&(
            "1.0.0".to_owned(),
            "https://r/pkg/-/pkg-1.0.0.tgz".to_owned()
        )));
        let previous = highest_below(published.iter().map(|pair| pair.0.as_str()), "2.0.0");
        assert_eq!(previous.as_deref(), Some("1.0.0"));
        assert_eq!(
            npm_published("not json"),
            <[(String, String); 0]>::default()
        );
    }

    #[test]
    fn api_report_diff_counts_removed_and_changed_declarations() {
        let old = "## API Report\n\n```ts\n\n// @public\nexport function a(x: string): void;\n\n// @public\nexport function b(): void;\n\n```\n";
        let new = "```ts\n// @public\nexport function a(x: number): void;\n\n// @public\nexport function b(): void;\nexport function c(): void;\n```\n";
        assert_eq!(api_breaking(old, new).len(), 1);
        assert_eq!(api_breaking(new, old).len(), 2);
    }

    #[test]
    fn npm_pack_and_verify_round_trip() {
        let scratch = scratch_dir();
        let src = scratch.path().join(manifest_name());
        fs::write(&src, b"{\"name\": \"npm-demo\", \"version\": \"0.0.0\"}\n").expect("write src");
        let tgz = scratch.path().join("npm_demo.tgz");
        let feed = scratch.path().join("npm_demo.feed.json");
        let digest = npm_create_pack(&NpmPack {
            access: "public",
            feed_out: &feed,
            package: "npm-demo",
            provenance: "required",
            registry: "https://registry.npmjs.org",
            srcs: slice::from_ref(&src),
            tag: "latest",
            tgz_out: &tgz,
        })
        .expect("pack");
        assert_eq!(digest, dx_digest::sha256_file_hex(&tgz).expect("hex"));
        let (name, tag, registry, _, _) = npm_verify_pack(&tgz, &feed).expect("verify");
        assert_eq!(name, "npm-demo");
        assert_eq!(tag, "latest");
        assert_eq!(registry, "https://registry.npmjs.org");
        let members = npm_tar_members(&tgz).expect("members");
        assert_eq!(members, vec![format!("package/{}", manifest_name())]);
        assert_eq!(
            npm_npmrc_line("registry.npmjs.org", "tok"),
            "//registry.npmjs.org/:_authToken=tok\n"
        );
        let body = fs::read_to_string(&feed).expect("feed");
        assert!(body.ends_with('\n'));
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&body).expect("feed parses"),
            serde_json::json!({
                "access": "public",
                "files": [&format!("package/{}", manifest_name())],
                "name": "npm-demo",
                "provenance": "required",
                "registry": "https://registry.npmjs.org",
                "sha256": digest,
                "tag": "latest",
                "tarball": "npm_demo.tgz",
            })
        );
    }

    #[test]
    fn npm_tar_members_refuses_a_dot_dot_member() {
        let scratch = scratch_dir();
        let tgz = scratch.path().join("escape.tgz");
        fs::write(&tgz, raw_tar_gz(&format!("../{}", manifest_name()), b"{}")).expect("write");
        let error = npm_tar_members(&tgz).expect_err("dot dot");
        assert!(error.to_string().contains("'..'"), "{error}");
    }

    #[test]
    fn npm_tar_members_rejects_a_bad_header_checksum() {
        let scratch = scratch_dir();
        let src = scratch.path().join(manifest_name());
        fs::write(&src, b"{\"name\": \"npm-demo\", \"version\": \"0.0.0\"}\n").expect("write src");
        let good = scratch.path().join("good.tgz");
        drop(
            npm_create_pack(&NpmPack {
                access: "public",
                feed_out: &scratch.path().join("good.feed.json"),
                package: "npm-demo",
                provenance: "required",
                registry: "https://registry.npmjs.org",
                srcs: slice::from_ref(&src),
                tag: "latest",
                tgz_out: &good,
            })
            .expect("pack"),
        );
        assert_eq!(npm_tar_members(&good).expect("members").len(), 1);
        let mut tar = Vec::new();
        let _unused = GzDecoder::new(File::open(&good).expect("open tgz"))
            .read_to_end(&mut tar)
            .expect("decode");
        tar[100] ^= 1;
        let bad = scratch.path().join("bad.tgz");
        fs::write(&bad, dx_archive::gzip(&tar).expect("gz")).expect("write bad");
        let _unused2 = npm_tar_members(&bad).unwrap_err();
    }

    fn nested_npm_package(root: &Path) -> Vec<PathBuf> {
        vec![
            write_crate_file(
                root,
                manifest_name(),
                "{\"name\": \"npm-nested\", \"version\": \"1.0.0\", \"main\": \"dist/index.js\", \"types\": \"dist/index.d.ts\", \"exports\": {\".\": \"./dist/index.js\", \"./util\": \"./dist/util/index.js\"}, \"bin\": {\"npm-nested\": \"bin/cli.js\"}}\n",
            ),
            write_crate_file(
                root,
                "dist/index.js",
                "const util = require('./util');\nmodule.exports = { value: 41 + util.one };\n",
            ),
            write_crate_file(root, "dist/index.d.ts", "export const value: number;\n"),
            write_crate_file(root, "dist/util/index.js", "module.exports = { one: 1 };\n"),
            write_crate_file(
                root,
                "bin/cli.js",
                "#!/usr/bin/env node\nconsole.log(require('../dist').value);\n",
            ),
        ]
    }

    fn pack_nested_npm(scratch: &Path) -> PathBuf {
        let srcs = nested_npm_package(&scratch.join("in/pkg"));
        let tgz = scratch.join("nested.tgz");
        drop(
            npm_create_pack(&NpmPack {
                access: "public",
                feed_out: &scratch.join("nested.feed.json"),
                package: "npm-nested",
                provenance: "required",
                registry: "https://registry.npmjs.org",
                srcs: &srcs,
                tag: "latest",
                tgz_out: &tgz,
            })
            .expect("pack"),
        );
        tgz
    }

    #[test]
    fn npm_pack_preserves_package_paths() {
        let scratch = scratch_dir();
        let tgz = pack_nested_npm(scratch.path());
        assert_eq!(
            npm_tar_members(&tgz).expect("members"),
            vec![
                "package/bin/cli.js".to_owned(),
                "package/dist/index.d.ts".to_owned(),
                "package/dist/index.js".to_owned(),
                "package/dist/util/index.js".to_owned(),
                format!("package/{}", manifest_name()),
            ]
        );
    }

    #[cfg(unix)]
    #[test]
    fn npm_pack_keeps_executable_modes() {
        use std::os::unix::fs::PermissionsExt as _;
        let scratch = scratch_dir();
        let srcs = nested_npm_package(&scratch.path().join("in/pkg"));
        let cli = &srcs[4];
        fs::set_permissions(cli, Permissions::from_mode(0o755)).expect("chmod");
        let tgz = scratch.path().join("modes.tgz");
        drop(
            npm_create_pack(&NpmPack {
                access: "public",
                feed_out: &scratch.path().join("modes.feed.json"),
                package: "npm-nested",
                provenance: "required",
                registry: "https://registry.npmjs.org",
                srcs: &srcs,
                tag: "latest",
                tgz_out: &tgz,
            })
            .expect("pack"),
        );
        let mut modes = BTreeMap::new();
        dx_archive::visit_entries(
            File::open(&tgz).expect("open"),
            dx_archive::Format::TarGz,
            dx_archive::Limits::default(),
            |entry, _| {
                let _unused = modes.insert(entry.name.to_owned(), entry.mode.expect("mode"));
                Ok(())
            },
        )
        .expect("entries");
        assert_eq!(modes["package/bin/cli.js"], 0o755);
        assert_eq!(modes["package/dist/index.js"], 0o644);
    }

    #[test]
    fn npm_pack_allows_equal_basenames_in_different_directories() {
        let scratch = scratch_dir();
        let tgz = pack_nested_npm(scratch.path());
        let members = npm_tar_members(&tgz).expect("members");
        let indexes = members
            .iter()
            .filter(|member| member.ends_with("/index.js"))
            .count();
        assert_eq!(indexes, 2);
    }

    #[test]
    fn npm_package_paths_reject_collisions_and_escapes() {
        let scratch = scratch_dir();
        let root = scratch.path().join("in");
        let manifest = write_crate_file(&root, manifest_name(), "{}");
        let outside = write_crate_file(scratch.path(), "other/index.js", "");
        let error = npm_package_paths(&[manifest.clone(), outside]).expect_err("outside");
        assert!(
            error.to_string().contains("outside the package root"),
            "{error}"
        );
        drop(write_crate_file(&root, "index.js", ""));
        let error_2 = npm_package_paths(&[manifest.clone(), root.join("src/../index.js")])
            .expect_err("dotdot");
        assert!(
            error_2.to_string().contains("unsafe package path"),
            "{error_2}"
        );
        let error_inner = npm_package_paths(&[
            manifest.clone(),
            root.join("index.js"),
            root.join("index.js"),
        ])
        .expect_err("dup");
        assert!(
            error_inner.to_string().contains("path collision"),
            "{error_inner}"
        );
        let error_owned = npm_package_paths(&[manifest, root.join("src"), root.join("src/a.js")])
            .expect_err("file+dir");
        assert!(
            error_owned
                .to_string()
                .contains("both a file and a directory"),
            "{error_owned}"
        );
        let error_path = npm_package_paths(&[root.join("index.js")]).expect_err("no manifest");
        assert!(
            error_path
                .to_string()
                .contains(&format!("no {}", manifest_name())),
            "{error_path}"
        );
        let error_next = npm_package_paths(&[
            write_crate_file(&root, &format!("a/{}", manifest_name()), "{}"),
            write_crate_file(&root, &format!("b/{}", manifest_name()), "{}"),
        ])
        .expect_err("ambiguous");
        assert!(
            error_next.to_string().contains("ambiguous package root"),
            "{error_next}"
        );
        let _unused = npm_package_paths(&[]).unwrap_err();
    }

    fn hermetic_node_npm() -> (PathBuf, PathBuf) {
        let config =
            resolve_runfile(&env::var("DX_NPM_CONFIG").unwrap_or_default()).expect("DX_NPM_CONFIG");
        let parsed: serde_json::Value =
            serde_json::from_slice(&fs::read(config).expect("read config")).expect("config json");
        let tool =
            |key: &str| resolve_runfile(parsed["config"][key].as_str().expect(key)).expect(key);
        (tool("node_rloc"), tool("npm_cli_rloc"))
    }

    #[test]
    fn npm_pack_installs_into_a_local_consumer() {
        let (node, npm_cli) = hermetic_node_npm();
        let scratch = scratch_dir();
        let tgz = pack_nested_npm(scratch.path());
        let consumer = scratch.path().join("consumer");
        drop(write_crate_file(
            &consumer,
            manifest_name(),
            "{\"name\": \"consumer\", \"version\": \"0.0.0\", \"private\": true}\n",
        ));
        let install = Command::new(&node)
            .arg(&npm_cli)
            .args(["install", "--offline", "--no-audit", "--no-fund"])
            .arg(&tgz)
            .env("npm_config_cache", scratch.path().join("npm-cache"))
            .current_dir(&consumer)
            .run_output()
            .expect("npm install");
        assert!(
            install.status.success(),
            "{}",
            String::from_utf8_lossy(&install.stderr)
        );
        let run = Command::new(&node)
            .args([
                "-e",
                "console.log(require('npm-nested').value + require('npm-nested/util').one)",
            ])
            .current_dir(&consumer)
            .run_output()
            .expect("node");
        assert!(
            run.status.success(),
            "{}",
            String::from_utf8_lossy(&run.stderr)
        );
        assert_eq!(String::from_utf8_lossy(&run.stdout).trim(), "43");
        assert!(
            consumer
                .join("node_modules/npm-nested/dist/index.d.ts")
                .is_file()
        );
        assert!(consumer.join("node_modules/.bin/npm-nested").exists());
    }

    #[test]
    fn npm_cli_pack_and_publish_dry_run_accept_the_staged_package() {
        let (node, npm_cli) = hermetic_node_npm();
        let scratch = scratch_dir();
        let pkg = scratch.path().join("pkg");
        fs::create_dir_all(&pkg).expect("pkg");
        fs::write(
            pkg.join(manifest_name()),
            b"{\"name\": \"@s/npm-demo\", \"version\": \"0.0.0\"}\n",
        )
        .expect("write");
        let tgz = scratch.path().join("out.tgz");
        let feed = scratch.path().join("out.feed.json");
        drop(
            npm_create_pack(&NpmPack {
                access: "restricted",
                feed_out: &feed,
                package: "@s/npm-demo",
                provenance: "none",
                registry: "https://registry.npmjs.org",
                srcs: &[pkg.join(manifest_name())],
                tag: "latest",
                tgz_out: &tgz,
            })
            .expect("pack"),
        );
        let run = |args: Vec<OsString>| {
            Command::new(&node)
                .arg(&npm_cli)
                .args(args)
                .env("npm_config_cache", scratch.path().join("npm-cache"))
                .env("npm_config_userconfig", scratch.path().join("npmrc"))
                .env("npm_config_update_notifier", "false")
                .current_dir(scratch.path())
                .run_output()
                .expect("npm")
        };
        let packed = run(vec![
            "pack".into(),
            "--dry-run".into(),
            "--json".into(),
            pkg.into(),
        ]);
        assert!(packed.status.success(), "{packed:?}");
        let mut args = npm_publish_args(
            &tgz,
            "latest",
            "restricted",
            "https://registry.npmjs.org",
            "none",
        );
        args.push("--dry-run".into());
        let published = run(args);
        let text = format!(
            "{}{}",
            String::from_utf8_lossy(&published.stderr),
            String::from_utf8_lossy(&published.stdout)
        );
        assert!(published.status.success(), "{text}");
        assert!(text.contains("@s/npm-demo"), "{text}");
    }

    #[test]
    fn npm_feed_parser_reads_escapes_brackets_and_unicode() {
        let body = r#"{ "tarball":"a.tgz", "tag":"t", "sha256":"d", "registry":"r", "access":"public", "provenance":"none",
            "name": "a\"b\\c\nd", "extra": [1, {"x": "]"}],
            "files": ["package/[id].js", "package/]x[.js", "y\\z", "w\"q", "\u00e6\u0041", "æ"] }"#;
        let feed = parse_npm_feed(body).expect("feed");
        assert_eq!(feed.name, "a\"b\\c\nd");
        assert_eq!(
            feed.files,
            [
                "package/[id].js",
                "package/]x[.js",
                "y\\z",
                "w\"q",
                "\u{e6}A",
                "\u{e6}"
            ]
        );
    }

    #[test]
    fn npm_feed_parser_rejects_bad_documents() {
        let good = r#"{"access": "public", "files": [], "name": "n", "provenance": "none", "registry": "r", "sha256": "d", "tag": "t", "tarball": "a.tgz"}"#;
        drop(parse_npm_feed(good).expect("good"));
        let bad = [
            "",
            "[]",
            r#"{"name": "#,
            r#"{"files": ["a"#,
            r#"{"files": [], "name": "n", "registry": "r", "sha256": "d", "tag": "t"}"#,
            r#"{"files": [], "name": "n", "registry": "r", "sha256": "d", "tag": "t", "tarball": "a"}"#,
            r#"{"files": 7, "name": "n", "registry": "r", "sha256": "d", "tag": "t", "tarball": "a"}"#,
            r#"{"files": [1], "name": "n", "registry": "r", "sha256": "d", "tag": "t", "tarball": "a"}"#,
            r#"{"files": [], "name": 7, "registry": "r", "sha256": "d", "tag": "t", "tarball": "a"}"#,
            r#"{"files": [], "name": "n", "name": "m", "registry": "r", "sha256": "d", "tag": "t", "tarball": "a"}"#,
            r#"{"files": [], "files": ["x"], "name": "n", "registry": "r", "sha256": "d", "tag": "t", "tarball": "a"}"#,
        ];
        for body in bad {
            let error = parse_npm_feed(body).expect_err(body);
            assert_eq!(error.kind(), io::ErrorKind::InvalidData, "{body}");
        }
    }

    #[test]
    fn npm_find_pack_inputs_reads_manifest_entries() {
        if env_test_in_child("npm::tests::npm_find_pack_inputs_reads_manifest_entries") {
            return;
        }
        let scratch = scratch_dir();
        let tgz = scratch.path().join("npm_demo.tgz");
        fs::write(&tgz, b"tarball-bytes").expect("write tgz");
        let feed = scratch.path().join("npm_demo.feed.json");
        fs::write(
            &feed,
            b"{\"name\": \"npm-demo\", \"tarball\": \"npm_demo.tgz\"}\n",
        )
        .expect("write feed");
        let manifest = scratch.path().join("manifest.txt");
        fs::write(
            &manifest,
            format!(
                "_main/npm/nested/npm_demo.feed.json {}\n_main/npm/nested/npm_demo.tgz {}\n",
                feed.display(),
                tgz.display()
            ),
        )
        .expect("write manifest");
        with_env(
            &[
                ("RUNFILES_DIR", None),
                (
                    "RUNFILES_MANIFEST_FILE",
                    Some(manifest.to_string_lossy().as_ref()),
                ),
            ],
            || {
                let (found_feed, found_tgz) = npm_find_pack_inputs(
                    "_main/npm/nested/npm_demo.feed.json",
                    "_main/npm/nested/npm_demo.tgz",
                )
                .expect("pack pair");
                assert_eq!(found_feed, feed);
                assert_eq!(found_tgz, tgz);
                let error = npm_find_pack_inputs("npm_demo.feed.json", "npm_demo.tgz")
                    .expect_err("basename is not a key");
                assert_eq!(error.kind(), io::ErrorKind::NotFound);
                assert!(error.to_string().contains("npm_demo.feed.json"));
            },
        );
        let empty_dir = scratch.path().join("empty-runfiles");
        fs::create_dir_all(&empty_dir).expect("empty runfiles");
        with_env(
            &[
                ("RUNFILES_DIR", Some(empty_dir.to_string_lossy().as_ref())),
                ("RUNFILES_MANIFEST_FILE", None),
            ],
            || {
                let error = npm_find_pack_inputs("_main/a.feed.json", "_main/a.tgz")
                    .expect_err("no feed under runfiles");
                assert_eq!(error.kind(), io::ErrorKind::NotFound);
            },
        );
    }

    #[test]
    fn npmrc_written_with_owner_only_permissions() {
        let path = npm_write_npmrc("registry.npmjs.org", "tok").expect("npmrc");
        assert_eq!(
            fs::read_to_string(&path).expect("read npmrc"),
            "//registry.npmjs.org/:_authToken=tok\n"
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let mode = fs::metadata(&path).expect("stat").permissions().mode();
            assert_eq!(mode & 0o777, 0o600, "npmrc must stay owner-only");
        }
        let parent = path.parent().expect("npmrc parent");
        assert_ne!(parent, env::temp_dir().as_path());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let mode = fs::metadata(parent).expect("stat").permissions().mode();
            assert_eq!(mode & 0o777, 0o700, "npmrc dir must stay owner-only");
        }
        fs::remove_dir_all(parent).expect("cleanup");
    }

    #[test]
    fn npm_access_error_covers_scope_and_mode() {
        assert!(npm_access_error("npm-demo", "public").is_none());
        assert!(npm_access_error("@s/npm-demo", "public").is_none());
        assert!(npm_access_error("@s/npm-demo", "restricted").is_none());
        let unscoped = npm_access_error("npm-demo", "restricted").expect("unscoped");
        assert!(unscoped.contains("needs a scoped package"), "{unscoped}");
        let unknown = npm_access_error("npm-demo", "private").expect("unknown");
        assert!(unknown.contains("invalid access"), "{unknown}");
        for bad in ["@scope", "@/name", "@a/b/c", "a/b"] {
            assert!(npm_access_error(bad, "public").is_some(), "{bad}");
        }
    }

    #[test]
    fn npm_publish_args_carry_access_and_no_secret() {
        let tgz = Path::new("/stage/p.tgz");
        let public = npm_publish_args(tgz, "latest", "public", "https://r.example", "required");
        let public_next: Vec<String> = public
            .iter()
            .map(|path| path.to_string_lossy().into_owned())
            .collect();
        assert_eq!(public_next[..2], ["publish", "/stage/p.tgz"]);
        let flag = |name: &str| {
            let at = public_next
                .iter()
                .position(|path| path == name)
                .expect(name);
            public_next[at + 1].as_str()
        };
        assert_eq!(flag("--tag"), "latest");
        assert_eq!(flag("--access"), "public");
        assert_eq!(flag("--registry"), "https://r.example");
        assert!(public_next.contains(&"--provenance".to_owned()));
        let restricted = npm_publish_args(tgz, "next", "restricted", "https://r.example", "none");
        let restricted_next: Vec<String> = restricted
            .iter()
            .map(|path| path.to_string_lossy().into_owned())
            .collect();
        assert!(restricted_next.contains(&"restricted".to_owned()));
        assert!(!restricted_next.contains(&"--provenance".to_owned()));
        assert!(restricted_next.contains(&"--provenance=false".to_owned()));
    }

    #[test]
    fn npm_pack_rejects_restricted_unscoped_before_writing() {
        let scratch = scratch_dir();
        let src = scratch.path().join(manifest_name());
        fs::write(&src, b"{\"name\": \"npm-demo\", \"version\": \"0.0.0\"}\n").expect("write");
        let tgz = scratch.path().join("out.tgz");
        let feed = scratch.path().join("out.feed.json");
        let error = npm_create_pack(&NpmPack {
            access: "restricted",
            feed_out: &feed,
            package: "npm-demo",
            provenance: "none",
            registry: "https://registry.npmjs.org",
            srcs: &[src],
            tag: "latest",
            tgz_out: &tgz,
        })
        .expect_err("mismatch");
        assert!(
            error.to_string().contains("needs a scoped package"),
            "{error}"
        );
        assert!(!tgz.exists() && !feed.exists());
    }

    #[test]
    fn npm_verify_pack_reports_restricted_access() {
        let scratch = scratch_dir();
        let src = scratch.path().join(manifest_name());
        fs::write(
            &src,
            b"{\"name\": \"@s/npm-demo\", \"version\": \"0.0.0\"}\n",
        )
        .expect("write");
        let tgz = scratch.path().join("out.tgz");
        let feed = scratch.path().join("out.feed.json");
        drop(
            npm_create_pack(&NpmPack {
                access: "restricted",
                feed_out: &feed,
                package: "@s/npm-demo",
                provenance: "none",
                registry: "https://registry.npmjs.org",
                srcs: &[src],
                tag: "latest",
                tgz_out: &tgz,
            })
            .expect("pack"),
        );
        let (name, _, registry, access, _) = npm_verify_pack(&tgz, &feed).expect("verify");
        assert_eq!(name, "@s/npm-demo");
        assert_eq!(registry, "https://registry.npmjs.org");
        assert_eq!(access, "restricted");
        let body = fs::read_to_string(&feed).expect("feed");
        fs::write(&feed, body.replace("\"@s/npm-demo\"", "\"npm-demo\"")).expect("tamper");
        let error = npm_verify_pack(&tgz, &feed).expect_err("tampered");
        assert!(
            error.to_string().contains("needs a scoped package"),
            "{error}"
        );
    }

    #[test]
    fn npm_deploy_rejects_former_dry_run_request() {
        if env_test_in_child("npm::tests::npm_deploy_rejects_former_dry_run_request") {
            return;
        }
        with_env(&[("NPM_PUBLISH_DRY_RUN", Some("1"))], || {
            assert_eq!(
                npm_deploy_main(&["prog".to_owned()], "a.feed.json", "a.tgz"),
                1i32
            );
        });
    }

    #[test]
    fn npm_pack_main_requires_full_argv() {
        let short: Vec<String> = ["npm_pack", "a", "b", "c", "d", "e"]
            .iter()
            .map(|text| (*text).to_owned())
            .collect();
        assert_eq!(npm_pack_main(&short), 1i32);
    }

    #[test]
    fn npm_bracketed_filename_round_trips_through_verify() {
        let scratch = scratch_dir();
        let src = scratch.path().join("[id].js");
        fs::write(&src, b"module.exports = 1;\n").expect("write src");
        let manifest = scratch.path().join(manifest_name());
        fs::write(
            &manifest,
            b"{\"name\": \"npm-demo\", \"version\": \"1.0.0\"}\n",
        )
        .expect("write manifest");
        let tgz = scratch.path().join("npm_demo.tgz");
        let feed = scratch.path().join("npm_demo.feed.json");
        drop(
            npm_create_pack(&NpmPack {
                access: "public",
                feed_out: &feed,
                package: "npm-demo",
                provenance: "required",
                registry: "https://registry.npmjs.org",
                srcs: &[manifest, src],
                tag: "latest",
                tgz_out: &tgz,
            })
            .expect("pack"),
        );
        let (name, _, _, _, _) = npm_verify_pack(&tgz, &feed).expect("verify");
        assert_eq!(name, "npm-demo");
        let members = npm_tar_members(&tgz).expect("members");
        assert_eq!(
            members,
            [
                "package/[id].js",
                format!("package/{}", manifest_name()).as_str()
            ]
        );

        let body = fs::read_to_string(&feed).expect("read feed");
        let reordered = scratch.path().join("reordered.feed.json");
        let parsed: serde_json::Value = serde_json::from_str(&body).expect("json");
        fs::write(&reordered, serde_json::to_string(&parsed).expect("compact")).expect("write");
        drop(npm_verify_pack(&tgz, &reordered).expect("whitespace does not matter"));

        let tampered = scratch.path().join("tampered.feed.json");
        fs::write(&tampered, body.replace("package/[id].js", "package/[x].js")).expect("write");
        let error = npm_verify_pack(&tgz, &tampered).expect_err("member mismatch");
        assert_eq!(error.kind(), io::ErrorKind::InvalidData);
    }

    #[test]
    fn npm_verify_and_pack_report_feed_problems() {
        let scratch = scratch_dir();
        let src = scratch.path().join(manifest_name());
        fs::write(&src, b"{\"name\": \"npm-demo\", \"version\": \"1.0.0\"}\n").expect("write src");
        let tgz = scratch.path().join("npm_demo.tgz");
        let feed = scratch.path().join("npm_demo.feed.json");
        drop(
            npm_create_pack(&NpmPack {
                access: "public",
                feed_out: &feed,
                package: "npm-demo",
                provenance: "required",
                registry: "https://registry.npmjs.org",
                srcs: slice::from_ref(&src),
                tag: "latest",
                tgz_out: &tgz,
            })
            .expect("pack"),
        );
        let (name, tag, registry, _, _) = npm_verify_pack(&tgz, &feed).expect("verify");
        assert_eq!(name, "npm-demo");
        assert_eq!(tag, "latest");
        assert_eq!(registry, "https://registry.npmjs.org");

        let body = fs::read_to_string(&feed).expect("read feed");
        for field in ["name", "tag", "registry", "tarball", "sha256", "files"] {
            let stripped = body
                .lines()
                .filter(|line| !line.contains(&format!("\"{field}\"")))
                .collect::<Vec<_>>()
                .join("\n");
            let path = scratch.path().join(format!("missing_{field}.feed.json"));
            fs::write(&path, stripped).expect("write feed");
            let error = npm_verify_pack(&tgz, &path).expect_err(field);
            assert_eq!(error.kind(), io::ErrorKind::InvalidData, "{field}");
        }

        let wrong_members = scratch.path().join("wrong_members.feed.json");
        fs::write(
            &wrong_members,
            body.replace(
                &format!("package/{}", manifest_name()),
                "package/absent.json",
            ),
        )
        .expect("write feed");
        let error = npm_verify_pack(&tgz, &wrong_members).expect_err("member mismatch");
        assert_eq!(error.kind(), io::ErrorKind::InvalidData);
    }

    #[test]
    fn npm_pack_main_packs_and_reports_failures() {
        let scratch = scratch_dir();
        let src = scratch.path().join(manifest_name());
        fs::write(&src, b"{\"name\": \"npm-demo\", \"version\": \"1.0.0\"}\n").expect("write src");
        let tgz = scratch.path().join("npm_demo.tgz");
        let feed = scratch.path().join("npm_demo.feed.json");
        let argv = vec![
            "npm_pack".to_owned(),
            "npm-demo".to_owned(),
            "latest".to_owned(),
            "https://registry.npmjs.org".to_owned(),
            "public".to_owned(),
            "required".to_owned(),
            tgz.to_string_lossy().into_owned(),
            feed.to_string_lossy().into_owned(),
            src.to_string_lossy().into_owned(),
        ];
        assert_eq!(npm_pack_main(&argv), 0i32);
        assert!(tgz.is_file());
        assert!(feed.is_file());
        let mut missing_src = argv;
        drop(missing_src.pop());
        missing_src.push(
            scratch
                .path()
                .join("absent.json")
                .to_string_lossy()
                .into_owned(),
        );
        assert_eq!(npm_pack_main(&missing_src), 1i32);
    }

    fn stage_npm_demo(root: &Path, provenance: &str) -> PathBuf {
        let runfiles = root.join("runfiles");
        fs::create_dir_all(&runfiles).expect("runfiles");
        let src = runfiles.join(manifest_name());
        fs::write(&src, b"{\"name\": \"npm-demo\", \"version\": \"1.0.0\"}\n").expect("write src");
        let bracketed = runfiles.join("[id].js");
        fs::write(&bracketed, b"module.exports = 1;\n").expect("write bracketed");
        drop(
            npm_create_pack(&NpmPack {
                access: "public",
                feed_out: &runfiles.join("npm_demo.feed.json"),
                package: "npm-demo",
                provenance,
                registry: "https://registry.npmjs.org",
                srcs: &[src, bracketed],
                tag: "latest",
                tgz_out: &runfiles.join("npm_demo.tgz"),
            })
            .expect("pack"),
        );
        runfiles
    }

    #[test]
    fn npm_deploy_main_releases_a_staged_pack() {
        if env_test_in_child("npm::tests::npm_deploy_main_releases_a_staged_pack") {
            return;
        }
        let scratch = scratch_dir();
        let runfiles = stage_npm_demo(scratch.path(), "required");
        let outdir = tempfile_stage_dir("dx-deploy-npm-").expect("outdir");
        let argv = vec!["prog".to_owned(), outdir.to_string_lossy().into_owned()];
        with_env(
            &[
                ("RUNFILES_DIR", Some(runfiles.to_string_lossy().as_ref())),
                ("RUNFILES_MANIFEST_FILE", None),
                ("DX_BUILD_MODE", Some("dx_build_dev")),
                ("BUILD_WORKSPACE_DIRECTORY", None),
                ("DX_DEPLOY_LIVE", None),
                ("NPM_PUBLISH_APPROVED", None),
            ],
            || {
                assert_eq!(
                    npm_deploy_main(&argv, "npm_demo.feed.json", "npm_demo.tgz"),
                    0i32
                );
            },
        );
        assert!(outdir.join("npm_demo.tgz").is_file());
        assert!(
            outdir
                .join("npm_demo-feed")
                .join("npm_demo.feed.json")
                .is_file()
        );
        assert!(
            npm_tar_members(&outdir.join("npm_demo.tgz"))
                .expect("members")
                .contains(&"package/[id].js".to_owned())
        );
        fs::remove_dir_all(&outdir).expect("cleanup");
    }

    #[test]
    fn npm_provenance_policy_rejects_unsupported_combinations() {
        let npmjs = "https://registry.npmjs.org";
        assert!(npm_provenance_error("public", npmjs, "required").is_none());
        assert!(npm_provenance_error("public", npmjs, "none").is_none());
        assert!(npm_provenance_error("restricted", "https://npm.example.com", "none").is_none());
        let restricted = npm_provenance_error("restricted", npmjs, "required").expect("restricted");
        assert!(restricted.contains("not supported with access 'restricted'"));
        let private = npm_provenance_error("public", "https://npm.example.com/repo", "required")
            .expect("registry");
        assert!(private.contains("not supported by registry"));
        let unknown = npm_provenance_error("public", npmjs, "auto").expect("unknown");
        assert!(unknown.contains("want 'required' or 'none'"));
    }

    #[test]
    fn npm_create_pack_refuses_unsupported_provenance_before_writing() {
        let scratch = scratch_dir();
        let src = scratch.path().join(manifest_name());
        fs::write(&src, b"{\"name\": \"x\", \"version\": \"1.0.0\"}\n").expect("write");
        let tgz = scratch.path().join("x.tgz");
        let feed = scratch.path().join("x.feed.json");
        let error = npm_create_pack(&NpmPack {
            access: "restricted",
            feed_out: &feed,
            package: "@s/x",
            provenance: "required",
            registry: "https://registry.npmjs.org",
            srcs: &[src],
            tag: "latest",
            tgz_out: &tgz,
        })
        .expect_err("restricted provenance");
        assert_eq!(error.kind(), io::ErrorKind::InvalidInput);
        assert!(!tgz.exists() && !feed.exists());
    }

    #[test]
    fn npm_publish_args_state_the_provenance_policy() {
        let tgz = Path::new("x.tgz");
        let required = npm_publish_args(tgz, "latest", "public", "https://r", "required");
        assert!(required.iter().any(|arg| arg == "--provenance"));
        let none = npm_publish_args(tgz, "latest", "restricted", "https://r", "none");
        assert!(none.iter().any(|arg| arg == "--provenance=false"));
        assert!(!none.iter().any(|arg| arg == "--provenance"));
    }

    #[test]
    fn npm_provenance_unavailable_without_identity() {
        if env_test_in_child("npm::tests::npm_provenance_unavailable_without_identity") {
            return;
        }
        let none = [
            ("ACTIONS_ID_TOKEN_REQUEST_URL", None),
            ("SIGSTORE_ID_TOKEN", None),
        ];
        with_env(&none, || {
            let error = npm_provenance_unavailable("required").expect("unavailable");
            assert!(error.contains("publishing nothing"));
            assert!(npm_provenance_unavailable("none").is_none());
        });
        with_env(
            &[
                (
                    "ACTIONS_ID_TOKEN_REQUEST_URL",
                    Some("https://ci.example/token"),
                ),
                ("SIGSTORE_ID_TOKEN", None),
            ],
            || assert!(npm_provenance_unavailable("required").is_none()),
        );
    }

    fn fake_npm(dir: &Path, exit: i32) -> PathBuf {
        stub_tool(dir, &format!("record-{exit}"))
    }

    #[test]
    fn npm_check_staged_refuses_a_changed_tarball() {
        let scratch = scratch_dir();
        let tgz = scratch.path().join("a.tgz");
        fs::write(&tgz, b"good").expect("write");
        let sha = dx_digest::sha256_file_hex(&tgz).expect("sha");
        let feed = scratch.path().join("feed.json");
        fs::write(&feed, format!(
                r#"{{"access": "public", "files": [], "name": "n", "provenance": "none", "registry": "r", "sha256": "{sha}", "tag": "t", "tarball": "a.tgz"}}"#
            )).expect("feed");
        npm_check_staged(&tgz, &feed).unwrap();
        fs::write(&tgz, b"bad").expect("write");
        let error = npm_check_staged(&tgz, &feed).expect_err("mismatch");
        assert!(error.to_string().contains("checksum mismatch"), "{error}");
    }

    #[test]
    fn npm_run_publish_passes_policy_and_keeps_the_token_out_of_args() {
        if env_test_in_child(
            "npm::tests::npm_run_publish_passes_policy_and_keeps_the_token_out_of_args",
        ) {
            return;
        }
        let scratch = scratch_dir();
        let npm = fake_npm(scratch.path(), 0);
        let args = npm_publish_args(
            Path::new("x.tgz"),
            "latest",
            "public",
            "https://registry.npmjs.org",
            "required",
        );
        let code = with_env(
            &[
                ("DX_LEAK_PROBE", Some("1")),
                ("NPM_API_TOKEN", Some("sekret")),
                ("GITHUB_TOKEN", Some("gh-sekret")),
                ("CI_JOB_TOKEN", Some("job-sekret")),
                ("CI_PROJECT_URL", Some("https://gitlab.example/p")),
                (
                    "ACTIONS_ID_TOKEN_REQUEST_URL",
                    Some("https://ci.example/token"),
                ),
            ],
            || {
                npm_run_publish(
                    &npm,
                    Path::new("npm-cli.js"),
                    "registry.npmjs.org",
                    "sekret",
                    &args,
                )
            },
        );
        assert_eq!(code, 0i32);
        let seen = fs::read_to_string(scratch.path().join("args.txt")).expect("args");
        assert!(seen.contains("--provenance\n"));
        assert!(seen.contains("--userconfig"));
        assert!(!seen.contains("sekret"));
        let env = fs::read_to_string(scratch.path().join("env.txt")).expect("env");
        assert!(!env.contains("DX_LEAK_PROBE"), "{env}");
        assert!(!env.contains("sekret"), "{env}");
        assert!(
            env.lines()
                .any(|line| line == "ACTIONS_ID_TOKEN_REQUEST_URL=https://ci.example/token")
        );
        assert!(
            env.lines()
                .any(|line| line == "CI_PROJECT_URL=https://gitlab.example/p")
        );
    }

    #[test]
    fn npm_run_publish_refuses_a_token_that_breaks_the_npmrc_line() {
        let scratch = scratch_dir();
        let npm = fake_npm(scratch.path(), 0);
        for token in ["tok\nregistry=https://evil.invalid/", "tok en", "tok\r"] {
            assert_eq!(
                npm_run_publish(
                    &npm,
                    Path::new("npm-cli.js"),
                    "registry.npmjs.org",
                    token,
                    &[]
                ),
                1i32
            );
            assert!(
                !scratch.path().join("args.txt").exists(),
                "{token:?} ran npm"
            );
        }
    }

    #[test]
    fn npm_run_publish_surfaces_tool_failure_and_refusal() {
        let scratch = scratch_dir();
        let args = npm_publish_args(
            Path::new("x.tgz"),
            "latest",
            "public",
            "https://r",
            "required",
        );
        let refused = fake_npm(scratch.path(), 1);
        assert_eq!(
            npm_run_publish(&refused, Path::new("npm-cli.js"), "r", "tok", &args),
            1i32
        );
        let failed = fake_npm(scratch.path(), 7);
        assert_eq!(
            npm_run_publish(&failed, Path::new("npm-cli.js"), "r", "tok", &args),
            7i32
        );
        assert_eq!(
            npm_run_publish(
                &scratch.path().join("absent"),
                Path::new("npm-cli.js"),
                "r",
                "tok",
                &args
            ),
            1i32
        );
    }

    #[cfg(unix)]
    #[test]
    fn npm_run_publish_reports_a_signal_death_as_failure() {
        let scratch = scratch_dir();
        let args = npm_publish_args(
            Path::new("x.tgz"),
            "latest",
            "public",
            "https://r",
            "required",
        );
        let killed = scratch.path().join("killed");
        dx_testing::executable_script(&killed, "#!/bin/sh\nkill -9 $$\n");
        assert_eq!(
            npm_run_publish(&killed, Path::new("npm-cli.js"), "r", "tok", &args),
            1i32
        );
    }

    #[test]
    fn npm_deploy_main_requires_owner_approval_for_live_publish() {
        if env_test_in_child("npm::tests::npm_deploy_main_requires_owner_approval_for_live_publish")
        {
            return;
        }
        let scratch = scratch_dir();
        let runfiles = stage_npm_demo(scratch.path(), "none");
        drop(stub_tool(&runfiles, "npm"));
        fs::write(runfiles.join("npm-cli.js"), b"").expect("npm-cli");
        let args_file = runfiles.join("args.txt");
        let npm_rloc = dx_path::host::host_filename("npm");
        let pinned = NpmApiSettings {
            api_compat: "off",
            api_baseline: "registry",
            api_extractor_rloc: "",
            node_rloc: &npm_rloc,
            npm_cli_rloc: "npm-cli.js",
        };
        for (approved, want) in [
            (None, 1i32),
            (Some("0"), 1i32),
            (Some("true"), 1i32),
            (Some("1"), 0i32),
        ] {
            let outdir = tempfile_stage_dir("dx-deploy-npm-").expect("outdir");
            let argv = vec!["prog".to_owned(), outdir.to_string_lossy().into_owned()];
            with_env(
                &[
                    ("RUNFILES_DIR", Some(runfiles.to_string_lossy().as_ref())),
                    ("RUNFILES_MANIFEST_FILE", None),
                    ("BUILD_WORKSPACE_DIRECTORY", None),
                    ("DX_DEPLOY_LIVE", Some("1")),
                    ("NPM_PUBLISH_DRY_RUN", None),
                    ("NPM_API_TOKEN", Some("sekret")),
                    ("NPM_PUBLISH_APPROVED", approved),
                ],
                || {
                    assert_eq!(
                        npm_deploy_main_checked(
                            &argv,
                            "npm_demo.feed.json",
                            "npm_demo.tgz",
                            &pinned,
                        ),
                        want,
                        "approval {approved:?}"
                    );
                },
            );
            fs::remove_dir_all(&outdir).expect("cleanup");
            if want == 1i32 {
                assert!(!args_file.exists(), "npm ran with approval {approved:?}");
            }
        }
        let seen = fs::read_to_string(&args_file).expect("npm ran once approved");
        assert!(seen.contains("publish"));
        assert!(!seen.contains("sekret"));
    }

    #[test]
    fn breaking_api_change_stops_a_live_npm_publish_before_npm_runs() {
        if env_test_in_child(
            "npm::tests::breaking_api_change_stops_a_live_npm_publish_before_npm_runs",
        ) {
            return;
        }
        let scratch = scratch_dir();
        let runfiles = scratch.path().join("runfiles");
        let bin = scratch.path().join("bin");
        for dir in [&runfiles, &bin] {
            fs::create_dir_all(dir).expect("dir");
        }
        drop(stub_tool(&bin, "npm"));
        let published = scratch.path().join("published.tgz");
        types_package("0.9.0", "export declare function a(): void;\n", &published);
        let tarball = fs::read(&published).expect("published");
        let registry = static_registry(|origin| {
            let packument = format!(
                "{{\"versions\":{{\"0.9.0\":{{\"dist\":{{\"tarball\":\"{origin}/npm-demo/-/npm-demo-0.9.0.tgz\"}}}}}}}}"
            );
            vec![
                ("/npm-demo".to_owned(), packument.into_bytes()),
                ("/npm-demo/-/npm-demo-0.9.0.tgz".to_owned(), tarball),
            ]
        });
        let manifest = runfiles.join(manifest_name());
        fs::write(
            &manifest,
            b"{\"name\": \"npm-demo\", \"version\": \"1.0.0\", \"types\": \"./index.d.ts\"}\n",
        )
        .expect("manifest");
        let index = runfiles.join("index.d.ts");
        fs::write(&index, b"export declare function b(): void;\n").expect("index");
        drop(
            npm_create_pack(&NpmPack {
                access: "public",
                feed_out: &runfiles.join("npm_demo.feed.json"),
                package: "npm-demo",
                provenance: "none",
                registry: &registry,
                srcs: &[manifest, index],
                tag: "latest",
                tgz_out: &runfiles.join("npm_demo.tgz"),
            })
            .expect("pack"),
        );
        let extractor_rloc = dx_path::host::host_filename("api-extractor");
        drop(stub_tool(&runfiles, "api-extractor"));
        let marker = runfiles.join("extractor-ran");
        let path = env::join_paths(
            std::iter::once(bin.clone())
                .chain(env::split_paths(&env::var_os("PATH").unwrap_or_default())),
        )
        .expect("path")
        .to_string_lossy()
        .into_owned();
        let outdir = tempfile_stage_dir("dx-deploy-npm-").expect("outdir");
        let argv = vec!["prog".to_owned(), outdir.to_string_lossy().into_owned()];
        let api = NpmApiSettings {
            api_compat: "fail",
            api_baseline: "registry",
            api_extractor_rloc: &extractor_rloc,
            node_rloc: "",
            npm_cli_rloc: "",
        };
        let code = with_env(
            &[
                ("RUNFILES_DIR", Some(runfiles.to_string_lossy().as_ref())),
                ("RUNFILES_MANIFEST_FILE", None),
                ("BUILD_WORKSPACE_DIRECTORY", None),
                ("PATH", Some(path.as_str())),
                ("DX_DEPLOY_LIVE", Some("1")),
                ("NPM_PUBLISH_DRY_RUN", None),
                ("NPM_API_TOKEN", Some("fake")),
                ("NPM_PUBLISH_APPROVED", Some("1")),
            ],
            || npm_deploy_main_checked(&argv, "npm_demo.feed.json", "npm_demo.tgz", &api),
        );
        assert_eq!(code, 1i32);
        assert!(marker.exists(), "the live run skipped the check");
        assert!(
            !bin.join("args.txt").exists(),
            "npm ran after a breaking change"
        );
        fs::remove_dir_all(&outdir).expect("cleanup");
    }

    #[test]
    fn npm_deploy_main_refuses_required_provenance_without_identity() {
        if env_test_in_child(
            "npm::tests::npm_deploy_main_refuses_required_provenance_without_identity",
        ) {
            return;
        }
        let scratch = scratch_dir();
        let runfiles = stage_npm_demo(scratch.path(), "required");
        let outdir = tempfile_stage_dir("dx-deploy-npm-").expect("outdir");
        let argv = vec!["prog".to_owned(), outdir.to_string_lossy().into_owned()];
        with_env(
            &[
                ("RUNFILES_DIR", Some(runfiles.to_string_lossy().as_ref())),
                ("RUNFILES_MANIFEST_FILE", None),
                ("BUILD_WORKSPACE_DIRECTORY", None),
                ("DX_DEPLOY_LIVE", Some("1")),
                ("NPM_API_TOKEN", Some("tok")),
                ("NPM_PUBLISH_APPROVED", Some("1")),
                ("ACTIONS_ID_TOKEN_REQUEST_URL", None),
                ("SIGSTORE_ID_TOKEN", None),
            ],
            || {
                assert_eq!(
                    npm_deploy_main(&argv, "npm_demo.feed.json", "npm_demo.tgz"),
                    1i32
                );
            },
        );
        fs::remove_dir_all(&outdir).expect("cleanup");
    }
}
