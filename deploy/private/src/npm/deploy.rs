use super::api_check::npm_api_check;
use super::error::{NpmApiCheck, NpmApiSettings, NpmError};
use super::pack::{npm_check_staged, npm_find_pack_inputs, npm_pack_version, npm_verify_pack};
use super::policy::{npm_provenance_unavailable, npm_publish_args, npm_registry_host};
use super::publish::{NPM_GATE, npm_run_publish};
use crate::Env;
use crate::api_compat::{ApiCheckError, ApiCheckMode, Baseline, Outcome, conclude};
use crate::archive::basename;
use crate::config::{stderr_line, stdout_line};
use crate::http;
use crate::run::{DeployRun, OwnerGate, deploy_build_mode};
use dx_atomic_fs::path_io;

#[cfg(test)]
pub(crate) fn npm_deploy_main(
    env: &Env,
    argv: &[String],
    feed_rloc: &str,
    tarball_rloc: &str,
) -> i32 {
    let off = NpmApiSettings {
        api_compat: "off",
        api_baseline: "registry",
        api_extractor_rloc: "",
        node_rloc: "",
        npm_cli_rloc: "",
    };
    npm_deploy_main_checked(env, argv, feed_rloc, tarball_rloc, &off)
}

pub(crate) fn npm_deploy_main_checked(
    env: &Env,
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
    if env.var_os("NPM_PUBLISH_DRY_RUN").is_some() {
        stderr_line(format_args!(
            "npm_deploy: NPM_PUBLISH_DRY_RUN is not supported; publish with dx deploy --apply"
        ));
        return 1;
    }
    let Some(run) = DeployRun::start(
        env,
        "npm_deploy",
        "the package is exactly the files pinned at analysis time",
        argv,
    ) else {
        return 1;
    };
    let outdir = run.outdir();
    let (feed_path, tgz_path) = match npm_find_pack_inputs(env, feed_rloc, tarball_rloc) {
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
                .and_then(|client| npm_api_check(env, &client, &tgz_path, &name, &check))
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
    if let Err(error) = path_io::create_dir_all(&feed_dir) {
        stderr_line(format_args!("npm_deploy: {error}"));
        return 1;
    }
    for (src, base) in [(&tgz_path, &tgz_base), (&feed_path, &feed_base)] {
        for dir in [outdir, feed_dir.as_path()] {
            if let Err(error) = dx_atomic_fs::copy_scratch(src, &dir.join(base)) {
                stderr_line(format_args!(
                    "npm_deploy: cannot copy {} into {}: {error}",
                    src.display(),
                    dir.display()
                ));
                return 1;
            }
        }
    }
    let build_mode = deploy_build_mode(env);
    stdout_line(format_args!(
        "npm_deploy: staged {name} (tag {tag}, access {access}, build_mode: {build_mode})"
    ));
    stdout_line(format_args!("  registry: {registry}"));
    stdout_line(format_args!("  provenance: {provenance}"));
    stdout_line(format_args!(
        "  tarball: {}",
        outdir.join(&tgz_base).display()
    ));
    stdout_line(format_args!("  feed: {}", feed_dir.display()));
    if OwnerGate::requested(|key: &str| env.or_empty(key)) {
        let version = match npm_pack_version(&tgz_path) {
            Ok(version) => version,
            Err(error) => {
                stderr_line(format_args!("{error}"));
                return 1;
            }
        };
        let Some(secrets) = NPM_GATE.live_secrets(|key: &str| env.or_empty(key), Some(&version))
        else {
            return 1;
        };
        if let Some(error) = npm_provenance_unavailable(env, &provenance) {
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
            env,
            &node,
            &npm_cli,
            host,
            secrets.get("NPM_API_TOKEN"),
            &npm_publish_args(&staged_tgz, &tag, &access, &registry, &provenance),
        );
    }
    0i32
}
