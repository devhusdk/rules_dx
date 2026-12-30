use crate::Env;
use crate::run::{
    OwnerGate, PUBLISH_CHILD_ENV_KEEP, deploy_build_mode, placeholder_refusal, scrubbed_command,
};
use crate::stage::copy_verified;
use crate::staged::{Staged, StagedError, StagedSpec, run_step, staged_publish};
use dx_atomic_fs::path_io;
use std::path::{Path, PathBuf};

const TOOL: &str = "bicep_registry_deploy";

const SECRET: &str = "AZURE_CLIENT_SECRET";

pub(crate) const BICEP_REGISTRY_GATE: OwnerGate = OwnerGate {
    tool: TOOL,
    action: "publish",
    credentials: &["AZURE_TENANT_ID", "AZURE_CLIENT_ID", SECRET],
    approved: "BICEP_REGISTRY_PUBLISH_APPROVED",
};

const TRUSTED_REGISTRIES: &[&str] = &["BICEP_TRUSTED_REGISTRIES"];

const PUBLISH_CONFIG: &str = r#"{"cloud":{"credentialPrecedence":["Environment"]}}"#;

pub(crate) struct BicepRegistrySpec<'spec> {
    pub(crate) file_rlocs: &'spec [String],
    pub(crate) module_rloc: &'spec str,
    pub(crate) registry: &'spec str,
    pub(crate) repository: &'spec str,
    pub(crate) version: &'spec str,
    pub(crate) bicep_rloc: &'spec str,
}

fn fail(source: &dyn core::fmt::Display) -> StagedError {
    StagedError::tool(TOOL, source)
}

fn staged_path(staging: &Path, rloc: &str) -> PathBuf {
    match rloc.split_once("/home/.bicep/") {
        Some((_, cached)) => staging.join("home/.bicep").join(cached),
        None => staging.join("src").join(rloc),
    }
}

fn bicep(
    env: &Env,
    staged: &Staged,
    args: &[&str],
    step: &'static str,
    credentials: &[(&str, &str)],
) -> Result<(), StagedError> {
    let home = staged.staging.join("home");
    path_io::create_dir_all(&home).map_err(|error| fail(&error))?;
    let text = |path: &Path| path.to_string_lossy().into_owned();
    let home_text = text(&home);
    let bundle = text(&home.join("bundle"));
    let mut extra = vec![
        ("HOME", home_text.as_str()),
        ("USERPROFILE", home_text.as_str()),
        ("DOTNET_BUNDLE_EXTRACT_BASE_DIR", bundle.as_str()),
        ("DOTNET_CLI_TELEMETRY_OPTOUT", "1"),
        ("DOTNET_NOLOGO", "1"),
        ("DOTNET_SYSTEM_GLOBALIZATION_INVARIANT", "1"),
    ];
    extra.extend_from_slice(credentials);
    let mut command = scrubbed_command(
        env,
        &staged.program,
        &[PUBLISH_CHILD_ENV_KEEP, TRUSTED_REGISTRIES],
        &extra,
    );
    let _: &mut std::process::Command = command.current_dir(&staged.staging).args(args);
    let secret = credentials
        .iter()
        .find(|pair| pair.0 == SECRET)
        .map_or("", |pair| pair.1);
    run_step(&mut command, TOOL, step, secret).map(drop)
}

fn publish(
    env: &Env,
    staged: &Staged,
    spec: &BicepRegistrySpec<'_>,
) -> Result<String, StagedError> {
    let BicepRegistrySpec {
        registry,
        repository,
        version,
        ..
    } = *spec;
    if staged.secrets.is_some()
        && let Some(refusal) = placeholder_refusal(TOOL, version)
    {
        return Err(StagedError::Refused(refusal));
    }
    for (rloc, file) in spec.file_rlocs.iter().zip(&staged.files) {
        drop(
            copy_verified(&file.file, &staged_path(&staged.staging, rloc))
                .map_err(|error| fail(&error))?,
        );
    }
    path_io::write_scratch(
        &staged.staging.join("bicepconfig.json"),
        PUBLISH_CONFIG.as_bytes(),
    )
    .map_err(|error| fail(&error))?;
    let module = staged_path(&staged.staging, spec.module_rloc);
    let module_text = module.to_string_lossy().into_owned();
    let leaf = repository.rsplit('/').next().unwrap_or(repository);
    let compiled = staged.staging.join(format!("{leaf}-{version}.json"));
    bicep(
        env,
        staged,
        &[
            "build",
            &module_text,
            "--outfile",
            &compiled.to_string_lossy(),
            "--no-restore",
        ],
        "bicep build",
        &[],
    )?;
    let target = format!("br:{registry}/{repository}:{version}");
    let Some(ref secrets) = staged.secrets else {
        let dest = staged.run.outdir().join(format!("{leaf}-{version}.json"));
        drop(copy_verified(&compiled, &dest).map_err(|error| fail(&error))?);
        return Ok(format!(
            "{TOOL}: staged {target} (build_mode: {})\n  template: {}",
            deploy_build_mode(env),
            dest.display()
        ));
    };
    let credentials: Vec<(&str, &str)> = BICEP_REGISTRY_GATE
        .credentials
        .iter()
        .map(|key| (*key, secrets.get(key)))
        .collect();
    bicep(
        env,
        staged,
        &["publish", &module_text, "--target", &target, "--no-restore"],
        "bicep publish",
        &credentials,
    )?;
    Ok(format!("{TOOL}: published {target}"))
}

