use crate::Env;
use crate::run::{
    OwnerGate, PUBLISH_CHILD_ENV_KEEP, deploy_build_mode, placeholder_refusal, scrubbed_command,
};
use crate::stage::{copy_verified, package_relative_paths, stage_mapped};
use crate::staged::{Staged, StagedError, StagedSpec, built_version, run_step, staged_publish};
use dx_atomic_fs::path_io;
use std::path::Path;

const TOOL: &str = "powershell_gallery_deploy";

const KEY: &str = "PSGALLERY_API_KEY";

pub(crate) const PSGALLERY_GATE: OwnerGate = OwnerGate {
    tool: TOOL,
    action: "publish",
    credentials: &[KEY],
    approved: "PSGALLERY_PUBLISH_APPROVED",
};

const PACK_SCRIPT: &str = "$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
$name = 'dx-' + [guid]::NewGuid().ToString('N')
Register-PSResourceRepository -Name $name -Uri $env:DX_PSGALLERY_FEED -Trusted
try {
    Publish-PSResource -Path $env:DX_PSGALLERY_MODULE -Repository $name -ApiKey 'dry-run' -SkipDependenciesCheck
} finally {
    Unregister-PSResourceRepository -Name $name
}
";

const PUSH_SCRIPT: &str = "$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
Publish-PSResource -Path $env:DX_PSGALLERY_MODULE -Repository PSGallery -ApiKey $env:PSGALLERY_API_KEY
";

fn fail(source: &dyn core::fmt::Display) -> StagedError {
    StagedError::tool(TOOL, source)
}

fn pwsh(
    env: &Env,
    staged: &Staged,
    module_dir: &Path,
    script: &str,
    step: &'static str,
    key: &str,
) -> Result<(), StagedError> {
    let file = staged.staging.join("publish.ps1");
    path_io::write_scratch(&file, script.as_bytes()).map_err(|error| fail(&error))?;
    let home = staged.staging.join("home");
    path_io::create_dir_all(&home.join("Library/Application Support"))
        .map_err(|error| fail(&error))?;
    let text = |path: &Path| path.to_string_lossy().into_owned();
    let home_text = text(&home);
    let module = text(module_dir);
    let feed = text(&staged.staging.join("feed"));
    let mut extra = vec![
        ("HOME", home_text.as_str()),
        ("CFFIXED_USER_HOME", home_text.as_str()),
        ("USERPROFILE", home_text.as_str()),
        ("APPDATA", home_text.as_str()),
        ("LOCALAPPDATA", home_text.as_str()),
        ("DOTNET_SYSTEM_GLOBALIZATION_INVARIANT", "1"),
        ("POWERSHELL_TELEMETRY_OPTOUT", "1"),
        ("POWERSHELL_UPDATECHECK", "Off"),
        ("DX_PSGALLERY_MODULE", module.as_str()),
        ("DX_PSGALLERY_FEED", feed.as_str()),
    ];
    if !key.is_empty() {
        extra.push((KEY, key));
    }
    let mut command = scrubbed_command(env, &staged.program, &[PUBLISH_CHILD_ENV_KEEP], &extra);
    let _: &mut std::process::Command = command
        .current_dir(&staged.staging)
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            "-File",
        ])
        .arg(&file);
    run_step(&mut command, TOOL, step, key).map(drop)
}

fn publish(
    env: &Env,
    staged: &Staged,
    module_name: &str,
    version: &str,
) -> Result<String, StagedError> {
    let module_dir = staged.staging.join("module").join(module_name);
    let feed = staged.staging.join("feed");
    path_io::create_dir_all(&feed).map_err(|error| fail(&error))?;
    let manifest = format!("{module_name}.psd1");
    let mapped =
        package_relative_paths(&staged.files, &manifest, TOOL).map_err(|error| fail(&error))?;
    stage_mapped(&mapped, &module_dir).map_err(|error| fail(&error))?;
    pwsh(env, staged, &module_dir, PACK_SCRIPT, "pack", "")?;
    let (package, built) = built_version(
        TOOL,
        &feed,
        (&format!("{module_name}."), ".nupkg"),
        &manifest,
        version,
    )?;
    let Some(ref secrets) = staged.secrets else {
        let dest = staged
            .run
            .outdir()
            .join(format!("{module_name}.{built}.nupkg"));
        drop(copy_verified(&package, &dest).map_err(|error| fail(&error))?);
        return Ok(format!(
            "{TOOL}: staged {module_name} {built} (build_mode: {})\n  package: {}",
            deploy_build_mode(env),
            dest.display()
        ));
    };
    if let Some(refusal) = placeholder_refusal(TOOL, &built) {
        return Err(StagedError::Refused(refusal));
    }
    pwsh(
        env,
        staged,
        &module_dir,
        PUSH_SCRIPT,
        "publish",
        secrets.get(KEY),
    )?;
    Ok(format!("{TOOL}: published {module_name} {built}"))
}

