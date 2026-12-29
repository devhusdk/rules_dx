use dx_adopt::SourceTree;
use dx_atomic_fs::path_io::read_to_string_if_exists;
use dx_audit::backend;
use dx_audit::backend::BackendPlan;
use dx_audit::secrets;
use dx_audit::secrets::CONFIG_FILE_NAME;
use dx_audit::secrets::SecretFinding;
use dx_env_vars::GITLEAKS_BIN;
use dx_error::{DxError, Location};
use dx_module_bazel::workspace_label;
use dx_output::DiagnosticEvent;
use dx_output::Severity;
use dx_path::pattern::recursive_dir;
use dx_plan::resolve::QueryRunner;
use dx_plan::resolve::exclude;
use dx_process_core::capture;
use std::fs;
use std::io;
use std::path;
use std::path::Path;
use std::path::PathBuf;

pub(crate) type SecretsOutcome = (Vec<SecretFinding>, Option<DxError>, Vec<DiagnosticEvent>);

fn gitleaks_path(
    runner: &dyn dx_process::Runner,
    bazel: &dyn dx_tool_resolve::Bazel,
    workspace: &Path,
    offline: bool,
) -> Result<PathBuf, DxError> {
    use dx_audit::secrets::{TOOL_LABEL, resolve_command};
    use dx_exec_reports::pinned_tool::{PinnedTool, PinnedToolError, resolve_pinned};
    let label = workspace_label(workspace, TOOL_LABEL)
        .map_err(|error| error.with_context("secrets auditor unavailable"))?;
    let tool = PinnedTool {
        var: GITLEAKS_BIN,
        label: &label,
    };
    resolve_pinned(runner, bazel, &tool, offline).map_err(|error| match error {
        PinnedToolError::Invalid => DxError::failure(format!(
            "secrets auditor unavailable: {GITLEAKS_BIN} must be an absolute path to the pinned {label} artifact; ambient PATH lookup is rejected; set it with: {}",
            resolve_command(&label)
        )),
        PinnedToolError::Unresolved { detail } => DxError::failure(format!(
            "secrets auditor unavailable: could not resolve {label} through Bazel ({detail}); ambient PATH lookup is rejected; set {GITLEAKS_BIN} with: {}",
            resolve_command(&label)
        )),
    })
}

#[inline]
#[must_use]
pub fn excluded_dirs(excludes: &[String]) -> Vec<String> {
    excludes
        .iter()
        .filter_map(|pattern| recursive_dir(pattern))
        .map(|dir| format!("{dir}/"))
        .collect()
}

pub(crate) fn ignored_paths(query_runner: &dyn QueryRunner, workspace: &Path) -> Vec<String> {
    let mut argv = vec![capture::git_program().to_string_lossy().into_owned()];
    argv.extend(secrets::IGNORED_QUERY.iter().map(ToString::to_string));
    match query_runner.run_query(&argv, workspace) {
        Ok(result) if result.code == Some(0i32) => secrets::parse_ignored(&result.stdout),
        _ => Vec::new(),
    }
}

fn scoped_secrets_config(
    workspace: &Path,
    query_runner: &dyn QueryRunner,
    temp_dir: &Path,
    pid: u32,
    nonce: u64,
) -> Result<String, DxError> {
    use dx_audit::secrets::{ignored_path_patterns, scoped_config};
    let mut ignored = ignored_paths(query_runner, workspace);
    let excludes = exclude::load(&SourceTree::changing(workspace)).map_err(|error| {
        DxError::failure(error.to_string()).with_location(error.location().cloned())
    })?;
    ignored.extend(excluded_dirs(&excludes));
    let patterns = ignored_path_patterns(&ignored);
    let in_config = |error: DxError| error.with_location(Some(Location::new(CONFIG_FILE_NAME)));
    let user = read_to_string_if_exists(&workspace.join(CONFIG_FILE_NAME))
        .map_err(io::Error::from)
        .map_err(|error| in_config(DxError::from_io(error.to_string(), &error)))?;
    let text = scoped_config(user.as_deref(), &patterns).map_err(in_config)?;
    let path = temp_dir.join(format!("audit-gitleaks-{pid}-{nonce}.toml"));
    dx_atomic_fs::write_scratch(&path, text.as_bytes()).map_err(|error| {
        DxError::from_io(
            format!("failed to write secrets scan config: {error}"),
            &error,
        )
    })?;
    let absolute = path::absolute(&path).unwrap_or(path);
    Ok(absolute.to_string_lossy().into_owned())
}

pub struct SecretsScan<'input> {
    pub bazel: &'input dyn dx_tool_resolve::Bazel,
    pub nonce: u64,
    pub offline: bool,
    pub pid: u32,
    pub query_runner: &'input dyn QueryRunner,
    pub runner: &'input dyn dx_process::Runner,
    pub temp_dir: &'input Path,
    pub workspace: &'input Path,
}

