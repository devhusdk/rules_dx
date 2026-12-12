use super::api::maven_api_check;
use super::coordinates::{maven_central_completeness_error, maven_coordinates_check};
use super::error::MavenError;
use super::live::{maven_live_gate, maven_upload_bundle};
use super::pom::maven_pom_version;
use super::repo::{MavenFiles, maven_build_file_repo, maven_bundle_zip};
use super::signing::MavenSigner;
use super::{MAVEN_CENTRAL_CLASSIFIERS, MAVEN_CENTRAL_READ_URL, MAVEN_PUBLISHER_URL};
use crate::Env;
use crate::api_compat::{ApiCheckMode, Baseline, conclude};
use crate::config::{stderr_line, stdout_line};
use crate::http;
use crate::run::OwnerGate;
use crate::{DeployRun, deploy_build_mode, tempfile_stage_dir};
use dx_atomic_fs::path_io;
use std::path::{Path, PathBuf};

#[derive(Default)]
pub(crate) struct MavenLaunch<'input> {
    pub(crate) api_baseline: &'input str,
    pub(crate) api_compat: &'input str,
    pub(crate) artifact: &'input str,
    pub(crate) group: &'input str,
    pub(crate) japicmp_rloc: &'input str,
    pub(crate) jar_rloc: &'input str,
    pub(crate) java_rloc: &'input str,
    pub(crate) javadoc_rloc: &'input str,
    pub(crate) pom_rloc: &'input str,
    pub(crate) sources_rloc: &'input str,
    pub(crate) version: &'input str,
}

fn report(error: &MavenError) {
    stderr_line(format_args!("{}", error.tool_message()));
}

