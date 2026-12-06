use crate::secrets::{
    CONFIG_FLAG, EXIT_CODE_FLAG, IGNORE_PATH_FLAG, REDACT_FLAG, REPORT_FORMAT_FLAG,
    REPORT_PATH_FLAG, SARIF_FORMAT,
};
use std::path::Path;

pub(crate) const SECRETS_SUBCOMMAND: &str = "detect";

pub(crate) const NO_GIT_FLAG: &str = "--no-git";

pub(crate) const SOURCE_FLAG: &str = "--source";

pub(crate) const WORKSPACE_SOURCE: &str = ".";

pub(crate) const SECRETS_ERROR_EXIT: &str = "2";

#[derive(Clone, Debug, Eq, PartialEq)]
/// The backend plan type.
pub struct BackendPlan {
    /// The argv.
    pub argv: Vec<String>,
    /// The env.
    pub env: Vec<(String, String)>,
}

#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
/// The backend error enum.
#[non_exhaustive]
pub enum BackendError {
    #[error("audit backend needs an explicit report destination")]
    /// The missing report path variant.
    MissingReportPath,
    #[error("audit backend needs an explicit temp directory for the hermetic environment")]
    /// The missing temp dir variant.
    MissingTempDir,
    #[error("audit backend needs an explicit hermetic gitleaks binary path")]
    /// The missing tool variant.
    MissingTool,
    #[error("audit backend needs an absolute gitleaks binary path, got {tool:?}")]
    /// The non absolute tool variant.
    NonAbsoluteTool {
        /// The tool.
        tool: String,
    },
}

impl From<BackendError> for dx_error::DxError {
    #[inline]
    fn from(error: BackendError) -> Self {
        Self::failure(error.to_string())
    }
}