pub(crate) fn bicep_registry_main(env: &Env, spec: &BicepRegistrySpec<'_>, argv: &[String]) -> i32 {
    staged_publish(
        env,
        &StagedSpec {
            gate: &BICEP_REGISTRY_GATE,
            pinned: "the module is exactly the files pinned at analysis time",
            rlocs: spec.file_rlocs,
            program_rloc: spec.bicep_rloc,
            stage_prefix: "bicep-registry-",
        },
        argv,
        |staged| publish(env, staged, spec),
    )
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::test_support::*;
    use std::fs;

    const APPROVED: &[(&str, &str)] = &[
        ("BICEP_REGISTRY_PUBLISH_APPROVED", "1"),
        ("AZURE_TENANT_ID", "tenant"),
        ("AZURE_CLIENT_ID", "client"),
        ("AZURE_CLIENT_SECRET", "s3cret"),
    ];

    fn run_main(dir: &Path, version: &str, env: &Env, failing: &str) -> (i32, Vec<String>) {
        let runfiles = dir.join("runfiles");
        let files = [
            "_main/pkg/app.bicep",
            "_main/pkg/lib.bicep",
            "hub/avm/home/.bicep/br/r/m/main.json",
        ];
        for file in files {
            drop(dx_testing::write_at(&runfiles, file, "x\n"));
        }
        let tool = runfiles.join("bicep/bicep");
        drop(dx_testing::write_at(&runfiles, "bicep/bicep", ""));
        logging_script(
            &tool,
            &format!(
                "test -f \"$HOME/.bicep/br/r/m/main.json\" || exit 1\n\
                 test -f src/_main/pkg/lib.bicep || exit 1\n\
                 echo \"$1\" >> \"$0.steps\"\n\
                 if [ $1 = build ]; then cp \"$2\" \"$4\"; else echo \"$4 $AZURE_CLIENT_SECRET\" > \"$0.target\"; fi\n\
                 [ $1 != '{failing}' ]"
            ),
        );
        let code = bicep_registry_main(
            env,
            &BicepRegistrySpec {
                file_rlocs: &files.map(str::to_owned),
                module_rloc: files[0],
                registry: "dx.azurecr.io",
                repository: "bicep/app",
                version,
                bicep_rloc: "bicep/bicep",
            },
            &["prog".to_owned(), dx_testing::path_text(&dir.join("out"))],
        );
        let steps =
            dx_testing::read_if_present(&runfiles.join("bicep/bicep.steps")).unwrap_or_default();
        (code, steps.lines().map(str::to_owned).collect())
    }

    #[test]
    fn live_run_publishes_only_when_every_gate_passes() {
        for (case, version, vars, failing, want, want_steps) in [
            ("approved", "1.2.3", APPROVED, "", 0i32, "build publish"),
            (
                "publish fails",
                "1.2.3",
                APPROVED,
                "publish",
                1,
                "build publish",
            ),
            ("build fails", "1.2.3", APPROVED, "build", 1, "build"),
            ("placeholder", "0.0.0", APPROVED, "", 1, ""),
            ("no approval", "1.2.3", &APPROVED[1..], "", 1, ""),
            ("no secret", "1.2.3", &APPROVED[..3], "", 1, ""),
        ] {
            let scratch = scratch_dir();
            let dir = scratch.path();
            let env = live_env(&dir.join("runfiles"), dir, vars);
            let (code, steps) = run_main(dir, version, &env, failing);
            assert_eq!(
                (code, steps.join(" ")),
                (want, want_steps.to_owned()),
                "{case}"
            );
            if want_steps.ends_with("publish") {
                assert_eq!(
                    fs::read_to_string(dir.join("runfiles/bicep/bicep.target")).expect("target"),
                    "br:dx.azurecr.io/bicep/app:1.2.3 s3cret\n",
                    "{case}"
                );
            }
        }
    }

    #[test]
    fn dry_run_stages_the_template_and_publishes_nothing() {
        let scratch = scratch_dir();
        let dir = scratch.path();
        let env = launch_env(&dir.join("runfiles"), dir, APPROVED);
        let (code, steps) = run_main(dir, "1.2.3", &env, "");
        assert_eq!((code, steps.join(" ")), (0i32, "build".to_owned()));
        assert_eq!(
            fs::read(dir.join("out/app-1.2.3.json")).expect("staged"),
            b"x\n"
        );
    }
}
