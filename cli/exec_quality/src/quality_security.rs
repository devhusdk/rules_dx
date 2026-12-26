use dx_audit::exception::{Scanner, live_exceptions_for_scanner};
use dx_exec_core::audit_policy;
use dx_output::{DiagnosticEvent, Severity};
use dx_path::posix_str;
use std::path::Path;

const SCANNERS: [Scanner; 2] = [Scanner::TrivyConfig, Scanner::TrivyImageConfig];

pub(crate) fn drop_excepted_findings(
    workspace: &Path,
    audit_today: Option<&str>,
    status: &mut Vec<DiagnosticEvent>,
) {
    if !status.iter().any(|diagnostic| {
        SCANNERS
            .iter()
            .any(|scanner| scanner.name() == diagnostic.tool)
    }) {
        return;
    }
    let policy = match audit_policy::load_security_policy(workspace) {
        Ok(policy) => policy,
        Err(error) => {
            status.push(DiagnosticEvent {
                path: Some("security.toml".to_owned()),
                ..DiagnosticEvent::new(
                    Severity::Error,
                    Scanner::TrivyConfig.name(),
                    error.to_string(),
                )
            });
            return;
        }
    };
    let today = audit_policy::today_utc(audit_today);
    let live = SCANNERS.map(|scanner| {
        (
            scanner,
            live_exceptions_for_scanner(&policy, scanner, &today),
        )
    });
    status.retain(|diagnostic| {
        let Some((_, exceptions)) = live.iter().find(|entry| entry.0.name() == diagnostic.tool)
        else {
            return true;
        };
        let path = posix_str(diagnostic.path.as_deref().unwrap_or(""));
        !exceptions.iter().any(|exception| {
            exception.versions.trim() == "*"
                && diagnostic.rule.as_deref() == Some(exception.advisory.as_str())
                && (exception.package == "*" || exception.package == path)
        })
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    const TOOL: &str = Scanner::TrivyConfig.name();
    const TODAY: Option<&str> = Some("2026-11-06");

    fn finding(tool: &str, rule: &str, path: &str) -> DiagnosticEvent {
        DiagnosticEvent {
            rule: Some(rule.to_owned()),
            path: Some(path.to_owned()),
            ..DiagnosticEvent::new(Severity::Error, tool, "m")
        }
    }

    fn exception(
        advisory: &str,
        package: &str,
        scanner: &str,
        versions: &str,
        expires: &str,
    ) -> String {
        format!(
            "[[exception]]\nadvisory = \"{advisory}\"\npackage = \"{package}\"\nscanner = \"{scanner}\"\nversions = \"{versions}\"\nreason = \"accepted\"\nexpires = \"{expires}\"\n"
        )
    }

    fn run(security_toml: Option<&str>, findings: Vec<DiagnosticEvent>) -> Vec<DiagnosticEvent> {
        let workspace = dx_test_scratch::tempdir("dx-exec-quality-");
        if let Some(text) = security_toml {
            fs::write(workspace.path().join("security.toml"), text).expect("write");
        }
        let mut status = findings;
        drop_excepted_findings(workspace.path(), TODAY, &mut status);
        status
    }

    fn sample() -> Vec<DiagnosticEvent> {
        vec![finding(TOOL, "DS-0002", "app/Dockerfile")]
    }

    #[test]
    fn matching_exception_drops_the_finding() {
        let text = exception("DS-0002", "app/Dockerfile", TOOL, "*", "2027-01-01");
        assert!(
            run(Some(&text), sample()).is_empty(),
            "{:?}",
            run(Some(&text), sample())
        );
    }

    #[test]
    fn star_package_covers_every_path() {
        let text = exception("DS-0002", "*", TOOL, "*", "2027-01-01");
        let findings = vec![
            finding(TOOL, "DS-0002", "app/Dockerfile"),
            finding(TOOL, "DS-0002", "web/Dockerfile"),
        ];
        let out = run(Some(&text), findings);
        assert!(out.is_empty(), "{out:?}");
    }

    #[test]
    fn findings_stay_when_the_exception_does_not_fit() {
        for text in [
            exception("DS-0002", "app/Dockerfile", TOOL, "*", "2026-11-06"),
            exception("DS-0002", "app/Dockerfile", "oci", "*", "2027-01-01"),
            exception("DS-0002", "app/Dockerfile", TOOL, "1.0", "2027-01-01"),
            exception("DS-0002", "web/Dockerfile", TOOL, "*", "2027-01-01"),
        ] {
            assert_eq!(run(Some(&text), sample()), sample(), "{text}");
        }
    }

    #[test]
    fn other_tools_with_the_same_id_are_kept() {
        let text = exception("DS-0002", "*", TOOL, "*", "2027-01-01");
        let findings = vec![finding("hadolint", "DS-0002", "app/Dockerfile")];
        assert_eq!(run(Some(&text), findings.clone()), findings);
    }

    #[test]
    fn missing_security_toml_keeps_findings() {
        assert_eq!(run(None, sample()), sample());
    }

    #[test]
    fn invalid_security_toml_adds_an_error_on_it() {
        let status = run(Some("[[exception]\n"), sample());
        assert_eq!(status.len(), 2);
        assert_eq!(status[1].path.as_deref(), Some("security.toml"));
        assert_eq!(status[1].severity, Severity::Error);
    }

    #[test]
    fn image_config_findings_follow_their_own_scanner() {
        let findings = vec![finding("trivy_image_config", "DS-0002", "BUILD.bazel")];
        let text = exception(
            "DS-0002",
            "BUILD.bazel",
            "trivy_image_config",
            "*",
            "2027-01-01",
        );
        assert!(
            run(Some(&text), findings.clone()).is_empty(),
            "{:?}",
            run(Some(&text), findings)
        );
        let other = exception("DS-0002", "BUILD.bazel", TOOL, "*", "2027-01-01");
        assert_eq!(run(Some(&other), findings.clone()), findings);
    }
}
