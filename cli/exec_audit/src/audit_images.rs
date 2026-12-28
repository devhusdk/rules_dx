use super::audit_accept::VulnCandidate;
use super::audit_thresholds::severity_for_level;
use dx_audit::exception::{ExceptionTarget, RiskException, SecurityPolicy};
use dx_audit::image_scan;
use dx_audit::image_scan::{IMAGE_SET, ImageFinding, SEVERITIES, covers, parse_report, trivy_args};
use dx_audit::vuln::{AdvisoryKind, normalize_level};
use dx_error::DxError;
use dx_error::code::ErrorCode;
use dx_exec_core::common;
use dx_exec_reports::pinned_tool::{PinnedTool, PinnedToolError, QueryBazel, resolve_pinned};
use dx_module_bazel::workspace_label;
use dx_output::{DiagnosticEvent, Severity, Threshold};
use dx_path::pattern::pattern_covers;
use dx_plan::plan;
use dx_plan::resolve;
use dx_plan::resolve::exclude;
use dx_process::ChildStatus;
use dx_tool_resolve::Bazel as _;
use std::fs;
use std::path::{Path, PathBuf};

#[cfg(test)]
#[path = "audit_images_tests.rs"]
mod tests;

const TRIVY_VAR: &str = "DX_TRIVY_BIN";

const CONFIG_KIND: &str = "_oci_config";
const IMAGE_GROUP: &str = "--output_groups=dx_oci_image";

pub(super) struct ImagesInputs<'input> {
    pub advisory_base: Option<&'input str>,
    pub bazel: &'input QueryBazel<'input>,
    pub bazel_options: &'input [String],
    pub exceptions: &'input [&'input RiskException],
    pub excludes: &'input [String],
    pub fail_on: Threshold,
    pub nonce: u64,
    pub offline: bool,
    pub pid: u32,
    pub policy: &'input SecurityPolicy,
    pub runner: &'input dyn dx_process::Runner,
    pub scopes: &'input [String],
    pub temp_dir: &'input Path,
    pub workspace: &'input Path,
}

#[derive(Default)]
pub(super) struct ImagesResult {
    pub candidates: Vec<VulnCandidate>,
    pub diagnostics: Vec<DiagnosticEvent>,
    pub excluded: Vec<String>,
    pub failing: usize,
    pub incomplete: Option<DxError>,
    pub rows: Vec<String>,
}

pub(super) fn run_images(inputs: &ImagesInputs<'_>) -> ImagesResult {
    let mut result = ImagesResult::default();
    let configs = match image_configs(inputs) {
        Ok(configs) => configs,
        Err(error) => {
            result.incomplete = Some(error);
            return result;
        }
    };
    let (configs, excluded): (Vec<String>, Vec<String>) = configs
        .into_iter()
        .partition(|config| is_asked_for(inputs, config));
    result.excluded = excluded
        .iter()
        .map(|config| image_of(config).to_owned())
        .collect();
    if configs.is_empty() {
        return result;
    }
    if let Err(error) = build_images(inputs, &configs) {
        result.incomplete = Some(error);
        return result;
    }
    let trivy_label = match workspace_label(inputs.workspace, dx_families::TRIVY) {
        Ok(label) => label,
        Err(error) => {
            result.incomplete = Some(error.with_context("image scanner unavailable"));
            return result;
        }
    };
    let tool = PinnedTool {
        var: TRIVY_VAR,
        label: &trivy_label,
    };
    let trivy = match resolve_pinned(inputs.runner, inputs.bazel, &tool, inputs.offline) {
        Ok(path) => path,
        Err(PinnedToolError::Invalid) => {
            result.incomplete = Some(DxError::failure(format!(
                "image scanner unavailable: {TRIVY_VAR} must be an absolute path to the pinned {trivy_label}"
            )));
            return result;
        }
        Err(PinnedToolError::Unresolved { detail }) => {
            result.incomplete = Some(DxError::failure(format!(
                "image scanner unavailable: could not resolve {trivy_label} through Bazel ({detail})"
            )));
            return result;
        }
    };
    let scanner = match Scanner::prepare(inputs, &trivy) {
        Ok(scanner) => scanner,
        Err(error) => {
            result.incomplete = Some(DxError::failure(format!("failed to scan images: {error}")));
            return result;
        }
    };
    for config in &configs {
        let label = image_of(config);
        match scanner.scan(inputs, config) {
            Ok(findings) => report_image(inputs, label, findings, &mut result),
            Err(error) => {
                if result.incomplete.is_none() {
                    result.incomplete = Some(DxError::failure(format!(
                        "failed to scan image {label}: {error}"
                    )));
                }
            }
        }
    }
    result
}

