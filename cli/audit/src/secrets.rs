use core::str;
use dx_error::DxError;
use serde_sarif::sarif;

/// The tool env var.
pub const TOOL_ENV_VAR: &str = "DX_GITLEAKS_BIN";

/// The tool label.
pub const TOOL_LABEL: &str = dx_families::GITLEAKS;

pub(in crate) const SARIF_FORMAT: &str = "sarif";

pub(in crate) const REDACT_FLAG: &str = "--redact";

pub(in crate) const REPORT_FORMAT_FLAG: &str = "--report-format";

pub(in crate) const REPORT_PATH_FLAG: &str = "--report-path";

pub(in crate) const EXIT_CODE_FLAG: &str = "--exit-code";

pub(in crate) const CONFIG_FLAG: &str = "--config";

/// The config file name.
pub const CONFIG_FILE_NAME: &str = ".gitleaks.toml";

/// The base config path.
pub const BASE_CONFIG_PATH: &str = ".dx/config/gitleaks/base.toml";

pub(in crate) const IGNORE_PATH_FLAG: &str = "--gitleaks-ignore-path";

/// The ignored query.
pub const IGNORED_QUERY: [&str; 6] = [
    "ls-files",
    "-z",
    "--others",
    "--ignored",
    "--exclude-standard",
    "--directory",
];

const IGNORED_ALLOWLIST_DESCRIPTION: &str = "git-ignored paths";

#[derive(Clone, Debug, Eq, PartialEq)]
/// The secret finding type.
pub struct SecretFinding {
    /// The message.
    pub message: String,
    /// The path.
    pub path: Option<String>,
    /// The rule.
    pub rule: String,
}

#[must_use]
/// Resolve command.
#[inline]
pub fn resolve_command() -> String {
    format!("export \"$(dx tool_resolve --label {TOOL_LABEL} --var {TOOL_ENV_VAR} --print)\"")
}

/// Parse ignored.
#[inline]
pub fn parse_ignored(stdout: &[u8]) -> Vec<String> {
    stdout
        .split(|byte| *byte == 0)
        .filter(|entry| !entry.is_empty())
        .filter_map(|entry| str::from_utf8(entry).ok())
        .map(ToOwned::to_owned)
        .collect()
}

#[must_use]
/// Ignored path patterns.
#[inline]
pub fn ignored_path_patterns(paths: &[String]) -> Vec<String> {
    paths
        .iter()
        .filter_map(|path| match path.strip_suffix('/') {
            Some("") => None,
            Some(dir) => Some(format!("^{}(?:/|$)", regex::escape(dir))),
            None => Some(format!("^{}$", regex::escape(path))),
        })
        .collect()
}

/// Scoped config.
#[inline]
pub fn scoped_config(
    user: Option<&str>,
    patterns: &[String],
    base: &str,
) -> Result<String, DxError> {
    let mut table = match user {
        Some(text) => toml::from_str::<toml::Table>(text)
            .map_err(|error| DxError::failure(format!("invalid {CONFIG_FILE_NAME}: {error}")))?,
        None => toml::Table::new(),
    };
    match table.get("extend") {
        None if user.is_none() => {}
        Some(&toml::Value::Table(ref extend))
            if extend.get("path").and_then(toml::Value::as_str) == Some(BASE_CONFIG_PATH) => {}
        _ => {
            return Err(DxError::failure(format!(
                "{CONFIG_FILE_NAME} must start with [extend] path = \"{BASE_CONFIG_PATH}\""
            )));
        }
    }
    let mut extend = match table.remove("extend") {
        Some(toml::Value::Table(extend)) => extend,
        _ => toml::Table::new(),
    };
    extend.extend([("path".to_owned(), toml::Value::String(base.to_owned()))]);
    table.extend([("extend".to_owned(), toml::Value::Table(extend))]);
    let mut allowlists = match table.remove("allowlists") {
        Some(toml::Value::Array(entries)) => entries,
        Some(other) => {
            return Err(DxError::failure(format!(
                "invalid {CONFIG_FILE_NAME}: allowlists must be an array, got {}",
                other.type_str()
            )));
        }
        None if table.contains_key("allowlist") => {
            return Err(DxError::failure(format!(
                "invalid {CONFIG_FILE_NAME}: [allowlist] is not supported; use [[allowlists]]"
            )));
        }
        None => Vec::new(),
    };
    if let Some(text) = user {
        require_descriptions(text, &allowlists)?;
    }
    if !patterns.is_empty() {
        let mut ignored = toml::Table::new();
        ignored.extend([
            (
                "description".to_owned(),
                toml::Value::String(IGNORED_ALLOWLIST_DESCRIPTION.to_owned()),
            ),
            (
                "paths".to_owned(),
                toml::Value::Array(patterns.iter().cloned().map(toml::Value::String).collect()),
            ),
        ]);
        allowlists.push(toml::Value::Table(ignored));
    }
    if !allowlists.is_empty() {
        table.extend([("allowlists".to_owned(), toml::Value::Array(allowlists))]);
    }
    toml::to_string(&table)
        .map_err(|error| DxError::failure(format!("cannot write gitleaks config: {error}")))
}