pub(crate) fn powershell_gallery_main(
    env: &Env,
    module_rlocs: &[String],
    module_name: &str,
    version: &str,
    pwsh_rloc: &str,
    argv: &[String],
) -> i32 {
    staged_publish(
        env,
        &StagedSpec {
            gate: &PSGALLERY_GATE,
            pinned: "the package is exactly the files pinned at analysis time",
            rlocs: module_rlocs,
            program_rloc: pwsh_rloc,
            stage_prefix: "powershell-gallery-",
        },
        argv,
        |staged| publish(env, staged, module_name, version),
    )
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::test_support::*;
    use std::fs;

    const APPROVED: &[(&str, &str)] = &[
        ("PSGALLERY_API_KEY", "s3cret"),
        ("PSGALLERY_PUBLISH_APPROVED", "1"),
    ];

    fn run_main(dir: &Path, version: &str, env: &Env, failing: &str) -> (i32, Vec<String>) {
        let runfiles = dir.join("runfiles");
        drop(dx_testing::write_at(&runfiles, "Demo.psd1", "@{}\n"));
        drop(dx_testing::write_at(&runfiles, "Demo.psm1", "x\n"));
        let pwsh = runfiles.join("pwsh/pwsh");
        drop(dx_testing::write_at(&runfiles, "pwsh/pwsh", ""));
        logging_script(
            &pwsh,
            &format!(
                "if grep -q PSGallery publish.ps1; then step=publish; else step=pack; fi\n\
                 echo \"$step\" >> \"$0.steps\"\n\
                 if [ $step = pack ]; then cp \"$DX_PSGALLERY_MODULE/Demo.psm1\" feed/Demo.{version}.nupkg; fi\n\
                 echo \"$step with $PSGALLERY_API_KEY\"\n\
                 [ $step != '{failing}' ]"
            ),
        );
        let code = powershell_gallery_main(
            env,
            &["Demo.psd1".to_owned(), "Demo.psm1".to_owned()],
            "Demo",
            "",
            "pwsh/pwsh",
            &["prog".to_owned(), dx_testing::path_text(&dir.join("out"))],
        );
        let steps =
            dx_testing::read_if_present(&runfiles.join("pwsh/pwsh.steps")).unwrap_or_default();
        (code, steps.lines().map(str::to_owned).collect())
    }

    #[test]
    fn live_run_publishes_only_when_every_gate_passes() {
        for (case, version, vars, failing, want, want_steps) in [
            ("approved", "1.2.3", APPROVED, "", 0i32, "pack publish"),
            (
                "publish fails",
                "1.2.3",
                APPROVED,
                "publish",
                1,
                "pack publish",
            ),
            ("pack fails", "1.2.3", APPROVED, "pack", 1, "pack"),
            ("placeholder", "0.0.0", APPROVED, "", 1, "pack"),
            ("no approval", "1.2.3", &APPROVED[..1], "", 1, ""),
            ("no key", "1.2.3", &APPROVED[1..], "", 1, ""),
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
        }
    }

    #[test]
    fn dry_run_stages_the_package_and_publishes_nothing() {
        let scratch = scratch_dir();
        let dir = scratch.path();
        let env = launch_env(&dir.join("runfiles"), dir, APPROVED);
        let (code, steps) = run_main(dir, "1.2.3", &env, "");
        assert_eq!((code, steps.join(" ")), (0i32, "pack".to_owned()));
        assert_eq!(
            fs::read(dir.join("out/Demo.1.2.3.nupkg")).expect("staged"),
            b"x\n"
        );
    }
}
