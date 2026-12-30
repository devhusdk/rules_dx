use crate::Env;
use crate::run::{
    DeployRun, OwnerGate, PUBLISH_CHILD_ENV_KEEP, PUBLISH_TIMEOUT, deploy_build_mode, exit_text,
    pages_redact, resolve_version, scrubbed_command,
};
use crate::stage::{PrivateConfigDir, copy_verified};
use core::error;
use core::fmt;
use dx_process_core::capture;
use std::ffi::OsStr;
use std::ffi::OsString;
use std::fs;
use std::io::{self, Write as _};
use std::path::Component;
use std::path::{Path, PathBuf};
use std::process;

pub(crate) const HELM_GATE: OwnerGate = OwnerGate {
    tool: "helm_chart_deploy",
    action: "push",
    credentials: &["OCI_API_USER", "OCI_API_TOKEN"],
    approved: "HELM_PUBLISH_APPROVED",
};

#[derive(Debug, PartialEq, Eq, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct HelmFile {
    pub path: String,
    pub rloc: String,
}

pub(crate) struct HelmLaunch<'launch> {
    pub deploy_name: &'launch str,
    pub files: &'launch [HelmFile],
    pub helm_rloc: &'launch str,
    pub registry: &'launch str,
    pub repository: &'launch str,
    pub version: &'launch str,
}

#[derive(Debug)]
pub(crate) enum HelmError {
    BadName { name: String },
    NoVersion,
    OutsideChart { path: String },
    ReadChart { source: io::Error },
    Stage { source: io::Error },
    Unresolved { rloc: String },
}

impl fmt::Display for HelmError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::BadName { ref name } => write!(
                f,
                "helm_chart_deploy: Chart.yaml name \"{}\" must be lowercase letters, digits, '-' or '.'",
                name.escape_debug()
            ),
            Self::NoVersion => f.write_str("helm_chart_deploy: Chart.yaml has no version"),
            Self::OutsideChart { ref path } => write!(
                f,
                "helm_chart_deploy: chart file path \"{}\" must stay inside the chart",
                path.escape_debug()
            ),
            Self::Unresolved { ref rloc } => write!(f, "cannot resolve {rloc}"),
            Self::Stage { ref source } => write!(f, "helm_chart_deploy: {source}"),
            Self::ReadChart { ref source } => {
                write!(f, "helm_chart_deploy: cannot read Chart.yaml: {source}")
            }
        }
    }
}

impl error::Error for HelmError {
    fn source(&self) -> Option<&(dyn error::Error + 'static)> {
        match *self {
            Self::Stage { ref source } | Self::ReadChart { ref source } => Some(source),
            Self::BadName { .. }
            | Self::NoVersion
            | Self::OutsideChart { .. }
            | Self::Unresolved { .. } => None,
        }
    }
}

struct Helm {
    env: Env,
    home: PathBuf,
    program: PathBuf,
    secret: String,
}

impl Helm {
    fn command(&self) -> process::Command {
        let home = |name: &str| self.home.join(name).to_string_lossy().into_owned();
        let homes = [
            ("HELM_CACHE_HOME", home("cache")),
            ("HELM_CONFIG_HOME", home("config")),
            ("HELM_DATA_HOME", home("data")),
            ("HELM_REGISTRY_CONFIG", home("registry.json")),
        ];
        let extra: Vec<(&str, &str)> = homes.iter().map(|pair| (pair.0, pair.1.as_str())).collect();
        scrubbed_command(&self.env, &self.program, &[PUBLISH_CHILD_ENV_KEEP], &extra)
    }

