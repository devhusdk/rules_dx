use super::auth::{PYPI_OIDC_ENV, pypi_scrub};
use super::error::PypiError;
use super::wheel::pypi_check_pair;
use crate::Env;
use crate::archive::basename;
use crate::run::{
    PUBLISH_CHILD_ENV_KEEP, exit_text, run_publish, runfiles_command, scrubbed_command,
};
use crate::stage::copy_verified;
use core::iter;
use std::fs;
use std::io;
use std::io::Write as _;
use std::path::{Path, PathBuf};

const TWINE_CHILD_ENV_EXTRA: &[&str] = &["REQUESTS_CA_BUNDLE"];

fn pypi_sign(env: &Env, signer: &Path, files: &[PathBuf]) -> Result<Vec<PathBuf>, PypiError> {
    let mut cmd = runfiles_command(env, signer, &[PUBLISH_CHILD_ENV_KEEP, PYPI_OIDC_ENV], &[]);
    let _unused9 = cmd.arg("sign").args(files);
    let out = run_publish(&mut cmd).map_err(PypiError::SignRun)?;
    if !out.success() {
        drop(write!(io::stderr(), "{}", pypi_scrub(&out.stderr, "")));
        return Err(PypiError::SignFailed(exit_text(&out)));
    }
    let attestations: Vec<PathBuf> = files
        .iter()
        .map(|file| {
            let mut name = file.as_os_str().to_owned();
            name.push(".publish.attestation");
            PathBuf::from(name)
        })
        .collect();
    match attestations.iter().find(|path| !path.is_file()) {
        Some(missing) => Err(PypiError::NoAttestation(missing.clone())),
        None => Ok(attestations),
    }
}

pub(super) struct PypiUpload<'src> {
    pub(super) registry_url: &'src str,
    pub(super) signer: Option<&'src Path>,
    pub(super) stage: &'src Path,
    pub(super) token: &'src str,
}

pub(super) fn pypi_duplicate_note(
    output: &str,
    base: &str,
    version: &str,
    url: &str,
) -> Option<String> {
    output
        .to_ascii_lowercase()
        .contains("already exists")
        .then(|| {
            format!(
                "pypi_deploy: {base} version {version} is already on {url}; upload a new version"
            )
        })
}

pub(super) fn pypi_upload(
    env: &Env,
    twine: &Path,
    wheel: &Path,
    sdist: Option<&Path>,
    upload: &PypiUpload<'_>,
) -> i32 {
    let PypiUpload {
        stage,
        registry_url,
        token,
        signer,
    } = *upload;
    let (_, version) = match pypi_check_pair(wheel, sdist) {
        Ok(identity) => identity,
        Err(error) => {
            drop(writeln!(io::stderr(), "pypi_deploy: {error}"));
            return 1;
        }
    };
    let code = pypi_upload_staged(
        env,
        twine,
        (wheel, sdist),
        stage,
        (registry_url, token, signer),
        &version,
    );
    dx_atomic_fs::discard_dir(stage);
    code
}

fn pypi_upload_staged(
    env: &Env,
    twine: &Path,
    (wheel, sdist): (&Path, Option<&Path>),
    stage: &Path,
    (registry_url, token, signer): (&str, &str, Option<&Path>),
    version: &str,
) -> i32 {
    let mut files = Vec::new();
    for src in iter::once(wheel).chain(sdist) {
        let copied = basename(src).and_then(|base| {
            fs::create_dir_all(stage)?;
            let dest = stage.join(base);
            let _unused8 = copy_verified(src, &dest)?;
            Ok(dest)
        });
        match copied {
            Ok(dest) => files.push(dest),
            Err(error) => {
                drop(writeln!(io::stderr(), "pypi_deploy: {error}"));
                return 1;
            }
        }
    }
    let command = |verb: &str| {
        let mut cmd = scrubbed_command(
            env,
            twine,
            &[PUBLISH_CHILD_ENV_KEEP, TWINE_CHILD_ENV_EXTRA],
            &[("TWINE_USERNAME", "__token__"), ("TWINE_PASSWORD", token)],
        );
        let _unused7 = cmd.arg(verb);
        cmd
    };
    let mut check = command("check");
    let _unused6 = check.arg("--strict").args(&files);
    match run_publish(&mut check) {
        Ok(out) if out.success() => {}
        Ok(out) => {
            drop(write!(io::stderr(), "{}", pypi_scrub(&out.stdout, token)));
            drop(write!(io::stderr(), "{}", pypi_scrub(&out.stderr, token)));
            drop(writeln!(
                io::stderr(),
                "pypi_deploy: twine check failed with {}",
                exit_text(&out)
            ));
            return 1;
        }
        Err(error) => {
            drop(writeln!(io::stderr(), "pypi_deploy: {error}"));
            return 1;
        }
    }
    let attestations = match signer.map(|signer_next| pypi_sign(env, signer_next, &files)) {
        Some(Ok(paths)) => paths,
        Some(Err(error)) => {
            drop(writeln!(io::stderr(), "pypi_deploy: {error}"));
            return 1;
        }
        None => Vec::new(),
    };
    let mut upload = command("upload");
    let _unused5 = upload
        .arg("--non-interactive")
        .arg("--repository-url")
        .arg(registry_url)
        .args(&files);
    if !attestations.is_empty() {
        let _unused4 = upload.arg("--attestations").args(&attestations);
    }
    let out = match run_publish(&mut upload) {
        Ok(out) => out,
        Err(error) => {
            drop(writeln!(io::stderr(), "pypi_deploy: {error}"));
            return 1;
        }
    };
    let stdout = pypi_scrub(&out.stdout, token);
    let stderr = pypi_scrub(&out.stderr, token);
    drop(write!(io::stdout(), "{stdout}"));
    drop(write!(io::stderr(), "{stderr}"));
    let base = wheel.file_name().and_then(|n| n.to_str()).unwrap_or("");
    if out.success() {
        drop(writeln!(
            io::stdout(),
            "pypi_deploy: uploaded {base} to {registry_url}"
        ));
        return 0;
    }
    if let Some(note) =
        pypi_duplicate_note(&format!("{stdout}{stderr}"), base, version, registry_url)
    {
        drop(writeln!(io::stderr(), "{note}"));
    }
    drop(writeln!(
        io::stderr(),
        "pypi_deploy: twine failed with {}",
        exit_text(&out)
    ));
    1
}
