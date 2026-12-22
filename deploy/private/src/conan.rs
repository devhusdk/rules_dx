use crate::Env;
use crate::config::{stderr_line, stdout_line};
use crate::run::{
    DeployRun, OwnerGate, PUBLISH_CHILD_ENV_KEEP, Refusal, deploy_build_mode, exit_text,
    placeholder_refusal, print_redacted, resolve_version, run_publish, scrubbed_command,
};
use crate::stage::{
    StageError, copy_verified, package_relative_paths, stage_mapped, tempfile_stage_dir,
};
use core::error::Error;
use core::fmt;
use dx_atomic_fs::path_io::{self, PathIoError};
use dx_process_core::capture::RunError;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;

pub(crate) const CONAN_GATE: OwnerGate = OwnerGate {
    tool: "conan_deploy",
    action: "upload",
    credentials: &["CONAN_LOGIN_USERNAME", "CONAN_PASSWORD"],
    approved: "CONAN_PUBLISH_APPROVED",
};

#[derive(Debug)]
pub(crate) enum ConanError {
    ConanFailed { step: String, status: String },
    Export(io::Error),
    Io(PathIoError),
    NameMismatch { declared: String, target: String },
    NoConan,
    NoVersion,
    Paths(io::Error),
    Refused(Refusal),
    Run(RunError),
    Stage(StageError),
    TempDir(io::Error),
}

pub(crate) struct ConanLaunch<'input> {
    pub(crate) conan_rloc: &'input str,
    pub(crate) deploy_name: &'input str,
    pub(crate) package: &'input str,
    pub(crate) recipe_rlocs: &'input [String],
    pub(crate) remote: &'input str,
    pub(crate) remote_url: &'input str,
    pub(crate) version: &'input str,
}

impl fmt::Display for ConanError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::Paths(ref source) | Self::TempDir(ref source) | Self::Export(ref source) => {
                write!(f, "conan_deploy: {source}")
            }
            Self::Stage(ref source) => write!(f, "conan_deploy: {source}"),
            Self::Io(ref source) => write!(f, "conan_deploy: {source}"),
            Self::Run(ref source) => write!(f, "conan_deploy: {source}"),
            Self::NameMismatch {
                ref declared,
                ref target,
            } => write!(
                f,
                "conan_deploy: conanfile.py declares name {declared}, target is {target}; refusing"
            ),
            Self::NoVersion => f.write_str(
                "conan_deploy: conanfile.py declares no plain version and BUILD sets none",
            ),
            Self::Refused(ref source) => write!(f, "{source}"),
            Self::ConanFailed {
                ref step,
                ref status,
            } => {
                write!(f, "conan_deploy: conan {step} failed with {status}")
            }
            Self::NoConan => f.write_str("conan_deploy: no conan executable"),
        }
    }
}

impl Error for ConanError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match *self {
            Self::Paths(ref source) | Self::TempDir(ref source) | Self::Export(ref source) => {
                Some(source)
            }
            Self::Stage(ref source) => Some(source),
            Self::Io(ref source) => Some(source),
            Self::Refused(ref source) => Some(source),
            Self::Run(ref source) => Some(source),
            Self::NameMismatch {
                declared: ref _declared,
                target: ref _target,
            } => None,
            Self::ConanFailed {
                step: ref _step,
                status: ref _status,
            } => None,
            Self::NoVersion | Self::NoConan => None,
        }
    }
}

fn recipe_string<'input>(text: &'input str, key: &str) -> Option<&'input str> {
    text.lines().find_map(|raw_line| {
        let line = raw_line.trim();
        let (name, raw_value) = line.split_once('=')?;
        if name.trim_end() != key {
            return None;
        }
        let value = raw_value.trim();
        let quote = value.chars().next().filter(|ch| matches!(ch, '"' | '\''))?;
        value.strip_prefix(quote)?.strip_suffix(quote)
    })
}