fn require_descriptions(text: &str, allowlists: &[toml::Value]) -> Result<(), DxError> {
    let headers: Vec<usize> = text
        .lines()
        .enumerate()
        .filter(|&(_, ref line)| {
            let header = line.split('#').next().unwrap_or_default().trim();
            matches!(header, "[[allowlists]]" | "[allowlist]")
        })
        .map(|(index, _)| index.saturating_add(1))
        .collect();
    for (index, entry) in allowlists.iter().enumerate() {
        let described = entry
            .get("description")
            .and_then(toml::Value::as_str)
            .is_some_and(|description| !description.trim().is_empty());
        if !described {
            let line = headers.get(index).copied().unwrap_or(1);
            return Err(DxError::failure(format!(
                "{CONFIG_FILE_NAME}:{line}: every allowlist needs a non-empty description"
            )));
        }
    }
    Ok(())
}

/// Triage sarif.
#[inline]
pub fn triage_sarif(text: &str) -> Result<Vec<SecretFinding>, DxError> {
    let document: sarif::Sarif = serde_json::from_str(text)
        .map_err(|error| DxError::failure(format!("invalid gitleaks SARIF: {error}")))?;
    let mut findings = Vec::new();
    for run in &document.runs {
        let results = run.results.clone().unwrap_or_default();
        for result in &results {
            let rule = result
                .rule_id
                .as_deref()
                .unwrap_or("gitleaks/secret")
                .to_owned();
            let path = result
                .locations
                .as_ref()
                .and_then(|locations| locations.first())
                .and_then(|location| location.physical_location.as_ref())
                .and_then(|physical| physical.artifact_location.as_ref())
                .and_then(|artifact| artifact.uri.clone());
            let message = match path {
                Some(ref uri) => format!("{rule} detected in {uri}"),
                None => format!("{rule} detected"),
            };
            findings.push(SecretFinding {
                rule,
                message,
                path,
            });
        }
    }
    findings.sort_by(|left, right| {
        (&left.rule, &left.message, &left.path).cmp(&(&right.rule, &right.message, &right.path))
    });
    Ok(findings)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::secrets;
    use serde_sarif::sarif;

    const BASE: &str = "/ws/.dx/config/gitleaks/base.toml";

    #[test]
    fn resolve_hint_runs_the_prebuilt_dx() {
        let hint = resolve_command();
        assert!(!hint.contains("bazel run"), "{hint}");
        assert!(hint.contains("dx tool_resolve --label"), "{hint}");
    }

    fn table(text: &str) -> toml::Table {
        toml::from_str(text).expect("generated config parses")
    }

    fn allowlists(config: &toml::Table) -> Vec<toml::Table> {
        config["allowlists"]
            .as_array()
            .expect("allowlists array")
            .iter()
            .map(|entry| entry.as_table().expect("allowlist table").clone())
            .collect()
    }

    fn ignored_entry_paths(entry: &toml::Table) -> Vec<String> {
        assert_eq!(entry["description"].as_str(), Some("git-ignored paths"));
        assert_eq!(entry.len(), 2, "ignored entry is paths-only: {entry:?}");
        entry["paths"]
            .as_array()
            .expect("paths")
            .iter()
            .map(|path| path.as_str().expect("path string").to_owned())
            .collect()
    }

    #[test]
    fn ignored_query_output_splits_on_nul_and_drops_bad_entries() {
        let mut stdout = b"ign/\0local.env\0\0".to_vec();
        stdout.extend_from_slice(b"bad\xff\0");
        stdout.extend_from_slice(b"a b/c.txt\0");
        assert_eq!(
            parse_ignored(&stdout),
            vec![
                "ign/".to_owned(),
                "local.env".to_owned(),
                "a b/c.txt".to_owned()
            ]
        );
        assert_eq!(parse_ignored(b""), Vec::<String>::new());
    }

    #[test]
    fn ignored_patterns_are_anchored_and_escaped() {
        let patterns = ignored_path_patterns(&[
            "ign/".to_owned(),
            "a.b+c[d].env".to_owned(),
            "out/x.y/".to_owned(),
            "/".to_owned(),
        ]);
        assert_eq!(
            patterns,
            vec![
                r"^ign(?:/|$)".to_owned(),
                r"^a\.b\+c\[d\]\.env$".to_owned(),
                r"^out/x\.y(?:/|$)".to_owned(),
            ]
        );
        let dir = regex::Regex::new(&patterns[0]).expect("dir regex");
        assert!(dir.is_match("ign"));
        assert!(dir.is_match("ign/x"));
        assert!(!dir.is_match("ignx"));
        assert!(!dir.is_match("src/ign"));
        let file = regex::Regex::new(&patterns[1]).expect("file regex");
        assert!(file.is_match("a.b+c[d].env"));
        assert!(!file.is_match("aXb+c[d].env"));
        assert!(!file.is_match("a.b+c[d].env.bak"));
        let nested = regex::Regex::new(&patterns[2]).expect("nested regex");
        assert!(nested.is_match("out/x.y"));
        assert!(!nested.is_match("out/xzy/z"));
    }

    #[test]
    fn scoped_config_without_user_config_extends_the_base() {
        let config =
            table(&scoped_config(None, &["^ign(?:/|$)".to_owned()], BASE).expect("config"));
        assert_eq!(config["extend"]["path"].as_str(), Some(BASE));
        let entries = allowlists(&config);
        assert_eq!(entries.len(), 1);
        assert_eq!(ignored_entry_paths(&entries[0]), vec!["^ign(?:/|$)"]);
    }

    #[test]
    fn scoped_config_rejects_the_allowlist_table() {
        let user = r#"
[extend]
path = ".dx/config/gitleaks/base.toml"

[allowlist]
description = "fixtures"
regexes = ['''example''']
"#;
        let error = scoped_config(Some(user), &["^x$".to_owned()], BASE).expect_err("rejected");
        assert!(error.to_string().contains("use [[allowlists]]"), "{error}");
    }

    #[test]
    fn scoped_config_reads_the_allowlists_array() {
        let user = r#"
title = "mine"
[extend]
path = ".dx/config/gitleaks/base.toml"

[[allowlists]]
description = "fixtures"
regexTarget = "line"
regexes = ['''example''']
paths = ['''docs/.*\.md''']
"#;
        let config = table(&scoped_config(Some(user), &["^x$".to_owned()], BASE).expect("config"));
        assert_eq!(config["title"].as_str(), Some("mine"));
        let entries = allowlists(&config);
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0]["description"].as_str(), Some("fixtures"));
        assert_eq!(entries[0]["regexes"][0].as_str(), Some("example"));
        assert_eq!(ignored_entry_paths(&entries[1]), vec!["^x$"]);
    }

    #[test]
    fn scoped_config_keeps_user_rules_and_allowlists_and_appends_last() {
        let user = r#"
[extend]
path = ".dx/config/gitleaks/base.toml"
disabledRules = ["generic-api-key"]

[[rules]]
id = "custom"
regex = '''custom-[0-9]+'''

[[allowlists]]
description = "rule scoped"
targetRules = ["custom"]
regexes = ['''custom-0''']

[[allowlists]]
description = "vendored"
paths = ['''vendor/.*''']
"#;
        let config = table(&scoped_config(Some(user), &["^y$".to_owned()], BASE).expect("config"));
        assert_eq!(config["extend"]["path"].as_str(), Some(BASE));
        assert_eq!(
            config["extend"]["disabledRules"][0].as_str(),
            Some("generic-api-key")
        );
        assert_eq!(config["rules"][0]["id"].as_str(), Some("custom"));
        assert_eq!(config["rules"][0]["regex"].as_str(), Some("custom-[0-9]+"));
        let entries = allowlists(&config);
        assert_eq!(entries.len(), 3);
        assert_eq!(entries[0]["targetRules"][0].as_str(), Some("custom"));
        assert_eq!(entries[1]["paths"][0].as_str(), Some("vendor/.*"));
        assert_eq!(ignored_entry_paths(&entries[2]), vec!["^y$"]);
    }

    #[test]
    fn scoped_config_rejects_invalid_user_config() {
        let extend = "[extend]\npath = \".dx/config/gitleaks/base.toml\"\n";
        for text in ["[allowlist", "allowlists = 3\n", "allowlist = 3\n"] {
            let text_2 = format!("{text}\n{extend}");
            drop(scoped_config(Some(&text_2), &["^x$".to_owned()], BASE).unwrap_err());
        }
    }

    #[test]
    fn scoped_config_requires_the_base_extend() {
        for text in ["title = \"x\"\n", "[extend]\nuseDefault = true\n"] {
            let error = scoped_config(Some(text), &[], BASE).expect_err("no base");
            assert!(
                error.message().contains(".dx/config/gitleaks/base.toml"),
                "{error}"
            );
        }
    }

    #[test]
    fn scoped_config_names_the_line_of_an_allowlist_without_a_description() {
        let user = "[extend]\npath = \".dx/config/gitleaks/base.toml\"\n\n[[allowlists]]\ndescription = \"ok\"\npaths = [\"a\"]\n\n[[allowlists]]\npaths = [\"b\"]\n";
        let error = scoped_config(Some(user), &[], BASE).expect_err("missing description");
        assert!(error.message().starts_with(".gitleaks.toml:8:"), "{error}");
        let blank = user.replace("paths = [\"b\"]", "description = \" \"");
        let error_2 = scoped_config(Some(&blank), &[], BASE).expect_err("blank description");
        assert!(
            error_2.message().starts_with(".gitleaks.toml:8:"),
            "{error_2}"
        );
    }

    #[test]
    fn sarif_triage_counts_results_and_never_surfaces_secrets() {
        let clean = r#"{"version": "2.1.0", "runs": [{"tool": {"driver": {"name": "gitleaks"}}, "results": []}]}"#;
        assert_eq!(
            triage_sarif(clean).expect("clean"),
            Vec::<secrets::SecretFinding>::new()
        );
        let leaks = r#"{"version": "2.1.0", "runs": [{"tool": {"driver": {"name": "gitleaks"}}, "results": [{"ruleId": "gitleaks/generic-api-key", "message": {"text": "Generic API Key"}, "locations": [{"physicalLocation": {"artifactLocation": {"uri": "src/app.py"}}}]}, {"ruleId": "gitleaks/aws-key", "message": {"text": "AWS key"}, "fingerprint": "secret:AKIAIOSFODNN7EXAMPLE"}]}]}"#;
        let findings = triage_sarif(leaks).expect("leaks");
        assert_eq!(findings.len(), 2);
        assert_eq!(findings[0].rule, "gitleaks/aws-key");
        assert_eq!(findings[1].path, Some("src/app.py".to_owned()));
        for finding in &findings {
            assert!(!finding.rule.contains("AKIAIOSFODNN7EXAMPLE"));
            assert!(!finding.message.contains("AKIAIOSFODNN7EXAMPLE"));
            assert_ne!(finding.path.as_deref(), Some("AKIAIOSFODNN7EXAMPLE"));
        }
        assert_eq!(
            findings[1].message,
            "gitleaks/generic-api-key detected in src/app.py"
        );
        drop(triage_sarif("not json").unwrap_err());
        drop(triage_sarif(r#"{"version": "2.1.0"}"#).unwrap_err());
    }

    #[test]
    fn sarif_triage_redaction_ignores_every_secret_field() {
        let aws = "AKIAIOSFODNN7EXAMPLE";
        let github = format!("{}{}", "ghp_", "a1b2c3d4e5f6g7h8i9j0k1l2m3n4o5p6q7r8");
        let generic = format!("{}{}", "sk-live-", "51H7x9yQ2wE4rT6yU8iO0p");
        let github_2: &str = &github;
        let generic_2: &str = &generic;
        let text = format!(
            r#"{{"version": "2.1.0", "runs": [{{"tool": {{"driver": {{"name": "gitleaks"}}}}, "results": [{{
                "ruleId": "gitleaks/aws-key",
                "message": {{"text": "leaked {aws} in src/creds.py"}},
                "fingerprints": {{"secret": "{aws}"}},
                "partialFingerprints": {{"secret/v1": "{github_2}"}},
                "properties": {{"secret": "{generic_2}"}},
                "locations": [{{
                    "physicalLocation": {{
                        "artifactLocation": {{"uri": "src/creds.py"}},
                        "region": {{"snippet": {{"text": "key = '{aws}'"}}}},
                        "contextRegion": {{"snippet": {{"text": "token {generic_2} here"}}}}
                    }}
                }}]}}]}}]}}"#
        );
        let findings = triage_sarif(&text).expect("unredacted triages");
        assert_eq!(findings.len(), 1);
        let finding = &findings[0];
        assert_eq!(finding.rule, "gitleaks/aws-key");
        assert_eq!(finding.path, Some("src/creds.py".to_owned()));
        assert_eq!(finding.message, "gitleaks/aws-key detected in src/creds.py");
        for secret in [aws, github_2, generic_2] {
            assert!(!finding.rule.contains(secret), "rule leaks {secret}");
            assert!(!finding.message.contains(secret), "message leaks {secret}");
            assert!(
                finding.path.as_deref().unwrap_or("").find(secret).is_none(),
                "path leaks {secret}"
            );
        }
        let redacted = text
            .replace(aws, "...")
            .replace(github_2, "...")
            .replace(generic_2, "...");
        let redacted_findings = triage_sarif(&redacted).expect("redacted triages");
        assert_eq!(findings, redacted_findings);
    }

    #[test]
    fn sarif_triage_message_never_copies_raw_text() {
        let secret_owned = format!("{}{}", "xoxb-", "123456789012-abcdefghijklmnopqrstuvwx");
        let secret: &str = &secret_owned;
        let text = format!(
            r#"{{"version": "2.1.0", "runs": [{{"tool": {{"driver": {{"name": "gitleaks"}}}}, "results": [{{
                "ruleId": "gitleaks/slack-token",
                "message": {{"text": "{secret}"}},
                "locations": [{{"physicalLocation": {{"artifactLocation": {{"uri": "src/chat.py"}}}}}}]}}]}}]}}"#
        );
        let findings = triage_sarif(&text).expect("secret-text triages");
        assert_eq!(findings.len(), 1);
        assert_eq!(
            findings[0].message,
            "gitleaks/slack-token detected in src/chat.py"
        );
        assert!(!findings[0].message.contains(secret));
    }

    #[test]
    fn sarif_triage_handles_empty_and_multi_run_fixtures() {
        let empty_runs = r#"{"version": "2.1.0", "$schema": "https://json.schemastore.org/sarif-2.1.0.json", "runs": []}"#;
        let typed: sarif::Sarif =
            serde_json::from_str(empty_runs).expect("schema-valid empty runs");
        assert_eq!(typed.runs, Vec::<sarif::Run>::new());
        assert_eq!(
            triage_sarif(empty_runs).expect("empty runs"),
            Vec::<secrets::SecretFinding>::new()
        );

        let multi = r#"{"version": "2.1.0", "runs": [{"tool": {"driver": {"name": "gitleaks"}}, "results": [{"ruleId": "gitleaks/a", "message": {"text": "A"}}]}, {"tool": {"driver": {"name": "gitleaks"}}, "results": [{"ruleId": "gitleaks/b", "message": {"text": "B"}, "locations": [{"physicalLocation": {"artifactLocation": {"uri": "src/b.py"}}}]}]}]}"#;
        let typed_multi: sarif::Sarif =
            serde_json::from_str(multi).expect("schema-valid multi-run");
        assert_eq!(typed_multi.runs.len(), 2);
        let findings = triage_sarif(multi).expect("multi-run");
        assert_eq!(findings.len(), 2);
        assert_eq!(findings[0].rule, "gitleaks/a");
        assert_eq!(findings[1].path, Some("src/b.py".to_owned()));
    }

    #[test]
    fn description_errors_point_at_headers_with_trailing_comments() {
        let text = "[extend]\npath = \".dx/config/gitleaks/base.toml\"\n\n[[allowlists]] # tests\npaths = [\"a\"]\n";
        let error = scoped_config(Some(text), &[], "/base.toml").expect_err("needs description");
        assert!(error.to_string().contains(":4:"), "{error}");
    }

    #[test]
    fn backslashes_in_ignored_names_are_kept() {
        let patterns = ignored_path_patterns(&["a\\b.txt".to_owned()]);
        let pattern = regex::Regex::new(&patterns[0]).expect("regex");
        assert!(pattern.is_match("a\\b.txt"));
    }
}