impl core::fmt::Debug for SecretsScan<'_> {
    #[inline]
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("SecretsScan")
            .field("nonce", &self.nonce)
            .field("offline", &self.offline)
            .field("pid", &self.pid)
            .field("workspace", &self.workspace)
            .finish_non_exhaustive()
    }
}

#[inline]
pub fn run_secrets(
    scan: &SecretsScan<'_>,
) -> (Vec<SecretFinding>, Option<DxError>, Vec<DiagnosticEvent>) {
    let SecretsScan {
        bazel,
        nonce,
        offline,
        pid,
        query_runner,
        runner,
        temp_dir,
        workspace,
    } = *scan;
    let report_file: PathBuf = temp_dir.join(format!("audit-gitleaks-{pid}-{nonce}.sarif"));
    let report_arg = report_file.to_string_lossy().into_owned();
    let committed = workspace
        .join(CONFIG_FILE_NAME)
        .is_file()
        .then_some(CONFIG_FILE_NAME);
    let trust_warning: Vec<DiagnosticEvent> = committed.as_ref().map_or_else(Vec::new, |path| {
            let message = format!(
                "using committed config '{path}' without a hash pin; review it before trusting this scan"
            );
            vec![DiagnosticEvent {
                path: Some(path.to_string()),
                ..DiagnosticEvent::new(Severity::Warning, "gitleaks", message)
            }]
        });
    let tool_path = match gitleaks_path(runner, bazel, workspace, offline) {
        Ok(path) => path.to_string_lossy().into_owned(),
        Err(error) => return (Vec::new(), Some(error), Vec::new()),
    };
    let scoped = match scoped_secrets_config(workspace, query_runner, temp_dir, pid, nonce) {
        Ok(scoped) => scoped,
        Err(error) => return (Vec::new(), Some(error), Vec::new()),
    };
    let config = Some(scoped.as_str());
    let temp_arg = temp_dir.to_string_lossy().into_owned();
    let plan = match backend::plan_secrets(&tool_path, &report_arg, config, &temp_arg, offline) {
        Ok(BackendPlan { argv, env }) => (argv, env),
        Err(error) => {
            return (
                Vec::new(),
                Some(DxError::failure(format!(
                    "failed to plan secrets audit: {error}"
                ))),
                Vec::new(),
            );
        }
    };
    let (argv, extra) = plan;
    let env_refs: Vec<(&str, &str)> = extra
        .iter()
        .map(|pair| (pair.0.as_str(), pair.1.as_str()))
        .collect();
    let status = match runner.run_hermetic(&argv, workspace, &env_refs) {
        Err(error) => {
            return (
                Vec::new(),
                Some(DxError::infra(format!(
                    "failed to launch secrets auditor: {error}"
                ))),
                Vec::new(),
            );
        }
        Ok(status) => status,
    };
    let sarif = fs::read_to_string(&report_file);
    secrets_outcome(status.code, &report_file, sarif, trust_warning)
}

fn finding_diagnostics(
    findings: &[SecretFinding],
    trust_warning: Vec<DiagnosticEvent>,
) -> Vec<DiagnosticEvent> {
    let mut diagnostics: Vec<DiagnosticEvent> = findings
        .iter()
        .map(|finding| DiagnosticEvent {
            rule: Some(finding.rule.clone()),
            path: finding.path.clone(),
            ..DiagnosticEvent::new(
                Severity::Error,
                "gitleaks",
                format!("{}: {}", finding.rule, finding.message),
            )
        })
        .collect();
    diagnostics.extend(trust_warning);
    diagnostics
}

fn secrets_outcome(
    code: Option<i32>,
    report: &Path,
    sarif: io::Result<String>,
    trust_warning: Vec<DiagnosticEvent>,
) -> SecretsOutcome {
    let incomplete = |message: String| -> SecretsOutcome {
        (Vec::new(), Some(DxError::failure(message)), Vec::new())
    };
    let status = match code {
        Some(status @ 0..=2) => status,
        Some(other) => return incomplete(format!("secrets auditor exited {other}")),
        None => return incomplete("secrets auditor terminated by signal".to_owned()),
    };
    let text = match sarif {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return incomplete(format!(
                "secrets auditor exited {status} without a SARIF report at {}",
                report.display()
            ));
        }
        Err(error) => {
            return incomplete(format!(
                "cannot read the gitleaks SARIF report {}: {error}",
                report.display()
            ));
        }
    };
    let findings = match secrets::triage_sarif(&text) {
        Ok(findings) => findings,
        Err(detail) => return incomplete(format!("invalid gitleaks SARIF: {detail}")),
    };
    if findings.is_empty() {
        let message = (status != 0i32).then(|| {
            DxError::failure(format!(
                "secrets auditor exited {status} with no SARIF results"
            ))
        });
        return (Vec::new(), message, trust_warning);
    }
    let diagnostics = finding_diagnostics(&findings, trust_warning);
    (findings, None, diagnostics)
}
