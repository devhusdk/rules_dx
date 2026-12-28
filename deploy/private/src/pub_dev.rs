use crate::Env;
use crate::run;
use crate::run::{
    DeployRun, OwnerGate, PUBLISH_CHILD_ENV_KEEP, Refusal, Secrets, deploy_build_mode, exit_text,
    placeholder_refusal, resolve_version, run_publish, scrubbed_command,
};
use crate::stage::{
    StageError, package_relative_paths, stage_mapped, tempfile_stage_dir, which_on_path,
};
use core::error;
use core::fmt;
use dx_atomic_fs::path_io::{self, PathIoError};
use dx_ecosystems::Ecosystem;
use dx_process_core::capture::RunError;
use std::fs;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};

const PUB_CHILD_ENV_EXTRA: &[&str] = &["PUB_CACHE", "PUB_HOSTED_URL", "FLUTTER_ROOT"];

const PUB_FAILURE_LINES: usize = 40;

pub(crate) const PUB_GATE: OwnerGate = OwnerGate {
    tool: "pub_deploy",
    action: "publish",
    credentials: &["PUB_API_TOKEN"],
    approved: "PUB_PUBLISH_APPROVED",
};

#[derive(Debug)]
enum PubError {
    Io(PathIoError),
    NameMismatch {
        found: Option<String>,
        target: String,
    },
    NoChangelog,
    NoChangelogHeading {
        version: String,
    },
    Refused(Refusal),
    Run(RunError),
    Stage(StageError),
    TempDir(io::Error),
    ToolFailed {
        lines: Vec<String>,
        status: String,
        step: &'static str,
    },
    ToolNotFound {
        tool: &'static str,
    },
}

struct PubRelease<'src> {
    name: &'src str,
    registry_url: &'src str,
    version: &'src str,
}

impl fmt::Display for PubError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::Stage(ref source) => write!(f, "pub_deploy: {source}"),
            Self::Io(ref source) => write!(f, "pub_deploy: {source}"),
            Self::TempDir(ref source) => write!(f, "pub_deploy: {source}"),
            Self::Refused(ref source) => write!(f, "{source}"),
            Self::NameMismatch {
                ref found,
                ref target,
            } => write!(
                f,
                "pub_deploy: {} is {}, target is {target}; refusing",
                manifest_name(),
                found.as_deref().unwrap_or("(missing)")
            ),
            Self::NoChangelog => {
                f.write_str("pub_deploy: package has no CHANGELOG.md; pub.dev wants one")
            }
            Self::NoChangelogHeading { ref version } => write!(
                f,
                "pub_deploy: CHANGELOG.md has no heading for version {version}"
            ),
            Self::Run(ref source) => write!(f, "pub_deploy: {source}"),
            Self::ToolFailed {
                step,
                ref status,
                ref lines,
            } => {
                write!(f, "pub_deploy: {step} failed with {status}")?;
                for line in lines {
                    write!(f, "\npub: {line}")?;
                }
                Ok(())
            }
            Self::ToolNotFound { tool } => {
                write!(
                    f,
                    "pub_deploy: '{tool}' CLI not found on PATH; install it, or run dx deploy without --apply to only stage the files"
                )
            }
        }
    }
}

impl error::Error for PubError {
    fn source(&self) -> Option<&(dyn error::Error + 'static)> {
        match *self {
            Self::Run(ref source) => Some(source),
            Self::TempDir(ref source) => Some(source),
            Self::Io(ref source) => Some(source),
            Self::Refused(ref source) => Some(source),
            Self::Stage(ref source) => Some(source),
            Self::NameMismatch { .. }
            | Self::NoChangelog
            | Self::NoChangelogHeading { .. }
            | Self::ToolFailed { .. }
            | Self::ToolNotFound { .. } => None,
        }
    }
}

fn manifest_name() -> &'static str {
    Ecosystem::Pub.manifest_name()
}

fn pub_package_paths(package_files: &[PathBuf]) -> io::Result<Vec<(PathBuf, String)>> {
    package_relative_paths(package_files, manifest_name(), "pub package")
}

