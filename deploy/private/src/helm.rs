use crate::run::{
    DeployRun, OwnerGate, PUBLISH_CHILD_ENV_KEEP, PUBLISH_TIMEOUT, deploy_build_mode, env_or_empty,
    exit_text, pages_redact, placeholder_refusal, resolve_version, scrubbed_command,
};
use crate::stage::copy_verified;
use core::error;
use core::fmt;
use dx_process::capture;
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
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::BadName { ref name } => write!(
                formatter,
                "helm_chart_deploy: Chart.yaml name \"{}\" must be lowercase letters, digits, '-' or '.'",
                name.escape_debug()
            ),
            Self::NoVersion => formatter.write_str("helm_chart_deploy: Chart.yaml has no version"),
            Self::OutsideChart { ref path } => write!(
                formatter,
                "helm_chart_deploy: chart file path \"{}\" must stay inside the chart",
                path.escape_debug()
            ),
            Self::Unresolved { ref rloc } => write!(formatter, "cannot resolve {rloc}"),
            Self::Stage { ref source } => write!(formatter, "helm_chart_deploy: {source}"),
            Self::ReadChart { ref source } => {
                write!(
                    formatter,
                    "helm_chart_deploy: cannot read Chart.yaml: {source}"
                )
            }
        }
    }
}

impl error::Error for HelmError {
    fn cause(&self) -> Option<&dyn error::Error> {
        self.source()
    }

    fn source(&self) -> Option<&(dyn error::Error + 'static)> {
        match *self {
            Self::Stage { ref source } | Self::ReadChart { ref source } => Some(source),
            Self::BadName { name: _ }
            | Self::NoVersion
            | Self::OutsideChart { path: _ }
            | Self::Unresolved { rloc: _ } => None,
        }
    }
}

struct Helm {
    home: PathBuf,
    program: PathBuf,
    secret: String,
}

impl Helm {
    fn command(&self) -> process::Command {
        let home = |name: &str| self.home.join(name).to_string_lossy().into_owned();
        let env = [
            ("HELM_CACHE_HOME", home("cache")),
            ("HELM_CONFIG_HOME", home("config")),
            ("HELM_DATA_HOME", home("data")),
            ("HELM_REGISTRY_CONFIG", home("registry.json")),
        ];
        let extra: Vec<(&str, &str)> = env.iter().map(|pair| (pair.0, pair.1.as_str())).collect();
        scrubbed_command(&self.program, &[PUBLISH_CHILD_ENV_KEEP], &extra)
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
    if let Some(error) = placeholder_refusal("helm_chart_deploy", version) {
        drop(writeln!(io::stderr(), "{error}"));
        return Err(1);
    }
    match HELM_GATE.authorize(var) {
        Ok(secrets) => Ok(Some((
            secrets.get("OCI_API_USER").to_owned(),
            secrets.get("OCI_API_TOKEN").to_owned(),
        ))),
        Err(error) => {
            drop(writeln!(io::stderr(), "{error}"));
            Err(1)
        }
    }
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
    var: &dyn Fn(&str) -> String,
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
    let creds = match helm_credentials(var, &version) {
        Ok(creds) => creds,
        Err(code) => return code,
    };
    let helm = Helm {
        program,
        home: outdir.join(format!("{name}-helm-home")),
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
            deploy_build_mode()
        ));
        drop(writeln!(io::stdout(), "  package: {}", package.display()));
        return 0;
    };
    let pushed = helm_push(&helm, launch, &package, &user, &token);
    dx_atomic_fs::discard_dir(&helm.home);
    i32::from(!pushed)
}

pub(crate) fn helm_main(launch: &HelmLaunch<'_>, argv: &[String]) -> i32 {
    let Some(run) = DeployRun::start(
        "helm_chart_deploy",
        "the chart is exactly the files pinned at analysis time",
        argv,
    ) else {
        return 1;
    };
    helm_main_with(
        launch,
        run.outdir(),
        &|rloc| run.resolve(rloc),
        &env_or_empty,
    )
}

#[cfg(test)]
#[cfg(unix)]
mod tests {
    use super::*;
    use crate::test_support::scratch_dir;

    const CHART: &str = "apiVersion: v2\nname: demo\nversion: \"1.2.3\" # release\n";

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
        let path = dir.join("helm");
        let log = dir.join("calls.txt");
        let script = format!(
            "#!/bin/sh\nprintf '%s\\n' \"$*\" >> '{log}'\nif [ \"$1\" = package ]; then : > \"$4/demo-1.2.3.tgz\"; fi\nif [ \"$2\" = login ]; then cat >> '{log}'; fi\n[ \"$1\" = lint ] && exit {exit}\nexit 0\n",
            log = log.display()
        );
        dx_testing::executable_script(&path, &script);
        path
    }

    struct Fixture {
        dir: tempfile::TempDir,
        files: Vec<HelmFile>,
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
        let var = |key: &str| {
            env.iter()
                .find(|pair| pair.0 == key)
                .map_or(String::new(), |pair| pair.1.to_owned())
        };
        helm_main_with(&launch, &fx.dir.path().join("out"), &resolve, &var)
    }

    fn calls(fx: &Fixture) -> String {
        fs::read_to_string(fx.dir.path().join("calls.txt")).unwrap_or_default()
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
        fx.files[0].path = "../Chart.yaml".to_owned();
        let helm = fake_helm(fx.dir.path(), 0);
        assert_eq!(run(&fx, &helm, "1.2.3", &[]), 1i32);
    }
}
