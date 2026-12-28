use super::PYPI_GATE;
use super::auth::{PypiAuth, pypi_auth, pypi_credentials, pypi_mint_token};
use super::error::PypiError;
use super::upload::{PypiUpload, pypi_upload};
use super::wheel::{pypi_artifact_identity, pypi_build_wheelhouse, pypi_check_pair};
use crate::Env;
use crate::archive::basename;
use crate::http;
use crate::run::{DeployRun, OwnerGate, deploy_build_mode};
use std::io;
use std::io::Write as _;
use std::path::Path;

#[cfg(test)]
pub(crate) fn pypi_main(
    env: &Env,
    wheel_rloc: &str,
    sdist_rloc: &str,
    dist_name: &str,
    registry_url: &str,
    argv: &[String],
) -> i32 {
    pypi_main_checked(
        env,
        wheel_rloc,
        sdist_rloc,
        dist_name,
        registry_url,
        "",
        argv,
    )
}

pub(crate) fn pypi_main_checked(
    env: &Env,
    wheel_rloc: &str,
    sdist_rloc: &str,
    dist_name: &str,
    registry_url: &str,
    attestations_rloc: &str,
    argv: &[String],
) -> i32 {
    let Some(run) = DeployRun::start(
        env,
        "pypi_deploy",
        "the wheelhouse is exactly the files pinned at analysis time",
        argv,
    ) else {
        return 1;
    };
    let outdir = run.outdir();
    let Some(wheel) = run.resolve(wheel_rloc) else {
        return 1;
    };
    let Some(sdist) = run.resolve_optional(sdist_rloc) else {
        return 1;
    };
    let version = match pypi_check_pair(&wheel, sdist.as_deref()) {
        Ok((_, version)) => version,
        Err(error) => {
            drop(writeln!(io::stderr(), "pypi_deploy: {error}"));
            return 1;
        }
    };
    if OwnerGate::requested(|key: &str| env.or_empty(key)) {
        if PYPI_GATE
            .live_secrets(|key: &str| env.or_empty(key), Some(&version))
            .is_none()
        {
            return 1;
        }
        let credentials = pypi_credentials(pypi_auth(|key: &str| env.or_empty(key)), || {
            let client = http::client().map_err(PypiError::HttpClient)?;
            pypi_mint_token(&client, registry_url, |key: &str| env.or_empty(key))
        });
        let (token, attest) = match credentials {
            Ok(credentials_next) => credentials_next,
            Err(error) => {
                drop(writeln!(io::stderr(), "pypi_deploy: {error}"));
                return 1;
            }
        };
        let signer = if !attest {
            None
        } else if attestations_rloc.is_empty() {
            drop(writeln!(
                io::stderr(),
                "pypi_deploy: attestation signing needs the pinned pypi-attestations; refusing"
            ));
            return 1;
        } else {
            match run.resolve(attestations_rloc) {
                Some(signer) => Some(signer),
                None => return 1,
            }
        };
        return pypi_upload(
            env,
            Path::new("twine"),
            &wheel,
            sdist.as_deref(),
            &PypiUpload {
                stage: &outdir.join(format!("{dist_name}-upload")),
                registry_url,
                token: &token,
                signer: signer.as_deref(),
            },
        );
    }
    match pypi_build_wheelhouse(&wheel, sdist.as_deref(), outdir, dist_name) {
        Ok(house) => {
            let project = basename(&wheel)
                .map_err(PypiError::Basename)
                .and_then(|base| pypi_artifact_identity(&base))
                .map(|(project, _)| project)
                .unwrap_or_default();
            let build_mode = deploy_build_mode(env);
            drop(writeln!(
                io::stdout(),
                "pypi_deploy: staged {dist_name} (build_mode: {build_mode})"
            ));
            let auth = match pypi_auth(|key: &str| env.or_empty(key)) {
                PypiAuth::Token(_) => "PYPI_API_TOKEN",
                PypiAuth::TrustedPublishing => "trusted publishing",
                PypiAuth::Missing => "none",
            };
            drop(writeln!(io::stdout(), "  auth: {auth}"));
            drop(writeln!(io::stdout(), "  wheelhouse: {}", house.display()));
            drop(writeln!(
                io::stdout(),
                "  index: {}",
                house
                    .join("simple-index")
                    .join(&project)
                    .join("index.html")
                    .display()
            ));
            0
        }
        Err(error) => {
            drop(writeln!(io::stderr(), "pypi_deploy: {error}"));
            1
        }
    }
}