fn pubspec_field(text: &str, key: &str) -> Option<String> {
    for line in text.lines() {
        let Some(rest) = line
            .strip_prefix(key)
            .and_then(|tail| tail.strip_prefix(':'))
        else {
            continue;
        };
        let value = rest.split(" #").next().unwrap_or("").trim();
        let unquoted = ['"', '\'']
            .iter()
            .find_map(|quote| {
                let inner = value.strip_prefix(*quote)?;
                inner.strip_suffix(*quote)
            })
            .unwrap_or(value);
        return (!unquoted.is_empty()).then(|| unquoted.to_owned());
    }
    None
}

fn pubspec_is_flutter(text: &str) -> bool {
    text.lines().any(|line| line.starts_with("flutter:"))
}

fn pubspec_refusal(text: &str, package_name: &str) -> Option<PubError> {
    let name = pubspec_field(text, "name");
    if name.as_deref() == Some(package_name) {
        return None;
    }
    Some(PubError::NameMismatch {
        found: name,
        target: package_name.to_owned(),
    })
}

fn changelog_refusal(changelog: Option<&str>, version: &str) -> Option<PubError> {
    let Some(text) = changelog else {
        return Some(PubError::NoChangelog);
    };
    let has_heading = text.lines().any(|line| {
        line.starts_with('#')
            && line
                .trim_start_matches('#')
                .split(|ch: char| ch.is_whitespace() || matches!(ch, '[' | ']' | '(' | ')'))
                .any(|word| word.trim_start_matches('v') == version)
    });
    (!has_heading).then(|| PubError::NoChangelogHeading {
        version: version.to_owned(),
    })
}

fn pub_checked_stage(
    mapped: &[(PathBuf, String)],
    staging: &Path,
    package_name: &str,
    version: &str,
) -> Result<(bool, String), PubError> {
    stage_mapped(mapped, staging).map_err(PubError::Stage)?;
    let pubspec = path_io::read_to_string(&staging.join(manifest_name())).map_err(PubError::Io)?;
    if let Some(error) = pubspec_refusal(&pubspec, package_name) {
        return Err(error);
    }
    let resolved = resolve_version(
        "pub_deploy",
        manifest_name(),
        pubspec_field(&pubspec, "version").as_deref(),
        version,
    )
    .map_err(PubError::Refused)?;
    let path = staging.join("CHANGELOG.md");
    let changelog = path_io::if_exists(fs::read_to_string(&path))
        .map_err(|source| PubError::Io(PathIoError::Read { path, source }))?;
    if let Some(error) = changelog_refusal(changelog.as_deref(), &resolved) {
        return Err(error);
    }
    Ok((pubspec_is_flutter(&pubspec), resolved))
}

const fn tool_name(flutter: bool) -> &'static str {
    if flutter { "flutter" } else { "dart" }
}

fn tool_failed(step: &'static str, status: String, out: &[u8], token: &str) -> PubError {
    let text = run::pages_redact(&String::from_utf8_lossy(out), token);
    PubError::ToolFailed {
        step,
        status,
        lines: run::tail_lines(text.lines(), PUB_FAILURE_LINES),
    }
}

fn pub_dry_run(env: &Env, program: &Path, staging: &Path) -> Result<(), PubError> {
    let mut cmd = scrubbed_command(
        env,
        program,
        &[PUBLISH_CHILD_ENV_KEEP, PUB_CHILD_ENV_EXTRA],
        &[],
    );
    let _unused272 = cmd
        .current_dir(staging)
        .args(["pub", "publish", "--dry-run"]);
    let output = run_publish(&mut cmd).map_err(PubError::Run)?;
    if output.success() {
        return Ok(());
    }
    let status = exit_text(&output);
    let mut both = output.stdout;
    both.extend_from_slice(&output.stderr);
    Err(tool_failed("pub publish --dry-run", status, &both, ""))
}