    fn run(&self, args: &[&OsStr], stdin: Option<&str>) -> bool {
        let mut command = self.command();
        let child = capture::run_captured_with_input(
            command.args(args),
            stdin.map(str::as_bytes),
            PUBLISH_TIMEOUT,
        );
        match child {
            Ok(out) => {
                let text =
                    |bytes: &[u8]| pages_redact(&String::from_utf8_lossy(bytes), &self.secret);
                drop(write!(io::stdout(), "{}", text(&out.stdout)));
                drop(write!(io::stderr(), "{}", text(&out.stderr)));
                if !out.success() {
                    drop(writeln!(
                        io::stderr(),
                        "helm_chart_deploy: helm failed with {}",
                        exit_text(&out)
                    ));
                }
                out.success()
            }
            Err(error) => {
                drop(writeln!(
                    io::stderr(),
                    "helm_chart_deploy: cannot run helm: {error}"
                ));
                false
            }
        }
    }
}

fn chart_yaml_value(text: &str, key: &str) -> Option<String> {
    text.lines().find_map(|line| {
        let raw = line.strip_prefix(key)?.strip_prefix(':')?;
        let value = raw.split(" #").next().unwrap_or("").trim();
        Some(
            value
                .trim_matches(|quote| quote == '"' || quote == '\'')
                .to_owned(),
        )
    })
}

fn helm_chart_identity(text: &str) -> Result<(String, String), HelmError> {
    let name = chart_yaml_value(text, "name").unwrap_or_default();
    let version = chart_yaml_value(text, "version").unwrap_or_default();
    let valid = !name.is_empty()
        && name.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'-' | b'.')
        });
    if !valid {
        return Err(HelmError::BadName { name });
    }
    if version.is_empty() {
        return Err(HelmError::NoVersion);
    }
    Ok((name, version))
}

fn stage_chart(
    files: &[HelmFile],
    resolve: &dyn Fn(&str) -> Option<PathBuf>,
    dir: &Path,
) -> Result<(), HelmError> {
    dx_atomic_fs::discard_dir(dir);
    for file in files {
        let relative = Path::new(&file.path);
        let plain = relative
            .components()
            .all(|part| matches!(part, Component::Normal(_)));
        if !plain {
            return Err(HelmError::OutsideChart {
                path: file.path.clone(),
            });
        }
        let src = resolve(&file.rloc).ok_or_else(|| HelmError::Unresolved {
            rloc: file.rloc.clone(),
        })?;
        let dest = dir.join(relative);
        if let Some(parent) = dest.parent() {
            fs::create_dir_all(parent).map_err(|source| HelmError::Stage { source })?;
        }
        drop(copy_verified(&src, &dest).map_err(|source| HelmError::Stage { source })?);
    }
    Ok(())
}

fn helm_credentials(
    var: &dyn Fn(&str) -> String,
    version: &str,
) -> Result<Option<(String, String)>, i32> {
    if !OwnerGate::requested(var) {
        return Ok(None);
    }
    let secrets = HELM_GATE.live_secrets(var, Some(version)).ok_or(1)?;
    Ok(Some((
        secrets.get("OCI_API_USER").to_owned(),
        secrets.get("OCI_API_TOKEN").to_owned(),
    )))
}

fn helm_push(
    helm: &Helm,
    launch: &HelmLaunch<'_>,
    package: &Path,
    user: &str,
    token: &str,
) -> bool {
    let host = launch.registry.split('/').next().unwrap_or(launch.registry);
    let target = if launch.repository.is_empty() {
        format!("oci://{}", launch.registry)
    } else {
        format!("oci://{}/{}", launch.registry, launch.repository)
    };
    let os = |text: &str| OsString::from(text);
    let login_args = [
        os("registry"),
        os("login"),
        os(host),
        os("--username"),
        os(user),
        os("--password-stdin"),
    ];
    let login: Vec<&OsStr> = login_args.iter().map(OsString::as_os_str).collect();
    if !helm.run(&login, Some(token)) {
        return false;
    }
    let ok = helm.run(
        &[
            "push".as_ref(),
            package.as_os_str(),
            os(&target).as_os_str(),
        ],
        None,
    );
    dx_atomic_fs::discard_file(helm.home.join("registry.json"));
    if ok {
        drop(writeln!(
            io::stdout(),
            "helm_chart_deploy: pushed {} to {target}",
            package.display()
        ));
    }
    ok
}