pub(crate) fn maven_main(env: &Env, spec: &MavenLaunch<'_>, argv: &[String]) -> i32 {
    let MavenLaunch {
        jar_rloc,
        pom_rloc,
        sources_rloc,
        javadoc_rloc,
        group,
        artifact,
        version,
        api_compat,
        api_baseline,
        japicmp_rloc,
        java_rloc,
    } = *spec;
    if argv.len() > 2 {
        stderr_line(format_args!(
            "maven_deploy: this deploy target takes at most an output directory; the file repo is exactly the files pinned at analysis time"
        ));
        return 1;
    }
    if !version.is_empty()
        && let Err(error) = maven_coordinates_check(group, artifact, version)
    {
        stderr_line(format_args!("maven_deploy: {error}"));
        return 1;
    }
    let Some(run) = DeployRun::start(
        env,
        "maven_deploy",
        "the file repo is exactly the files pinned at analysis time",
        argv,
    ) else {
        return 1;
    };
    let outdir = run.outdir();
    let Some(jar) = run.resolve(jar_rloc) else {
        return 1;
    };
    let Some(pom) = run.resolve(pom_rloc) else {
        return 1;
    };
    let version_inner = match path_io::read(&pom)
        .map_err(MavenError::ReadPom)
        .and_then(|bytes| maven_pom_version(&bytes, version))
    {
        Ok(version_next) => version_next,
        Err(error) => {
            report(&error);
            return 1;
        }
    };
    let version_ref = version_inner.as_str();
    if let Err(error) = maven_coordinates_check(group, artifact, version_ref) {
        stderr_line(format_args!("maven_deploy: {error}"));
        return 1;
    }
    let mut extra: Vec<(&str, PathBuf)> = Vec::new();
    for (classifier, rloc) in [("sources", sources_rloc), ("javadoc", javadoc_rloc)] {
        if rloc.is_empty() {
            continue;
        }
        let Some(path) = run.resolve(rloc) else {
            return 1;
        };
        extra.push((classifier, path));
    }
    let mode = ApiCheckMode::parse(api_compat);
    let (Some(mode_next), Some(baseline)) = (mode, Baseline::parse(api_baseline)) else {
        stderr_line(format_args!(
            "maven_deploy: invalid api_compat '{api_compat}' or api_baseline '{api_baseline}'"
        ));
        return 1;
    };
    if mode_next != ApiCheckMode::Off {
        let tools = (run.resolve(java_rloc), run.resolve(japicmp_rloc));
        let (Some(java), Some(japicmp)) = tools else {
            return 1;
        };
        let checked = maven_api_check(
            env,
            (&java, &japicmp),
            baseline,
            (group, artifact, version_ref),
            &jar,
            MAVEN_CENTRAL_READ_URL,
        )
        .and_then(|outcome| {
            conclude("maven_deploy", mode_next, version_ref, outcome).map_err(MavenError::ApiCheck)
        });
        if let Err(error) = checked {
            report(&error);
            return 1;
        }
    }
    let classified: Vec<(&str, &Path)> = extra
        .iter()
        .map(|pair| (pair.0, pair.1.as_path()))
        .collect();
    let files = MavenFiles {
        jar: &jar,
        pom: &pom,
        classified: &classified,
    };
    if OwnerGate::requested(|key: &str| env.or_empty(key)) {
        let live = match maven_live_gate(&|key: &str| env.or_empty(key), version_ref) {
            Ok(live) => live,
            Err(error) => {
                report(&error);
                return 1;
            }
        };
        let names: Vec<&str> = classified.iter().map(|pair| pair.0).collect();
        if let Some(error) = maven_central_completeness_error(&names) {
            stderr_line(format_args!("{error}"));
            return 1;
        }
        let workdir = match tempfile_stage_dir("maven-deploy-") {
            Ok(dir) => dir,
            Err(error) => {
                stderr_line(format_args!("maven_deploy: {error}"));
                return 1;
            }
        };
        let bundle = maven_build_file_repo(
            &files,
            &workdir,
            group,
            artifact,
            version_ref,
            live.signer.as_ref(),
        )
        .and_then(|house| maven_bundle_zip(&house));
        dx_atomic_fs::discard_dir(&workdir);
        let bundle_inner = match bundle {
            Ok(bundle_next) => bundle_next,
            Err(error) => {
                stderr_line(format_args!("maven_deploy: {error}"));
                return 1;
            }
        };
        if live.unsigned {
            stdout_line(format_args!(
                "maven_deploy: unsigned staging recorded (MAVEN_ALLOW_UNSIGNED=1 with owner approval; no GPG signature attached)"
            ));
            stdout_line(format_args!(
                "maven_deploy: Central Portal validation rejects unsigned bundles"
            ));
        }
        let name = format!("{group}:{artifact}:{version_ref}");
        match http::client()
            .map_err(MavenError::HttpClient)
            .and_then(|client| {
                maven_upload_bundle(
                    &client,
                    MAVEN_PUBLISHER_URL,
                    &http::bearer_basic(&live.username, &live.password),
                    &name,
                    &bundle_inner,
                )
            }) {
            Ok(id) => {
                stdout_line(format_args!(
                    "maven_deploy: uploaded {name} to {MAVEN_PUBLISHER_URL} as deployment {id}"
                ));
                stdout_line(format_args!(
                    "maven_deploy: not published yet; validate and publish the deployment in the Central Portal"
                ));
                stdout_line(format_args!(
                    "  https://central.sonatype.com/publishing/deployments"
                ));
                return 0;
            }
            Err(error) => {
                report(&error);
                return 1;
            }
        }
    }
    let key = env.or_empty("MAVEN_GPG_KEY");
    let signer = if key.is_empty() {
        None
    } else {
        match MavenSigner::from_armored(&key, &env.or_empty("MAVEN_GPG_PASSPHRASE")) {
            Ok(signer) => Some(signer),
            Err(error) => {
                report(&error);
                return 1;
            }
        }
    };
    match maven_build_file_repo(
        &files,
        outdir,
        group,
        artifact,
        version_ref,
        signer.as_ref(),
    ) {
        Ok(house) => {
            let build_mode = deploy_build_mode(env);
            stdout_line(format_args!(
                "maven_deploy: staged {group}:{artifact}:{version_ref} (build_mode: {build_mode})"
            ));
            stdout_line(format_args!("  repo: {}", house.display()));
            stdout_line(format_args!("  url: file://{}", house.display()));
            stdout_line(format_args!(
                "  signed: {}",
                if signer.is_some() { "yes" } else { "no" }
            ));
            for known in MAVEN_CENTRAL_CLASSIFIERS {
                let present = classified.iter().any(|pair| pair.0 == known);
                stdout_line(format_args!(
                    "  {known}: {}",
                    if present { "yes" } else { "no" }
                ));
            }
            0
        }
        Err(error) => {
            stderr_line(format_args!("maven_deploy: {error}"));
            1
        }
    }
}