fn recipe_version(text: &str, package: &str, version: &str) -> Result<String, ConanError> {
    if let Some(name) = recipe_string(text, "name")
        && name != package
    {
        return Err(ConanError::NameMismatch {
            declared: name.to_owned(),
            target: package.to_owned(),
        });
    }
    match recipe_string(text, "version") {
        Some(declared) => resolve_version("conan_deploy", "conanfile.py", Some(declared), version)
            .map_err(ConanError::Refused),
        None if !version.is_empty() => Ok(version.to_owned()),
        None => Err(ConanError::NoVersion),
    }
}

fn conan_run(
    env: &Env,
    conan: &Path,
    home: &Path,
    dir: &Path,
    args: &[&str],
    secrets: &[(&str, &str)],
) -> Result<(), ConanError> {
    let home_text = home.to_string_lossy();
    let mut extra = vec![("CONAN_HOME", home_text.as_ref())];
    extra.extend_from_slice(secrets);
    let mut cmd = scrubbed_command(env, conan, &[PUBLISH_CHILD_ENV_KEEP], &extra);
    let _: &mut Command = cmd.current_dir(dir).args(args);
    let out = run_publish(&mut cmd).map_err(ConanError::Run)?;
    let password = secrets
        .iter()
        .find(|pair| pair.0 == "CONAN_PASSWORD")
        .map_or("", |pair| pair.1);
    print_redacted(&out, password);
    if out.success() {
        return Ok(());
    }
    Err(ConanError::ConanFailed {
        step: args.first().copied().unwrap_or_default().to_owned(),
        status: exit_text(&out),
    })
}

fn conan_publish(
    env: &Env,
    conan: &Path,
    staging: &Path,
    spec: &ConanLaunch<'_>,
    version: &str,
    secrets: &[(&str, &str)],
) -> Result<(), ConanError> {
    let home = staging.join(".conan-home");
    let source = staging.join("recipe");
    let reference = format!("{}/{version}", spec.package);
    let steps: [&[&str]; 4] = [
        &["profile", "detect", "--force"],
        &["remote", "add", "--force", spec.remote, spec.remote_url],
        &["create", ".", "--name", spec.package, "--version", version],
        &["upload", &reference, "-r", spec.remote, "--confirm"],
    ];
    for args in steps {
        let step_secrets = if args.first() == Some(&"upload") {
            secrets
        } else {
            &[]
        };
        conan_run(env, conan, &home, &source, args, step_secrets)?;
    }
    Ok(())
}

pub(crate) fn conan_main(env: &Env, spec: &ConanLaunch<'_>, argv: &[String]) -> i32 {
    let Some(run) = DeployRun::start(
        env,
        "conan_deploy",
        "the recipe is exactly the files pinned at analysis time",
        argv,
    ) else {
        return 1;
    };
    let mut files = Vec::new();
    for rloc in spec.recipe_rlocs.iter().filter(|text| !text.is_empty()) {
        let Some(path) = run.resolve(rloc) else {
            return 1;
        };
        files.push(path);
    }
    let staging = match tempfile_stage_dir("conan-") {
        Ok(dir) => dir,
        Err(error) => {
            stderr_line(format_args!("{}", ConanError::TempDir(error)));
            return 1;
        }
    };
    let result = conan_deploy_checked(env, &run, spec, &files, &staging);
    dx_atomic_fs::discard_dir(&staging);
    match result {
        Ok(message) => {
            stdout_line(format_args!("{message}"));
            0
        }
        Err(message) => {
            stderr_line(format_args!("{message}"));
            1
        }
    }
}