fn helm_main_with(
    launch: &HelmLaunch<'_>,
    outdir: &Path,
    resolve: &dyn Fn(&str) -> Option<PathBuf>,
    env: &Env,
) -> i32 {
    let Some(program) = resolve(launch.helm_rloc) else {
        drop(writeln!(
            io::stderr(),
            "helm_chart_deploy: cannot resolve helm {}",
            launch.helm_rloc
        ));
        return 1;
    };
    let name = launch.deploy_name;
    let stage = outdir.join(format!("{name}-chart"));
    if let Err(error) = stage_chart(launch.files, resolve, &stage) {
        drop(writeln!(io::stderr(), "{error}"));
        return 1;
    }
    let identity = fs::read_to_string(stage.join("Chart.yaml"))
        .map_err(|source| HelmError::ReadChart { source })
        .and_then(|text| helm_chart_identity(&text));
    let (chart, declared) = match identity {
        Ok(parsed) => parsed,
        Err(error) => {
            drop(writeln!(io::stderr(), "{error}"));
            return 1;
        }
    };
    let version = match resolve_version(
        "helm_chart_deploy",
        "Chart.yaml",
        Some(&declared),
        launch.version,
    ) {
        Ok(resolved) => resolved,
        Err(error) => {
            drop(writeln!(io::stderr(), "{error}"));
            return 1;
        }
    };
    let creds = match helm_credentials(&|key| env.or_empty(key), &version) {
        Ok(creds) => creds,
        Err(code) => return code,
    };
    let home = match PrivateConfigDir::create("dx-deploy-helm-") {
        Ok(dir) => dir,
        Err(error) => {
            drop(writeln!(io::stderr(), "helm_chart_deploy: {error}"));
            return 1;
        }
    };
    let helm = Helm {
        env: env.clone(),
        program,
        home: home.path().to_path_buf(),
        secret: creds
            .as_ref()
            .map(|pair| pair.1.clone())
            .unwrap_or_default(),
    };
    let packages = outdir.join(format!("{name}-package"));
    dx_atomic_fs::discard_dir(&packages);
    if let Err(error) = fs::create_dir_all(&packages) {
        drop(writeln!(io::stderr(), "helm_chart_deploy: {error}"));
        return 1;
    }
    if !helm.run(&["lint".as_ref(), stage.as_os_str()], None) {
        return 1;
    }
    let packed = helm.run(
        &[
            "package".as_ref(),
            stage.as_os_str(),
            "--destination".as_ref(),
            packages.as_os_str(),
        ],
        None,
    );
    if !packed {
        return 1;
    }
    let package = packages.join(format!("{chart}-{version}.tgz"));
    if !package.is_file() {
        drop(writeln!(
            io::stderr(),
            "helm_chart_deploy: helm did not write {}",
            package.display()
        ));
        return 1;
    }
    let Some((user, token)) = creds else {
        drop(writeln!(
            io::stdout(),
            "helm_chart_deploy: staged {chart}-{version}.tgz (build_mode: {})",
            deploy_build_mode(env)
        ));
        drop(writeln!(io::stdout(), "  package: {}", package.display()));
        return 0;
    };
    i32::from(!helm_push(&helm, launch, &package, &user, &token))
}