/// Plan secrets.
#[inline]
pub fn plan_secrets(
    tool: &str,
    report_path: &str,
    config: Option<&str>,
    temp_dir: &str,
    offline: bool,
) -> Result<BackendPlan, BackendError> {
    let _: bool = offline;
    if tool.trim().is_empty() {
        return Err(BackendError::MissingTool);
    }
    if !Path::new(tool).is_absolute() {
        return Err(BackendError::NonAbsoluteTool {
            tool: tool.to_owned(),
        });
    }
    if report_path.trim().is_empty() {
        return Err(BackendError::MissingReportPath);
    }
    if temp_dir.trim().is_empty() {
        return Err(BackendError::MissingTempDir);
    }
    let mut argv = vec![
        tool.to_owned(),
        SECRETS_SUBCOMMAND.to_owned(),
        NO_GIT_FLAG.to_owned(),
        SOURCE_FLAG.to_owned(),
        WORKSPACE_SOURCE.to_owned(),
        REPORT_FORMAT_FLAG.to_owned(),
        SARIF_FORMAT.to_owned(),
        REPORT_PATH_FLAG.to_owned(),
        report_path.to_owned(),
        REDACT_FLAG.to_owned(),
        EXIT_CODE_FLAG.to_owned(),
        SECRETS_ERROR_EXIT.to_owned(),
    ];
    if let Some(config_path) = config
        && !config_path.trim().is_empty()
    {
        argv.push(CONFIG_FLAG.to_owned());
        argv.push(config_path.to_owned());
    }
    argv.push(IGNORE_PATH_FLAG.to_owned());
    argv.push(
        Path::new(temp_dir)
            .join("no-gitleaksignore")
            .to_string_lossy()
            .into_owned(),
    );
    Ok(BackendPlan {
        argv,
        env: vec![("TMPDIR".to_owned(), temp_dir.to_owned())],
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hermetic_gitleaks() -> String {
        if cfg!(windows) {
            r"C:\hermetic\gitleaks.exe".to_owned()
        } else {
            "/hermetic/gitleaks".to_owned()
        }
    }

    #[test]
    fn secrets_plan_pins_gitleaks_sarif_redact_and_exit_split() {
        let plan = plan_secrets(
            &hermetic_gitleaks(),
            "out/gitleaks.sarif",
            None,
            "/tmp/dx",
            false,
        )
        .expect("plans");
        assert_eq!(plan.argv[0], hermetic_gitleaks());
        assert!(plan.argv.contains(&"detect".to_owned()));
        assert!(plan.argv.contains(&"--no-git".to_owned()));
        assert!(plan.argv.contains(&"--source".to_owned()));
        assert!(plan.argv.contains(&".".to_owned()));
        assert!(plan.argv.contains(&"--report-format".to_owned()));
        assert!(plan.argv.contains(&"sarif".to_owned()));
        assert!(plan.argv.contains(&"--report-path".to_owned()));
        assert!(plan.argv.contains(&"out/gitleaks.sarif".to_owned()));
        assert!(plan.argv.contains(&"--redact".to_owned()));
        assert!(plan.argv.contains(&"--exit-code".to_owned()));
        assert!(plan.argv.contains(&"2".to_owned()));
        assert!(!plan.argv.contains(&"--config".to_owned()));
        assert_eq!(plan.env, vec![("TMPDIR".to_owned(), "/tmp/dx".to_owned())]);
        assert!(!plan.env.iter().any(|entry| {
            let key = &entry.0;
            key == "PATH"
        }));
    }

    #[test]
    fn secrets_plan_carries_explicit_config() {
        let plan = plan_secrets(
            &hermetic_gitleaks(),
            "out.sarif",
            Some(".gitleaks.toml"),
            "/tmp/dx",
            false,
        )
        .expect("plans");
        assert!(plan.argv.contains(&"--config".to_owned()));
        assert!(plan.argv.contains(&".gitleaks.toml".to_owned()));
    }

    #[test]
    fn secrets_plan_rejects_empty_report_path() {
        assert_eq!(
            plan_secrets(&hermetic_gitleaks(), "  ", None, "/tmp/dx", false),
            Err(BackendError::MissingReportPath)
        );
    }

    #[test]
    fn secrets_plan_rejects_bare_and_relative_tools() {
        assert_eq!(
            plan_secrets("", "out.sarif", None, "/tmp/dx", false),
            Err(BackendError::MissingTool)
        );
        assert_eq!(
            plan_secrets("gitleaks", "out.sarif", None, "/tmp/dx", false),
            Err(BackendError::NonAbsoluteTool {
                tool: "gitleaks".to_owned()
            })
        );
        assert_eq!(
            plan_secrets("tools/gitleaks", "out.sarif", None, "/tmp/dx", false),
            Err(BackendError::NonAbsoluteTool {
                tool: "tools/gitleaks".to_owned()
            })
        );
        assert_eq!(
            plan_secrets(&hermetic_gitleaks(), "out.sarif", None, "  ", false),
            Err(BackendError::MissingTempDir)
        );
    }

    #[test]
    fn secrets_plan_env_is_sanitized_tmpdir_only() {
        let plan = plan_secrets(
            &hermetic_gitleaks(),
            "out.sarif",
            None,
            "/tmp/dx-run",
            false,
        )
        .expect("plans");
        assert_eq!(
            plan.env,
            vec![("TMPDIR".to_owned(), "/tmp/dx-run".to_owned())]
        );
        assert!(!plan.env.iter().any(|entry| {
            let key = &entry.0;
            key == "PATH"
        }));
    }

    #[test]
    fn frozen_spellings() {
        assert_eq!(SECRETS_SUBCOMMAND, "detect");
        assert_eq!(NO_GIT_FLAG, "--no-git");
        assert_eq!(SOURCE_FLAG, "--source");
        assert_eq!(WORKSPACE_SOURCE, ".");
        assert_eq!(SECRETS_ERROR_EXIT, "2");
    }

    #[test]
    fn secrets_plan_is_cache_only_identical_offline() {
        let online = plan_secrets(&hermetic_gitleaks(), "out.sarif", None, "/tmp/dx", false)
            .expect("online plans");
        let offline = plan_secrets(&hermetic_gitleaks(), "out.sarif", None, "/tmp/dx", true)
            .expect("offline plans");
        assert_eq!(online, offline);
        let online_configed = plan_secrets(
            &hermetic_gitleaks(),
            "out.sarif",
            Some(".gitleaks.toml"),
            "/tmp/dx",
            false,
        )
        .expect("online configed");
        let offline_configed = plan_secrets(
            &hermetic_gitleaks(),
            "out.sarif",
            Some(".gitleaks.toml"),
            "/tmp/dx",
            true,
        )
        .expect("offline configed");
        assert_eq!(online_configed, offline_configed);
    }

    #[test]
    fn backend_errors_map_to_failure() {
        let errors = [
            BackendError::MissingReportPath,
            BackendError::MissingTool,
            BackendError::NonAbsoluteTool {
                tool: "gitleaks".to_owned(),
            },
            BackendError::MissingTempDir,
        ];
        for error in errors {
            let message = error.to_string();
            let mapped = dx_error::DxError::from(error);
            assert_eq!(mapped.kind(), dx_error::ErrorKind::Failure);
            assert_eq!(mapped.message(), message);
        }
    }
}