fn pub_publish(
    env: &Env,
    program: &Path,
    staging: &Path,
    cache: &Path,
    registry_url: &str,
    token: &str,
) -> Result<(), PubError> {
    let command = || {
        let mut cmd = scrubbed_command(
            env,
            program,
            &[PUBLISH_CHILD_ENV_KEEP, &["FLUTTER_ROOT"]],
            &[
                ("PUB_CACHE", cache.to_str().unwrap_or("")),
                ("PUB_TOKEN", token),
            ],
        );
        let _unused302 = cmd.current_dir(staging);
        cmd
    };
    let mut add = command();
    let _unused306 = add.args([
        "pub",
        "token",
        "add",
        registry_url,
        "--env-var",
        "PUB_TOKEN",
    ]);
    let added = run_publish(&mut add).map_err(PubError::Run)?;
    if !added.success() {
        let status = exit_text(&added);
        let mut both = added.stdout;
        both.extend_from_slice(&added.stderr);
        return Err(tool_failed("pub token add", status, &both, token));
    }
    let mut publish = command();
    let _unused322 = publish.args(["pub", "publish", "--force"]);
    let output = run_publish(&mut publish).map_err(PubError::Run)?;
    let status = exit_text(&output);
    let success = output.success();
    let mut both = output.stdout;
    both.extend_from_slice(&output.stderr);
    if success {
        return Ok(());
    }
    Err(tool_failed("pub publish", status, &both, token))
}

fn pub_build_package(
    mapped: &[(PathBuf, String)],
    outdir: &Path,
    package_name: &str,
) -> Result<PathBuf, PubError> {
    let house = outdir.join(format!("{package_name}-package"));
    path_io::create_dir_all(&house).map_err(PubError::Io)?;
    stage_mapped(mapped, &house).map_err(PubError::Stage)?;
    Ok(house)
}

#[cfg(test)]
fn pub_main(
    env: &Env,
    package_rlocs: &[String],
    package_name: &str,
    version: &str,
    registry_url: &str,
    argv: &[String],
) -> i32 {
    pub_main_checked(
        env,
        package_rlocs,
        package_name,
        version,
        registry_url,
        argv,
    )
}

pub(crate) fn pub_main_checked(
    env: &Env,
    package_rlocs: &[String],
    package_name: &str,
    version: &str,
    registry_url: &str,
    argv: &[String],
) -> i32 {
    let Some(run) = DeployRun::start(
        env,
        "pub_deploy",
        "the package is exactly the files pinned at analysis time",
        argv,
    ) else {
        return 1;
    };
    let mut files = Vec::new();
    for rloc in package_rlocs
        .iter()
        .filter(|candidate| !candidate.is_empty())
    {
        let Some(path) = run.resolve(rloc) else {
            return 1;
        };
        files.push(path);
    }
    let mapped = match pub_package_paths(&files) {
        Ok(mapped) => mapped,
        Err(error) => {
            drop(writeln!(io::stderr(), "pub_deploy: {error}"));
            return 1;
        }
    };
    let live = OwnerGate::requested(|key: &str| env.or_empty(key));
    let secrets = if live {
        let Some(secrets) = PUB_GATE.live_secrets(|key: &str| env.or_empty(key), None) else {
            return 1;
        };
        Some(secrets)
    } else {
        None
    };
    let staging = match tempfile_stage_dir("pub-publish-") {
        Ok(dir) => dir,
        Err(error) => {
            drop(writeln!(io::stderr(), "pub_deploy: {error}"));
            return 1;
        }
    };
    let result = pub_run_checked(
        env,
        &mapped,
        &staging,
        &PubRelease {
            name: package_name,
            version,
            registry_url,
        },
        secrets,
    );
    dx_atomic_fs::discard_dir(&staging);
    let published_version = match result {
        Ok(done) => done,
        Err(message) => {
            drop(writeln!(io::stderr(), "{message}"));
            return 1;
        }
    };
    if live {
        drop(writeln!(
            io::stdout(),
            "pub_deploy: published {package_name} {published_version}"
        ));
        return 0;
    }
    match pub_build_package(&mapped, run.outdir(), package_name) {
        Ok(house) => {
            drop(writeln!(
                io::stdout(),
                "pub_deploy: staged {package_name} {published_version} (build_mode: {})",
                deploy_build_mode(env)
            ));
            drop(writeln!(io::stdout(), "  package: {}", house.display()));
            0
        }
        Err(message) => {
            drop(writeln!(io::stderr(), "{message}"));
            1
        }
    }
}