fn image_of(config: &str) -> &str {
    config.strip_suffix("_config").unwrap_or(config)
}

fn is_asked_for(inputs: &ImagesInputs<'_>, config: &str) -> bool {
    !exclude::covered(inputs.excludes, config)
        || inputs.scopes.iter().any(|scope| {
            exclude::covered(inputs.excludes, scope)
                && [config, image_of(config)]
                    .iter()
                    .any(|label| pattern_covers(scope, label))
        })
}

fn image_configs(inputs: &ImagesInputs<'_>) -> Result<Vec<String>, DxError> {
    if inputs.scopes.is_empty() {
        return Ok(Vec::new());
    }
    let mut scope = format!("set({})", resolve::quote_set(inputs.scopes));
    let named: Vec<String> = inputs
        .scopes
        .iter()
        .filter(|entry| !resolve::is_pattern(entry))
        .cloned()
        .collect();
    if !named.is_empty() {
        scope = format!(
            "{scope} + labels(config, set({}))",
            resolve::quote_set(&named)
        );
    }
    let expression = format!("kind(\"{CONFIG_KIND}\", {scope})");
    resolve::run_label_query_file(
        &expression,
        &expression,
        inputs.workspace,
        inputs.bazel.query_runner,
        inputs.bazel.startup,
    )
    .map_err(|error| DxError::failure(format!("failed to find images: {error}")))
}

fn build_images(inputs: &ImagesInputs<'_>, configs: &[String]) -> Result<(), DxError> {
    let mut required = vec![IMAGE_GROUP.to_owned()];
    if inputs.offline {
        required.push("--repository_disable_download".to_owned());
    }
    let argv = plan::bazel_argv(
        "build",
        inputs.bazel_options,
        &required,
        &[],
        configs,
        inputs.bazel.startup,
    )
    .map_err(|error| DxError::failure(format!("failed to plan the image build: {error}")))?;
    let status = inputs
        .runner
        .run(&argv, inputs.workspace, &[])
        .map_err(|error| DxError::infra(format!("failed to build images: {error}")))?;
    match status.code {
        Some(0) => Ok(()),
        code => Err(DxError::failure(format!(
            "failed to build images: bazel build exited with {}",
            code.map_or_else(|| "a signal".to_owned(), |value| value.to_string())
        ))),
    }
}

const UNSCORED: &str = "UNKNOWN";

fn run_trivy(
    inputs: &ImagesInputs<'_>,
    argv: &[String],
    folder: &Path,
) -> Result<ChildStatus, DxError> {
    let host = common::windows_env();
    let network = common::network_env();
    let env: Vec<(&str, &str)> = network
        .iter()
        .map(|pair| (pair.0.as_str(), pair.1.as_str()))
        .chain(host.iter().map(|pair| (pair.0, pair.1.as_str())))
        .collect();
    inputs
        .runner
        .run_hermetic(argv, folder, &env)
        .map_err(|error| DxError::infra(format!("cannot run trivy: {error}")))
}

struct Scanner<'trivy> {
    cache: Option<PathBuf>,
    root: PathBuf,
    severities: String,
    trivy: &'trivy Path,
}

impl<'trivy> Scanner<'trivy> {
    fn prepare(inputs: &ImagesInputs<'_>, trivy: &'trivy Path) -> Result<Self, DxError> {
        let root = inputs
            .bazel
            .execution_root()
            .map_err(|error| DxError::infra(error.to_string()))?;
        let download = |stage: &Path| -> Result<(), DxError> {
            let mut argv = vec![trivy.to_string_lossy().into_owned()];
            argv.extend(
                image_scan::trivy_download_args(stage)
                    .iter()
                    .map(|arg| arg.to_string_lossy().into_owned()),
            );
            let status = run_trivy(inputs, &argv, inputs.workspace)?;
            if status.code == Some(0i32) {
                Ok(())
            } else {
                Err(DxError::infra(format!(
                    "{}: trivy could not download its database (exit {:?})",
                    ErrorCode::AdvisoryRefreshFailed.name(),
                    status.code
                )))
            }
        };
        let cache = image_scan::trivy_cache(
            Some(inputs.workspace),
            inputs.offline,
            &|| image_scan::trivy_database_version(inputs.advisory_base),
            &download,
        )?;
        Ok(Self {
            cache,
            root: PathBuf::from(root),
            severities: std::iter::once(UNSCORED)
                .chain(SEVERITIES)
                .collect::<Vec<_>>()
                .join(","),
            trivy,
        })
    }