pub(crate) fn helm_main(env: &Env, launch: &HelmLaunch<'_>, argv: &[String]) -> i32 {
    let Some(run) = DeployRun::start(
        env,
        "helm_chart_deploy",
        "the chart is exactly the files pinned at analysis time",
        argv,
    ) else {
        return 1;
    };
    helm_main_with(launch, run.outdir(), &|rloc| run.resolve(rloc), env)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(unix)]
    use crate::test_support::{logging_script, script_calls};
    use crate::test_support::{scratch_dir, stub_tool};

    const CHART: &str = "apiVersion: v2\nname: demo\nversion: \"1.2.3\" # release\n";

    struct Fixture {
        dir: dx_test_scratch::TempDir,
        files: Vec<HelmFile>,
    }

    #[test]
    fn identity_reads_name_and_version() {
        assert_eq!(
            helm_chart_identity(CHART).expect("identity"),
            ("demo".to_owned(), "1.2.3".to_owned())
        );
        assert!(matches!(
            helm_chart_identity("name: Demo\nversion: 1\n"),
            Err(HelmError::BadName { ref name }) if name == "Demo"
        ));
        assert!(matches!(
            helm_chart_identity("name: demo\n"),
            Err(HelmError::NoVersion)
        ));
    }

    fn fake_helm(dir: &Path, exit: i32) -> PathBuf {
        stub_tool(dir, &format!("helm-{exit}"))
    }

    fn fixture(chart: &str) -> Fixture {
        let dir = scratch_dir();
        fs::write(dir.path().join("Chart.yaml"), chart).expect("chart");
        let files = vec![HelmFile {
            path: "Chart.yaml".to_owned(),
            rloc: "Chart.yaml".to_owned(),
        }];
        Fixture { dir, files }
    }

    fn run(fx: &Fixture, helm_path: &Path, version: &str, env: &[(&str, &str)]) -> i32 {
        let launch = HelmLaunch {
            deploy_name: "demo",
            version,
            registry: "registry.invalid/charts",
            repository: "team",
            helm_rloc: "helm",
            files: &fx.files,
        };
        let root = fx.dir.path().to_path_buf();
        let program = helm_path.to_path_buf();
        let resolve = move |rloc: &str| {
            Some(if rloc == "helm" {
                program.clone()
            } else {
                root.join(rloc)
            })
        };
        let env: Env = env.iter().copied().collect();
        helm_main_with(&launch, &fx.dir.path().join("out"), &resolve, &env)
    }

    fn calls(fx: &Fixture) -> String {
        dx_testing::read_if_present(&fx.dir.path().join("calls.txt")).unwrap_or_default()
    }

    #[test]
    fn dry_run_lints_and_packages_without_pushing() {
        let fx = fixture(CHART);
        let helm = fake_helm(fx.dir.path(), 0);
        assert_eq!(run(&fx, &helm, "1.2.3", &[]), 0i32);
        let log = calls(&fx);
        assert!(log.contains("lint "), "{log}");
        assert!(log.contains("package "), "{log}");
        assert!(!log.contains("push"), "{log}");
    }

    #[test]
    fn version_mismatch_and_lint_failure_stop_before_packaging() {
        let fx = fixture(CHART);
        let helm = fake_helm(fx.dir.path(), 1);
        assert_eq!(run(&fx, &helm, "9.9.9", &[]), 1i32);
        assert_eq!(calls(&fx), "");
        assert_eq!(run(&fx, &helm, "1.2.3", &[]), 1i32);
        assert!(!calls(&fx).contains("package"));
    }

    #[test]
    fn live_push_needs_the_oci_gate() {
        let fx = fixture(CHART);
        let helm = fake_helm(fx.dir.path(), 0);
        assert_eq!(run(&fx, &helm, "1.2.3", &[("DX_DEPLOY_LIVE", "1")]), 1i32);
        assert_eq!(calls(&fx), "");
        let live = [
            ("DX_DEPLOY_LIVE", "1"),
            ("HELM_PUBLISH_APPROVED", "1"),
            ("OCI_API_USER", "bot"),
            ("OCI_API_TOKEN", "s3cret"),
        ];
        assert_eq!(run(&fx, &helm, "1.2.3", &live), 0i32);
        let log = calls(&fx);
        assert!(
            log.contains("login")
                && log.contains("--username bot")
                && log.contains("--password-stdin"),
            "{log}"
        );
        assert!(log.contains("registry.invalid"), "{log}");
        assert!(log.contains("s3cret"), "{log}");
        assert!(log.contains("oci://registry.invalid/charts/team"), "{log}");
        assert!(!fx.dir.path().join("out/demo-helm-home").exists());
    }

    #[cfg(unix)]
    #[test]
    fn a_failed_helm_step_stops_the_steps_after_it() {
        let live = [
            ("DX_DEPLOY_LIVE", "1"),
            ("HELM_PUBLISH_APPROVED", "1"),
            ("OCI_API_USER", "bot"),
            ("OCI_API_TOKEN", "s3cret"),
        ];
        let package = "[ \"$1\" = package ] && touch \"$4/demo-1.2.3.tgz\"; true";
        for (name, body, steps, code) in [
            ("lint", "false", 1, 1),
            ("package", "[ \"$1\" != package ]", 2, 1),
            ("no package written", "true", 2, 1),
            ("login", "[ \"$1\" != registry ]", 3, 1),
            ("push", "[ \"$1\" != push ]", 4, 1),
            ("none", "true", 4, 0),
        ] {
            let fx = fixture(CHART);
            let helm = fx.dir.path().join("helm.sh");
            let written = if name == "no package written" {
                "true"
            } else {
                package
            };
            let record = "cat > /dev/null\necho \"$HELM_REGISTRY_CONFIG\" > \"$0.registry\"";
            logging_script(&helm, &format!("{record}\n{written}\n{body}"));
            assert_eq!(run(&fx, &helm, "1.2.3", &live), code, "{name}");
            let out = fx.dir.path().join("out");
            let registry = fs::read_to_string(fx.dir.path().join("helm.sh.registry")).expect(name);
            let home = Path::new(registry.trim_end()).parent().expect(name);
            assert!(!home.starts_with(&out), "{name}: {registry}");
            assert!(!home.exists(), "{name}: {registry}");
            let expected = [
                format!("lint {}", out.join("demo-chart").display()),
                format!(
                    "package {} --destination {}",
                    out.join("demo-chart").display(),
                    out.join("demo-package").display()
                ),
                "registry login registry.invalid --username bot --password-stdin".to_owned(),
                format!(
                    "push {} oci://registry.invalid/charts/team",
                    out.join("demo-package/demo-1.2.3.tgz").display()
                ),
            ];
            assert_eq!(script_calls(&helm), expected[..steps], "{name}");
        }
    }

    #[test]
    fn live_push_refuses_a_placeholder_version() {
        let fx = fixture("name: demo\nversion: 0.0.0\n");
        let helm = fake_helm(fx.dir.path(), 0);
        let live = [
            ("DX_DEPLOY_LIVE", "1"),
            ("HELM_PUBLISH_APPROVED", "1"),
            ("OCI_API_USER", "bot"),
            ("OCI_API_TOKEN", "t"),
        ];
        assert_eq!(run(&fx, &helm, "0.0.0", &live), 1i32);
        assert_eq!(calls(&fx), "");
        assert_eq!(run(&fx, &helm, "", &live), 1i32);
        assert_eq!(calls(&fx), "");
    }

    #[test]
    fn empty_version_publishes_the_chart_yaml_version() {
        let fx = fixture(CHART);
        let helm = fake_helm(fx.dir.path(), 0);
        assert_eq!(run(&fx, &helm, "", &[]), 0i32);
        assert!(calls(&fx).contains("package"), "{}", calls(&fx));
    }

    #[test]
    fn chart_paths_cannot_escape() {
        let mut fx = fixture(CHART);
        fx.files.push(HelmFile {
            path: "../escaped.yaml".to_owned(),
            rloc: "Chart.yaml".to_owned(),
        });
        let helm = fake_helm(fx.dir.path(), 0);
        assert_eq!(run(&fx, &helm, "1.2.3", &[]), 1i32);
        assert_eq!(calls(&fx), "");
        assert!(!fx.dir.path().join("out/escaped.yaml").exists());
    }
}
