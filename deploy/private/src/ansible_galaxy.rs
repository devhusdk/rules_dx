use crate::Env;
use crate::run::{
    OwnerGate, PUBLISH_CHILD_ENV_KEEP, deploy_build_mode, placeholder_refusal, runfiles_command,
};
use crate::stage::{copy_verified, package_relative_paths, stage_mapped};
use crate::staged::{Staged, StagedError, StagedSpec, built_version, run_step, staged_publish};
use dx_atomic_fs::path_io;
use std::path::Path;

const TOOL: &str = "ansible_galaxy_deploy";

const TOKEN: &str = "ANSIBLE_GALAXY_TOKEN";

pub(crate) const ANSIBLE_GALAXY_GATE: OwnerGate = OwnerGate {
    tool: TOOL,
    action: "publish",
    credentials: &[TOKEN],
    approved: "ANSIBLE_GALAXY_PUBLISH_APPROVED",
};

pub(crate) struct AnsibleGalaxySpec<'spec> {
    pub(crate) collection_rlocs: &'spec [String],
    pub(crate) collection_name: &'spec str,
    pub(crate) version: &'spec str,
    pub(crate) server_url: &'spec str,
    pub(crate) galaxy_rloc: &'spec str,
}

fn fail(source: &dyn core::fmt::Display) -> StagedError {
    StagedError::tool(TOOL, source)
}

fn galaxy(
    env: &Env,
    staged: &Staged,
    args: &[&str],
    step: &'static str,
    server: Option<(&str, &str)>,
) -> Result<(), StagedError> {
    let home = staged.staging.join("home");
    let config = home.join("ansible.cfg");
    path_io::create_dir_all(&home).map_err(|error| fail(&error))?;
    path_io::write_scratch(&config, b"").map_err(|error| fail(&error))?;
    let text = |path: &Path| path.to_string_lossy().into_owned();
    let home_text = text(&home);
    let ansible_home = text(&home.join("ansible"));
    let local_temp = text(&home.join("tmp"));
    let config_text = text(&config);
    let mut extra = vec![
        ("HOME", home_text.as_str()),
        ("USERPROFILE", home_text.as_str()),
        ("ANSIBLE_HOME", ansible_home.as_str()),
        ("ANSIBLE_LOCAL_TEMP", local_temp.as_str()),
        ("ANSIBLE_CONFIG", config_text.as_str()),
    ];
    let mut token = "";
    if let Some((url, secret)) = server {
        token = secret;
        extra.push(("ANSIBLE_GALAXY_SERVER_LIST", "dx"));
        extra.push(("ANSIBLE_GALAXY_SERVER_DX_URL", url));
        extra.push(("ANSIBLE_GALAXY_SERVER_DX_TOKEN", secret));
    }
    let mut command = runfiles_command(env, &staged.program, &[PUBLISH_CHILD_ENV_KEEP], &extra);
    let _: &mut std::process::Command = command
        .current_dir(&staged.staging)
        .args(["--ansible-shim", "ansible-galaxy", "collection"])
        .args(args);
    run_step(&mut command, TOOL, step, token).map(drop)
}

fn publish(
    env: &Env,
    staged: &Staged,
    spec: &AnsibleGalaxySpec<'_>,
) -> Result<String, StagedError> {
    let collection_name = spec.collection_name;
    let source = staged.staging.join("collection");
    let built_dir = staged.staging.join("built");
    let mapped =
        package_relative_paths(&staged.files, "galaxy.yml", TOOL).map_err(|error| fail(&error))?;
    stage_mapped(&mapped, &source).map_err(|error| fail(&error))?;
    path_io::create_dir_all(&built_dir).map_err(|error| fail(&error))?;
    galaxy(
        env,
        staged,
        &[
            "build",
            &source.to_string_lossy(),
            "--output-path",
            &built_dir.to_string_lossy(),
        ],
        "collection build",
        None,
    )?;
    let (package, built) = built_version(
        TOOL,
        &built_dir,
        (
            &format!("{}-", collection_name.replace('.', "-")),
            ".tar.gz",
        ),
        "galaxy.yml",
        spec.version,
    )?;
    let Some(ref secrets) = staged.secrets else {
        let dest = staged.run.outdir().join(format!(
            "{}-{built}.tar.gz",
            collection_name.replace('.', "-")
        ));
        drop(copy_verified(&package, &dest).map_err(|error| fail(&error))?);
        return Ok(format!(
            "{TOOL}: staged {collection_name} {built} (build_mode: {})\n  collection: {}",
            deploy_build_mode(env),
            dest.display()
        ));
    };
    if let Some(refusal) = placeholder_refusal(TOOL, &built) {
        return Err(StagedError::Refused(refusal));
    }
    galaxy(
        env,
        staged,
        &["publish", &package.to_string_lossy(), "--server", "dx"],
        "collection publish",
        Some((spec.server_url, secrets.get(TOKEN))),
    )?;
    Ok(format!("{TOOL}: published {collection_name} {built}"))
}