    fn scan(&self, inputs: &ImagesInputs<'_>, config: &str) -> Result<Vec<ImageFinding>, DxError> {
        let files = inputs
            .bazel
            .cquery_files(config, &[IMAGE_GROUP.to_owned()])
            .map_err(|error| DxError::infra(error.to_string()))?;
        let image = files
            .lines()
            .map(str::trim)
            .find(|line| !line.is_empty())
            .ok_or_else(|| DxError::failure("the image output group is empty"))?;
        let built = self.root.join(image);
        let name = format!(
            "audit-trivy-{}-{}-{}",
            inputs.pid,
            inputs.nonce,
            config.replace(['/', ':', '@'], "_")
        );
        let report = inputs.temp_dir.join(format!("{name}.json"));
        let layout = inputs.temp_dir.join(&name);
        if !built.is_dir() {
            return self.scan_input(inputs, inputs.workspace, &built, &report);
        }
        let findings = dx_tool_sys::tree::copy(&built, &layout)
            .map_err(|error| DxError::from_io(format!("image layout: {error}"), &error))
            .and_then(|()| self.scan_input(inputs, inputs.temp_dir, Path::new(&name), &report));
        dx_atomic_fs::discard_dir(&layout);
        findings
    }

    fn scan_input(
        &self,
        inputs: &ImagesInputs<'_>,
        folder: &Path,
        image: &Path,
        report: &Path,
    ) -> Result<Vec<ImageFinding>, DxError> {
        let mut argv = vec![self.trivy.to_string_lossy().into_owned()];
        argv.extend(
            trivy_args(image, &self.severities, self.cache.as_deref(), Some(report))
                .iter()
                .map(|arg| arg.to_string_lossy().into_owned()),
        );
        let status = run_trivy(inputs, &argv, folder)?;
        let text = fs::read_to_string(report);
        dx_atomic_fs::discard_file(report);
        if status.code != Some(0i32) {
            return Err(DxError::failure(format!(
                "trivy exited with {:?}",
                status.code
            )));
        }
        parse_report(
            &text.map_err(|error| DxError::from_io(format!("trivy report: {error}"), &error))?,
        )
    }
}

fn image_severity(trivy: &str, policy: &SecurityPolicy) -> Severity {
    if !policy.fails_on(AdvisoryKind::Vulnerability) {
        return Severity::Info;
    }
    severity_for_level(normalize_level(trivy))
}

fn report_image(
    inputs: &ImagesInputs<'_>,
    label: &str,
    findings: Vec<ImageFinding>,
    result: &mut ImagesResult,
) {
    let mut counts = [0usize; 5];
    for found in findings {
        result.candidates.push(VulnCandidate {
            advisory: found.id.clone(),
            package: found.package.clone(),
            target: ExceptionTarget::Path(label.to_owned()),
            lock_set: IMAGE_SET.to_owned(),
            version: found.installed.clone(),
        });
        if inputs
            .exceptions
            .iter()
            .any(|exception| covers(exception, Some(label), &found))
        {
            continue;
        }
        if let Some(count) = ["CRITICAL", "HIGH", "MEDIUM", "LOW", UNSCORED]
            .iter()
            .position(|name| *name == found.severity)
            .and_then(|at| counts.get_mut(at))
        {
            *count = count.saturating_add(1);
        }
        let severity = image_severity(&found.severity, inputs.policy);
        if dx_output::meets_threshold(severity, inputs.fail_on)
            && inputs.policy.fails_on(AdvisoryKind::Vulnerability)
        {
            result.failing = result.failing.saturating_add(1);
        }
        let fixed: Vec<String> = found
            .fixed
            .split(',')
            .map(str::trim)
            .filter(|version| !version.is_empty())
            .map(str::to_owned)
            .collect();
        let fix_text = if fixed.is_empty() {
            "no fixed version available".to_owned()
        } else {
            format!("fixed in {}", fixed.join(", "))
        };
        result.diagnostics.push(DiagnosticEvent {
            package: crate::audit_locks::package_ref(
                &found.package,
                &found.installed,
                Some(fixed),
                None,
            ),
            rule: Some(format!("trivy/{}", found.id)),
            ..DiagnosticEvent::new(
                severity,
                "trivy",
                format!(
                    "{}@{} in image {label} vulnerable to {} (severity {}; {fix_text})",
                    found.package, found.installed, found.id, found.severity
                ),
            )
        });
    }
    let [critical, high, medium, low, unscored] = counts;
    result.rows.push(format!(
        "image {label}: {critical} critical, {high} high, {medium} medium, {low} low, {unscored} unscored"
    ));
}