fn conan_deploy_checked(
    env: &Env,
    run: &DeployRun,
    spec: &ConanLaunch<'_>,
    files: &[PathBuf],
    staging: &Path,
) -> Result<String, ConanError> {
    let mapped =
        package_relative_paths(files, "conanfile.py", "conan_deploy").map_err(ConanError::Paths)?;
    let source = staging.join("recipe");
    stage_mapped(&mapped, &source).map_err(ConanError::Stage)?;
    let text = path_io::read_to_string(&source.join("conanfile.py")).map_err(ConanError::Io)?;
    let version = recipe_version(&text, spec.package, spec.version)?;
    let package = spec.package;
    if OwnerGate::requested(|key: &str| env.or_empty(key)) {
        if let Some(error) = placeholder_refusal("conan_deploy", &version) {
            return Err(ConanError::Refused(error));
        }
        let secrets = CONAN_GATE
            .authorize(|key: &str| env.or_empty(key))
            .map_err(ConanError::Refused)?;
        let conan = run.resolve(spec.conan_rloc).ok_or(ConanError::NoConan)?;
        conan_publish(
            env,
            &conan,
            staging,
            spec,
            &version,
            &[
                ("CONAN_LOGIN_USERNAME", secrets.get("CONAN_LOGIN_USERNAME")),
                ("CONAN_PASSWORD", secrets.get("CONAN_PASSWORD")),
            ],
        )?;
        return Ok(format!(
            "conan_deploy: uploaded {package}/{version} to {}",
            spec.remote
        ));
    }
    let dest = run.outdir().join(format!("{}-recipe", spec.deploy_name));
    for entry in &mapped {
        let rel = &entry.1;
        let to = dest.join(rel);
        let staged = to
            .parent()
            .map_or(Ok(()), fs::create_dir_all)
            .and_then(|()| copy_verified(&source.join(rel), &to).map(|_| ()));
        staged.map_err(ConanError::Export)?;
    }
    Ok(format!(
        "conan_deploy: staged {package}/{version} (build_mode: {})\n  recipe: {}",
        deploy_build_mode(env),
        dest.display()
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::*;

    const RECIPE: &str = "from conan import ConanFile\n\nclass Demo(ConanFile):\n    name = \"demo\"\n    version = '1.2.0'\n";

    #[test]
    fn recipe_must_match_target() {
        assert_eq!(
            recipe_version(RECIPE, "demo", "").expect("declared version"),
            "1.2.0"
        );
        assert_eq!(
            recipe_version(RECIPE, "demo", "1.2.0").expect("matching version"),
            "1.2.0"
        );
        let error = recipe_version(RECIPE, "other", "").expect_err("name");
        assert!(
            matches!(
                error,
                ConanError::NameMismatch {
                    declared: ref _declared,
                    target: ref _target
                }
            ),
            "{error:?}"
        );
        assert!(
            error
                .to_string()
                .contains("declares name demo, target is other"),
            "{error}"
        );
        let refused = recipe_version(RECIPE, "demo", "2.0.0").expect_err("version");
        assert!(matches!(refused, ConanError::Refused(_)), "{refused:?}");
        assert!(
            refused
                .to_string()
                .contains("declares version 1.2.0, BUILD declares 2.0.0"),
            "{refused}"
        );
        let bare = "class Demo(ConanFile):\n    pass\n";
        assert_eq!(
            recipe_version(bare, "demo", "3.0.0").expect("BUILD version"),
            "3.0.0"
        );
        assert!(matches!(
            recipe_version(bare, "demo", ""),
            Err(ConanError::NoVersion)
        ));
    }

    #[test]
    fn default_run_stages_the_recipe_and_live_run_needs_approval() {
        let scratch = scratch_dir();
        let runfiles = scratch.path().join("runfiles");
        fs::create_dir_all(runfiles.join("src")).expect("runfiles");
        fs::write(runfiles.join("conanfile.py"), RECIPE).expect("recipe");
        fs::write(runfiles.join("src/demo.c"), "int x;\n").expect("source");
        let outdir = scratch.path().join("out");
        let argv = vec!["prog".to_owned(), outdir.to_string_lossy().into_owned()];
        let runfiles_dir = runfiles.to_string_lossy().into_owned();
        let rlocs = vec!["conanfile.py".to_owned(), "src/demo.c".to_owned()];
        let spec = ConanLaunch {
            recipe_rlocs: &rlocs,
            deploy_name: "demo",
            package: "demo",
            version: "1.2.0",
            remote: "dx",
            remote_url: "https://conan.invalid",
            conan_rloc: "",
        };
        let env = fake_env(&[("RUNFILES_DIR", Some(runfiles_dir.as_str()))]);
        assert_eq!(conan_main(&env, &spec, &argv), 0i32);
        assert!(outdir.join("demo-recipe/conanfile.py").is_file());
        assert!(outdir.join("demo-recipe/src/demo.c").is_file());
        assert_needs_approval(
            "conan::tests::default_run_stages_the_recipe_and_live_run_needs_approval",
            &CONAN_GATE,
            &runfiles,
            |unapproved| conan_main(unapproved, &spec, &argv),
        );
    }

    #[test]
    fn credentials_reach_only_the_upload_step() {
        let scratch = scratch_dir();
        let log = scratch.path().join("log");
        let conan = stub_tool(scratch.path(), "conan-log");
        let source = scratch.path().join("staging/recipe");
        fs::create_dir_all(&source).expect("recipe dir");
        let spec = ConanLaunch {
            recipe_rlocs: &[],
            deploy_name: "demo",
            package: "demo",
            version: "1.2.0",
            remote: "dx",
            remote_url: "https://conan.invalid",
            conan_rloc: "",
        };
        let secrets = [
            ("CONAN_LOGIN_USERNAME", "user"),
            ("CONAN_PASSWORD", "fake-token"),
        ];
        conan_publish(
            &Env::default(),
            &conan,
            &scratch.path().join("staging"),
            &spec,
            "1.2.0",
            &secrets,
        )
        .expect("publish");
        let seen = fs::read_to_string(&log).expect("log");
        assert_eq!(
            seen.lines().collect::<Vec<_>>(),
            [
                "profile:none",
                "remote:none",
                "create:none",
                "upload:fake-token"
            ]
        );
    }

    #[cfg(unix)]
    #[test]
    fn live_run_uploads_the_recipe_only_when_every_gate_passes() {
        let scratch = scratch_dir();
        let dir = scratch.path();
        let conan = dir.join("conan");
        logging_script(&conan, "exit 0");
        let approved = [
            ("CONAN_PUBLISH_APPROVED", "1"),
            ("CONAN_LOGIN_USERNAME", "user"),
            ("CONAN_PASSWORD", "fake"),
        ];
        let argv = ["prog".to_owned(), dx_testing::path_text(&dir.join("out"))];
        let launch = |version: &str, env: &Env| {
            drop(dx_testing::write_at(
                dir,
                "conanfile.py",
                RECIPE.replace("1.2.0", version),
            ));
            let spec = ConanLaunch {
                recipe_rlocs: &["conanfile.py".to_owned()],
                deploy_name: "demo",
                package: "demo",
                version,
                remote: "dx",
                remote_url: "https://conan.invalid",
                conan_rloc: "conan",
            };
            conan_main(env, &spec, &argv)
        };
        let calls = calls_once_approved(&conan, dir, &approved, |env| launch("1.2.0", env));
        assert_eq!(
            calls,
            [
                "profile detect --force",
                "remote add --force dx https://conan.invalid",
                "create . --name demo --version 1.2.0",
                "upload demo/1.2.0 -r dx --confirm",
            ]
        );
        let env = live_env(dir, dir, &approved);
        assert_eq!(launch("0.0.0", &env), 1);
        assert_eq!(script_calls(&conan), calls);
        for (step, reached) in ["profile", "remote", "create", "upload"].iter().zip(1..) {
            let before = script_calls(&conan).len();
            logging_script(&conan, &format!("[ \"$1\" != {step} ]"));
            assert_eq!(launch("1.2.0", &env), 1, "{step}");
            assert_eq!(script_calls(&conan).len() - before, reached, "{step}");
        }
    }
}