pub(crate) fn ansible_galaxy_main(env: &Env, spec: &AnsibleGalaxySpec<'_>, argv: &[String]) -> i32 {
    staged_publish(
        env,
        &StagedSpec {
            gate: &ANSIBLE_GALAXY_GATE,
            pinned: "the collection is exactly the files pinned at analysis time",
            rlocs: spec.collection_rlocs,
            program_rloc: spec.galaxy_rloc,
            stage_prefix: "ansible-galaxy-",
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
        ("ANSIBLE_GALAXY_TOKEN", "s3cret"),
        ("ANSIBLE_GALAXY_PUBLISH_APPROVED", "1"),
    ];

    fn run_main(dir: &Path, version: &str, env: &Env, failing: &str) -> (i32, Vec<String>) {
        let runfiles = dir.join("runfiles");
        drop(dx_testing::write_at(
            &runfiles,
            "galaxy.yml",
            "name: demo\n",
        ));
        let tool = runfiles.join("galaxy/ansible");
        drop(dx_testing::write_at(&runfiles, "galaxy/ansible", ""));
        logging_script(
            &tool,
            &format!(
                "echo \"$4\" >> \"$0.steps\"\n\
                 if [ $4 = build ]; then cp \"$5/galaxy.yml\" \"$7/dx-demo-{version}.tar.gz\"; \
                 else echo \"$ANSIBLE_GALAXY_SERVER_DX_URL $ANSIBLE_GALAXY_SERVER_DX_TOKEN\" > \"$0.server\"; fi\n\
                 [ $4 != '{failing}' ]"
            ),
        );
        let code = ansible_galaxy_main(
            env,
            &AnsibleGalaxySpec {
                collection_rlocs: &["galaxy.yml".to_owned()],
                collection_name: "dx.demo",
                version: "",
                server_url: "https://galaxy.example/",
                galaxy_rloc: "galaxy/ansible",
            },
            &["prog".to_owned(), dx_testing::path_text(&dir.join("out"))],
        );
        let steps =
            dx_testing::read_if_present(&runfiles.join("galaxy/ansible.steps")).unwrap_or_default();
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
            ("placeholder", "0.0.0", APPROVED, "", 1, "build"),
            ("no approval", "1.2.3", &APPROVED[..1], "", 1, ""),
            ("no token", "1.2.3", &APPROVED[1..], "", 1, ""),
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
                    fs::read_to_string(dir.join("runfiles/galaxy/ansible.server")).expect("server"),
                    "https://galaxy.example/ s3cret\n",
                    "{case}"
                );
            }
        }
    }

    #[test]
    fn dry_run_stages_the_collection_and_publishes_nothing() {
        let scratch = scratch_dir();
        let dir = scratch.path();
        let env = launch_env(&dir.join("runfiles"), dir, APPROVED);
        let (code, steps) = run_main(dir, "1.2.3", &env, "");
        assert_eq!((code, steps.join(" ")), (0i32, "build".to_owned()));
        assert_eq!(
            fs::read(dir.join("out/dx-demo-1.2.3.tar.gz")).expect("staged"),
            b"name: demo\n"
        );
    }
}
