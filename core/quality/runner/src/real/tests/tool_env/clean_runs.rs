use super::recording::text_of;
use std::ffi::OsString;
use std::path::Path;

pub(super) fn nothing(_argv: &[OsString]) -> (String, String) {
    (String::new(), String::new())
}

pub(super) fn qmllint_clean(argv: &[OsString]) -> (String, String) {
    let files: Vec<String> = argv
        .iter()
        .filter_map(|arg| arg.to_str())
        .filter(|arg| Path::new(arg).extension().is_some_and(|ext| ext == "qml"))
        .map(|arg| {
            format!(
                r#"{{"filename":"{}","success":true,"warnings":[]}}"#,
                arg.replace('\\', "\\\\")
            )
        })
        .collect();
    (
        format!(r#"{{"files":[{}],"revision":6}}"#, files.join(",")),
        String::new(),
    )
}

pub(super) fn fantomas_clean(argv: &[OsString]) -> (String, String) {
    let file = argv.last().map(|arg| text_of(arg)).unwrap_or_default();
    (
        serde_json::json!({ "files": [{ "path": file, "status": "unchanged" }] }).to_string(),
        String::new(),
    )
}

pub(super) fn no_findings(_argv: &[OsString]) -> (String, String) {
    ("[]".to_owned(), String::new())
}

pub(super) fn ansible_lint_clean(_argv: &[OsString]) -> (String, String) {
    (
        r#"{"version":"2.1.0","runs":[{"tool":{"driver":{"name":"ansible-lint"}},"results":[]}]}"#
            .to_owned(),
        String::new(),
    )
}

pub(super) fn rubocop_clean(_argv: &[OsString]) -> (String, String) {
    (r#"{"files":[]}"#.to_owned(), String::new())
}

pub(super) fn pmd_clean(_argv: &[OsString]) -> (String, String) {
    (
        r#"{"version":"2.1.0","runs":[{"tool":{"driver":{"name":"PMD"}},"results":[]}]}"#
            .to_owned(),
        String::new(),
    )
}

pub(super) fn biome_clean(argv: &[OsString]) -> (String, String) {
    let command = if argv.iter().any(|arg| arg == "format") {
        "format"
    } else {
        "lint"
    };
    (
        serde_json::json!({ "command": command, "diagnostics": [] }).to_string(),
        String::new(),
    )
}

pub(super) fn djlint_clean(_argv: &[OsString]) -> (String, String) {
    ("0 files would be updated.\n".to_owned(), String::new())
}

pub(super) fn docstrfmt_clean(_argv: &[OsString]) -> (String, String) {
    (
        "1 file was checked.\nDone! \u{1f389}\n".to_owned(),
        String::new(),
    )
}

pub(super) fn checkmake_clean(argv: &[OsString]) -> (String, String) {
    let config = argv
        .iter()
        .filter_map(|arg| arg.to_str())
        .find(|arg| arg.ends_with("checkmake.ini"))
        .map(|arg| arg.rsplit('=').next().unwrap_or(arg))
        .unwrap_or_default();
    (
        String::new(),
        format!("Using configuration file: {config:?}\n"),
    )
}

pub(super) fn credo_clean(_argv: &[OsString]) -> (String, String) {
    (
        r#"{"issues":[]}"#.to_owned(),
        "dx-credo: {\"invalid\":[]}\n".to_owned(),
    )
}

pub(super) fn redocly_clean(_argv: &[OsString]) -> (String, String) {
    (
        r#"{"totals":{"errors":0,"warnings":0},"problems":[]}"#.to_owned(),
        String::new(),
    )
}

pub(super) fn tflint_clean(_argv: &[OsString]) -> (String, String) {
    (r#"{"issues":[],"errors":[]}"#.to_owned(), String::new())
}

pub(super) fn sqlfluff_clean(argv: &[OsString]) -> (String, String) {
    let entries: Vec<String> = argv
        .iter()
        .filter_map(|arg| arg.to_str())
        .filter(|arg| Path::new(arg).extension().is_some_and(|ext| ext == "sql"))
        .map(|file| format!(r#"{{"filepath":{file:?},"violations":[]}}"#))
        .collect();
    (format!("[{}]", entries.join(",")), String::new())
}

pub(super) fn terraform_clean(argv: &[OsString]) -> (String, String) {
    let validate = argv.iter().any(|arg| arg == "validate");
    let out = if validate {
        r#"{"format_version":"1.0","valid":true,"error_count":0,"warning_count":0,"diagnostics":[]}"#
    } else {
        ""
    };
    (out.to_owned(), String::new())
}

pub(super) fn phpcs_clean(_argv: &[OsString]) -> (String, String) {
    (
        r#"{"totals":{"errors":0,"warnings":0,"fixable":0},"files":[]}"#.to_owned(),
        String::new(),
    )
}

pub(super) fn regal_clean(_argv: &[OsString]) -> (String, String) {
    (
        r#"{"violations":[],"summary":{"files_scanned":1,"files_failed":0,"num_violations":0}}"#
            .to_owned(),
        String::new(),
    )
}

pub(super) fn bicep_clean(argv: &[OsString]) -> (String, String) {
    let lint = argv.iter().any(|arg| arg == "lint");
    (
        if lint {
            r#"{"version":"2.1.0","runs":[{"tool":{"driver":{"name":"bicep"}},"results":[]}]}"#
        } else {
            ""
        }
        .to_owned(),
        String::new(),
    )
}

pub(super) fn dart_clean(argv: &[OsString]) -> (String, String) {
    let analyze = argv.iter().any(|arg| arg == "analyze");
    (
        if analyze {
            r#"{"version":1,"diagnostics":[]}"#
        } else {
            "Formatted 1 file (0 changed) in 0.01 seconds.\n"
        }
        .to_owned(),
        String::new(),
    )
}

pub(super) fn phpstan_clean(_argv: &[OsString]) -> (String, String) {
    (
        r#"{"totals":{"errors":0,"file_errors":0},"files":[],"errors":[]}"#.to_owned(),
        String::new(),
    )
}

pub(super) fn tombi_clean(argv: &[OsString]) -> (String, String) {
    let report = argv
        .iter()
        .position(|arg| arg == "--diagnostics-file")
        .and_then(|at| argv.get(at.saturating_add(1)));
    if let Some(path) = report {
        std::fs::write(path, "[]").expect("tombi report");
    }
    (String::new(), String::new())
}

pub(super) fn cmakelint_clean(_argv: &[OsString]) -> (String, String) {
    (String::new(), "Total Errors: 0\n".to_owned())
}

pub(super) fn psscriptanalyzer_clean(argv: &[OsString]) -> (String, String) {
    (
        format!(
            r#"{{"files":[{{"path":{:?},"diagnostics":[],"formatted":true}}]}}"#,
            last_arg(argv)
        ),
        String::new(),
    )
}

pub(super) fn spotbugs_clean(_argv: &[OsString]) -> (String, String) {
    (
        r#"{"version":"2.1.0","runs":[{"tool":{"driver":{"name":"SpotBugs"}},"results":[]}]}"#
            .to_owned(),
        String::new(),
    )
}

pub(super) fn detekt_clean(argv: &[OsString]) -> (String, String) {
    let report = argv
        .iter()
        .filter_map(|arg| arg.to_str())
        .find_map(|arg| arg.strip_prefix("xml:"));
    if let Some(path) = report {
        std::fs::write(
            path,
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<checkstyle version=\"4.3\">\n</checkstyle>\n",
        )
        .expect("detekt report");
    }
    (String::new(), String::new())
}

pub(super) fn thrift_clean(argv: &[OsString]) -> (String, String) {
    (
        format!("Scanning {} for includes\n", last_arg(argv)),
        String::new(),
    )
}

pub(super) fn trivy_image_clean(_argv: &[OsString]) -> (String, String) {
    (r#"{"Results":[]}"#.to_owned(), String::new())
}

pub(super) fn structure_test_clean(_argv: &[OsString]) -> (String, String) {
    (r#"{"Results":[]}"#.to_owned(), String::new())
}

pub(super) fn kubeconform_clean(_argv: &[OsString]) -> (String, String) {
    (r#"{"resources":[]}"#.to_owned(), String::new())
}

pub(super) fn vale_clean(_argv: &[OsString]) -> (String, String) {
    ("{}".to_owned(), String::new())
}

fn last_arg(argv: &[OsString]) -> String {
    argv.last().map(|arg| text_of(arg)).unwrap_or_default()
}

pub(super) fn gplint_clean(argv: &[OsString]) -> (String, String) {
    (
        serde_json::json!([{ "errors": [], "filePath": last_arg(argv) }]).to_string(),
        String::new(),
    )
}

pub(super) fn stylelint_clean(argv: &[OsString]) -> (String, String) {
    (
        serde_json::json!([{ "source": last_arg(argv), "warnings": [] }]).to_string(),
        String::new(),
    )
}

pub(super) fn graphql_eslint_clean(argv: &[OsString]) -> (String, String) {
    (
        serde_json::json!([{ "filePath": last_arg(argv), "messages": [] }]).to_string(),
        String::new(),
    )
}