fn pub_run_checked(
    env: &Env,
    mapped: &[(PathBuf, String)],
    staging: &Path,
    release: &PubRelease<'_>,
    secrets: Option<Secrets>,
) -> Result<String, PubError> {
    let PubRelease {
        name: package_name,
        version,
        registry_url,
    } = *release;
    let (flutter, resolved) = pub_checked_stage(mapped, staging, package_name, version)?;
    if let Some(error) = secrets
        .as_ref()
        .and_then(|_| placeholder_refusal("pub_deploy", &resolved))
    {
        return Err(PubError::Refused(error));
    }
    let tool = tool_name(flutter);
    let Some(program) = which_on_path(env, tool) else {
        if secrets.is_some() {
            return Err(PubError::ToolNotFound { tool });
        }
        drop(writeln!(
            io::stdout(),
            "pub_deploy: {tool} not found on PATH; skipped {tool} pub publish --dry-run"
        ));
        return Ok(resolved);
    };
    let Some(live_secrets) = secrets else {
        return pub_dry_run(env, &program, staging).map(|()| resolved);
    };
    pub_dry_run(env, &program, staging)?;
    let cache = tempfile_stage_dir("pub-cache-").map_err(PubError::TempDir)?;
    let published = pub_publish(
        env,
        &program,
        staging,
        &cache,
        registry_url,
        live_secrets.get("PUB_API_TOKEN"),
    );
    dx_atomic_fs::discard_dir(&cache);
    published.map(|()| resolved)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::*;

    const PUBSPEC: &str =
        "name: pub_demo # the package\nversion: '1.2.3'\nenvironment:\n  sdk: ^3.0.0\n";

    #[test]
    fn pubspec_must_match_target() {
        assert!(pubspec_refusal(PUBSPEC, "pub_demo").is_none());
        let wrong = pubspec_refusal(PUBSPEC, "other").expect("name refused");
        assert!(
            matches!(&wrong, PubError::NameMismatch { found: Some(found), target }
            if found == "pub_demo" && target == "other")
        );
        assert_eq!(
            wrong.to_string(),
            format!(
                "pub_deploy: {} is pub_demo, target is other; refusing",
                manifest_name()
            )
        );
        let missing = pubspec_refusal("version: 1.2.3\n", "pub_demo").expect("missing");
        assert!(missing.to_string().contains("(missing)"), "{missing}");
        assert!(pubspec_refusal("  name: pub_demo\n", "pub_demo").is_some());
    }

    #[test]
    fn flutter_packages_are_detected() {
        assert!(pubspec_is_flutter(
            "name: a\nflutter:\n  uses-material-design: true\n"
        ));
        assert!(!pubspec_is_flutter(
            "name: a\ndependencies:\n  flutter:\n    sdk: flutter\n"
        ));
    }

    #[test]
    fn changelog_needs_a_version_heading() {
        assert!(changelog_refusal(Some("## 1.2.3\n\n- first\n"), "1.2.3").is_none());
        assert!(changelog_refusal(Some("# [v1.2.3] - 2026\n"), "1.2.3").is_none());
        let unheaded = changelog_refusal(Some("## 1.2.30\n"), "1.2.3").expect("no heading");
        assert!(
            matches!(&unheaded, PubError::NoChangelogHeading { version } if version == "1.2.3")
        );
        assert_eq!(
            unheaded.to_string(),
            "pub_deploy: CHANGELOG.md has no heading for version 1.2.3"
        );
        assert!(changelog_refusal(Some("1.2.3\n"), "1.2.3").is_some());
        let missing = changelog_refusal(None, "1.2.3").expect("missing");
        assert!(matches!(missing, PubError::NoChangelog));
        assert_eq!(
            missing.to_string(),
            "pub_deploy: package has no CHANGELOG.md; pub.dev wants one"
        );
    }

    fn write_package(root: &Path, pubspec: &str, changelog: Option<&str>) -> Vec<String> {
        let mut rlocs = Vec::new();
        let mut put = |rel: &str, body: &str| {
            let path = dx_testing::write_at(root, rel, body);
            rlocs.push(path.display().to_string());
        };
        put(&format!("pkg/{}", manifest_name()), pubspec);
        put("pkg/lib/pub_demo.dart", "int one() => 1;\n");
        if let Some(text) = changelog {
            put("pkg/CHANGELOG.md", text);
        }
        rlocs
    }

    #[test]
    fn pub_main_stages_the_checked_package_and_live_run_needs_approval() {
        let scratch = scratch_dir();
        let rlocs = write_package(scratch.path(), PUBSPEC, Some("## 1.2.3\n- first\n"));
        let outdir = scratch.path().join("out");
        let argv = vec!["launcher".to_owned(), outdir.display().to_string()];
        let runfiles = dx_testing::path_text(scratch.path());
        let env = Env::from([("PATH", ""), ("RUNFILES_DIR", runfiles.as_str())]);
        assert_eq!(
            pub_main(
                &env,
                &rlocs,
                "pub_demo",
                "1.2.3",
                "https://pub.invalid",
                &argv
            ),
            0i32
        );
        assert_eq!(
            pub_main(
                &env,
                &rlocs,
                "pub_demo",
                "9.9.9",
                "https://pub.invalid",
                &argv
            ),
            1i32
        );
        assert_eq!(
            pub_main(&env, &rlocs, "pub_demo", "", "https://pub.invalid", &argv),
            0i32
        );

        let house = outdir.join("pub_demo-package");
        assert!(house.join(manifest_name()).is_file());
        assert!(house.join("lib/pub_demo.dart").is_file());
        assert_needs_approval(
            "pub_dev::tests::pub_main_stages_the_checked_package_and_live_run_needs_approval",
            &PUB_GATE,
            scratch.path(),
            |unapproved| {
                pub_main(
                    unapproved,
                    &rlocs,
                    "pub_demo",
                    "1.2.3",
                    "https://pub.invalid",
                    &argv,
                )
            },
        );
    }

    #[test]
    fn pub_main_refuses_a_package_without_changelog() {
        let scratch = scratch_dir();
        let rlocs = write_package(scratch.path(), PUBSPEC, None);
        let argv = vec![
            "launcher".to_owned(),
            scratch.path().join("out").display().to_string(),
        ];
        let runfiles = dx_testing::path_text(scratch.path());
        let env = Env::from([("PATH", ""), ("RUNFILES_DIR", runfiles.as_str())]);
        assert_eq!(
            pub_main(
                &env,
                &rlocs,
                "pub_demo",
                "1.2.3",
                "https://pub.invalid",
                &argv
            ),
            1i32
        );
    }

    #[test]
    fn a_live_run_without_dart_on_the_path_fails() {
        let scratch = scratch_dir();
        let rlocs = write_package(scratch.path(), PUBSPEC, Some("## 1.2.3\n"));
        let argv = [
            "launcher".to_owned(),
            scratch.path().join("out").display().to_string(),
        ];
        let runfiles = dx_testing::path_text(scratch.path());
        let env = Env::from([
            ("PUB_API_TOKEN", "secret-token"),
            ("PUB_PUBLISH_APPROVED", "1"),
            ("DX_DEPLOY_LIVE", "1"),
            ("PATH", ""),
            ("RUNFILES_DIR", runfiles.as_str()),
        ]);
        assert_eq!(
            pub_main(
                &env,
                &rlocs,
                "pub_demo",
                "1.2.3",
                "https://pub.invalid",
                &argv
            ),
            1i32
        );
    }

    fn fake_dart(dir: &Path, exit: i32) -> PathBuf {
        stub_tool(dir, &format!("append-{exit}"))
    }

    #[test]
    fn publish_keeps_the_token_out_of_argv() {
        let scratch = scratch_dir();
        let dart = fake_dart(scratch.path(), 0);
        let stage = scratch.path().join("stage");
        fs::create_dir_all(&stage).expect("stage");
        let cache = scratch.path().join("cache");
        let env = fake_env(&[("DX_LEAK_PROBE", Some("1"))]);
        pub_publish(&env, &dart, &stage, &cache, "https://pub.invalid", "sekret").expect("publish");
        let args = fs::read_to_string(scratch.path().join("args.txt")).expect("args");
        let child_env = fs::read_to_string(scratch.path().join("env.txt")).expect("env");
        assert!(args.contains("--force") && args.contains("--env-var"));
        assert!(!args.contains("sekret"));
        assert!(child_env.contains("PUB_TOKEN=sekret"));
        assert!(child_env.contains(&format!("PUB_CACHE={}", cache.display())));
        assert!(!child_env.contains("DX_LEAK_PROBE"));
    }

    #[test]
    fn tool_failure_is_reported_without_the_token() {
        let scratch = scratch_dir();
        let dart = fake_dart(scratch.path(), 65);
        let stage = scratch.path().join("stage");
        fs::create_dir_all(&stage).expect("stage");
        let error = pub_dry_run(&Env::default(), &dart, &stage).expect_err("dry run fails");
        assert!(matches!(
            error,
            PubError::ToolFailed {
                step: "pub publish --dry-run",
                ..
            }
        ));
        assert!(
            error.to_string().contains("pub publish --dry-run failed"),
            "{error}"
        );
        let token_error = pub_publish(
            &Env::default(),
            &dart,
            &stage,
            &scratch.path().join("c"),
            "https://p.invalid",
            "sekret",
        )
        .expect_err("token add fails");
        assert!(matches!(
            token_error,
            PubError::ToolFailed {
                step: "pub token add",
                ..
            }
        ));
        let message = token_error.to_string();
        assert!(message.contains("pub token add failed") && !message.contains("sekret"));
        assert!(!format!("{token_error:?}").contains("sekret"));
    }

    #[cfg(unix)]
    #[test]
    fn live_run_publishes_the_checked_files_only_when_every_gate_passes() {
        let scratch = scratch_dir();
        let dir = scratch.path();
        let dart = dir.join("dart");
        let checks =
            "case \"$*\" in *--force) cat pubspec.yaml lib/pub_demo.dart > \"$0.sent\";; esac";
        logging_script(&dart, checks);
        let approved = [("PUB_PUBLISH_APPROVED", "1"), ("PUB_API_TOKEN", "fake")];
        let argv = ["prog".to_owned(), dx_testing::path_text(&dir.join("out"))];
        let launch = |version: &str, env: &Env| {
            let rlocs = write_package(
                dir,
                &PUBSPEC.replace("1.2.3", version),
                Some(&format!("## {version}\n")),
            );
            pub_main(
                env,
                &rlocs,
                "pub_demo",
                version,
                "https://pub.invalid",
                &argv,
            )
        };
        let calls = calls_once_approved(&dart, dir, &approved, |env| launch("1.2.3", env));
        assert_eq!(
            calls,
            [
                "pub publish --dry-run",
                "pub token add https://pub.invalid --env-var PUB_TOKEN",
                "pub publish --force",
            ]
        );
        assert_eq!(
            fs::read_to_string(dir.join("dart.sent")).expect("sent"),
            format!("{PUBSPEC}int one() => 1;\n")
        );
        let env = live_env(dir, dir, &approved);
        assert_eq!(launch("0.0.0", &env), 1);
        assert_eq!(script_calls(&dart), calls);
        for (step, reached) in ["--dry-run", "PUB_TOKEN", "--force"].iter().zip(1..) {
            let before = script_calls(&dart).len();
            logging_script(&dart, &format!("case \"$*\" in *{step}) exit 1;; esac"));
            assert_eq!(launch("1.2.3", &env), 1, "{step}");
            assert_eq!(script_calls(&dart).len() - before, reached, "{step}");
        }
    }
}
