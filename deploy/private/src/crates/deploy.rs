use super::CRATES_GATE;
use super::api_check::crates_api_report;
use super::cargo::{Cargo, cargo_toolchain_env, crates_package_check, crates_publish_staged};
use super::error::CratesError;
use super::manifest::crates_version;
use super::vendor::{crates_build_vendor, crates_package_paths};
use crate::Env;
use crate::api_compat::{ApiCheckMode, Baseline};
use crate::run::{DeployRun, OwnerGate, deploy_build_mode, placeholder_refusal};
use crate::stage::tempfile_stage_dir;
use std::io;
use std::io::Write as _;

#[derive(Debug)]
#[non_exhaustive]
pub(crate) struct CratesApiCheck<'src> {
    pub api_baseline: &'src str,
    pub api_compat: &'src str,
    pub cargo_rloc: &'src str,
    pub crate_dir: &'src str,
    pub rustc_rloc: &'src str,
    pub rustdoc_rloc: &'src str,
    pub semver_checks_rloc: &'src str,
}

#[cfg(test)]
pub(crate) fn crates_main(
    env: &Env,
    crate_rlocs: &[String],
    crate_name: &str,
    version: &str,
    argv: &[String],
) -> i32 {
    crates_main_checked(
        env,
        crate_rlocs,
        crate_name,
        version,
        &CratesApiCheck {
            api_compat: "off",
            api_baseline: "registry",
            semver_checks_rloc: "",
            crate_dir: "",
            cargo_rloc: "",
            rustc_rloc: "",
            rustdoc_rloc: "",
        },
        argv,
    )
}

pub(crate) fn crates_main_checked(
    env: &Env,
    crate_rlocs: &[String],
    crate_name: &str,
    version: &str,
    api: &CratesApiCheck<'_>,
    argv: &[String],
) -> i32 {
    let CratesApiCheck {
        api_compat,
        api_baseline,
        semver_checks_rloc,
        crate_dir,
        cargo_rloc,
        rustc_rloc,
        rustdoc_rloc,
    } = *api;
    let Some(run) = DeployRun::start(
        env,
        "crates_deploy",
        "the vendor tree is exactly the files pinned at analysis time",
        argv,
    ) else {
        return 1;
    };
    let outdir = run.outdir();
    let mut files = Vec::new();
    for rloc in crate_rlocs.iter().filter(|item| !item.is_empty()) {
        let Some(path) = run.resolve(rloc) else {
            return 1;
        };
        files.push(path);
    }
    let version_inner = match crates_version(&files, crate_name, version) {
        Ok(version_next) => version_next,
        Err(error) => {
            drop(writeln!(io::stderr(), "{error}"));
            return 1;
        }
    };
    let version_ref = version_inner.as_str();
    let (Some(mode), Some(baseline)) = (
        ApiCheckMode::parse(api_compat),
        Baseline::parse(api_baseline),
    ) else {
        drop(writeln!(
            io::stderr(),
            "crates_deploy: invalid api_compat '{api_compat}' or api_baseline '{api_baseline}'"
        ));
        return 1;
    };
    let semver_checks = if semver_checks_rloc.is_empty() {
        None
    } else {
        run.resolve(semver_checks_rloc)
    };
    let toolchain = if [cargo_rloc, rustc_rloc, rustdoc_rloc]
        .iter()
        .all(|rloc| rloc.is_empty())
    {
        None
    } else {
        let Some(found) = cargo_toolchain_env(&run, cargo_rloc, rustc_rloc, rustdoc_rloc) else {
            return 1;
        };
        Some(found)
    };
    let cargo_env: &[(String, String)] = toolchain.as_ref().map_or(&[], |env_row| {
        let (_, ref tool_env) = *env_row;
        tool_env.as_slice()
    });
    let live = OwnerGate::requested(|key: &str| env.or_empty(key));
    let checked = crates_package_paths(&files)
        .map_err(CratesError::Paths)
        .and_then(|mapped| {
            crates_api_report(
                env,
                semver_checks.as_deref(),
                cargo_env,
                &mapped,
                (crate_name, version_ref),
                (mode, baseline),
                crate_dir,
            )?;
            if live {
                return Ok(());
            }
            if let Some((ref cargo, ref tool_env)) = toolchain {
                crates_package_check(
                    &Cargo {
                        env,
                        program: cargo,
                        toolchain: tool_env,
                    },
                    &mapped,
                )
            } else {
                drop(writeln!(
                    io::stdout(),
                    "crates_deploy: no pinned cargo toolchain; skipped cargo package --list check"
                ));
                Ok(())
            }
        });
    if let Err(message) = checked {
        drop(writeln!(io::stderr(), "{message}"));
        return 1;
    }
    if live {
        if env.var("CRATES_ALLOW_DIRTY").unwrap_or_default() == "1" {
            drop(writeln!(
                io::stderr(),
                "crates_deploy: --allow-dirty rejected by default; publish from a clean tree instead"
            ));
            return 1;
        }
        if let Some(error) = placeholder_refusal("crates_deploy", version_ref) {
            drop(writeln!(io::stderr(), "{error}"));
            return 1;
        }
        let secrets = match CRATES_GATE.authorize(|key: &str| env.or_empty(key)) {
            Ok(secrets) => secrets,
            Err(error) => {
                drop(writeln!(io::stderr(), "{error}"));
                return 1;
            }
        };
        let Some((ref cargo, ref cargo_env_next)) = toolchain else {
            drop(writeln!(
                io::stderr(),
                "crates_deploy: the deploy config pins no cargo toolchain"
            ));
            return 1;
        };
        let staging = match tempfile_stage_dir("crates-publish-") {
            Ok(dir) => dir,
            Err(error) => {
                drop(writeln!(io::stderr(), "crates_deploy: {error}"));
                return 1;
            }
        };
        let published = crates_publish_staged(
            &Cargo {
                env,
                program: cargo,
                toolchain: cargo_env_next,
            },
            &files,
            &staging,
            crate_name,
            version_ref,
            secrets.get("CRATES_API_TOKEN"),
        );
        dx_atomic_fs::discard_dir(&staging);
        match published {
            Ok(()) => {
                drop(writeln!(
                    io::stdout(),
                    "crates_deploy: published {crate_name} {version_ref}"
                ));
                return 0;
            }
            Err(message) => {
                drop(writeln!(io::stderr(), "{message}"));
                return 1;
            }
        }
    }
    match crates_build_vendor(&files, outdir, crate_name, version_ref) {
        Ok(house) => {
            let build_mode = deploy_build_mode(env);
            drop(writeln!(
                io::stdout(),
                "crates_deploy: staged {crate_name} {version_ref} (build_mode: {build_mode})"
            ));
            drop(writeln!(
                io::stdout(),
                "  vendor: {}",
                house.join("vendor").join(crate_name).display()
            ));
            drop(writeln!(
                io::stdout(),
                "  registry: {}",
                house
                    .join("registry")
                    .join(crate_name)
                    .join(version_ref)
                    .display()
            ));
            0
        }
        Err(error) => {
            drop(writeln!(io::stderr(), "crates_deploy: {error}"));
            1
        }
    }
}
