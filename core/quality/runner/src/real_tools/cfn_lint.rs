use super::super::real_fixtures::*;
use super::super::*;
use super::common::*;
use super::shared::fake_check;

const CFN_TEMPLATE: &str = "AWSTemplateFormatVersion: \"2010-09-09\"\nResources:\n  Bucket:\n    Type: AWS::S3::Bucket\n    Properties:\n      Bogus: x\n";
const CFN_CLEAN: &str =
    "AWSTemplateFormatVersion: \"2010-09-09\"\nResources:\n  Bucket:\n    Type: AWS::S3::Bucket\n";

static CFN_LINT_SPAWNS: SpawnCount = SpawnCount::new();

fn cfn_lint_tool(config: &str) -> RealTool {
    RealTool {
        config_rel: Some("cfn/cfn_lint.yaml".to_owned()),
        tool_files: vec![("cfn/cfn_lint.yaml".to_owned(), config.as_bytes().to_vec())],
        ..plain_tool()
    }
}

fn cfn_lint_fake(
    argv: &[OsString],
    _cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    assert_hermetic(env);
    for denied in ["AWS_REGION", "AWS_DEFAULT_REGION", "HOME"] {
        fake_check(
            env.iter().all(|entry| {
                let key = &entry.0;
                key != denied
            }),
            &format!("{denied} leaked"),
        )?;
    }
    let _unused_10 = CFN_LINT_SPAWNS.bump();
    let words: Vec<String> = argv
        .iter()
        .skip(1)
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    fake_check(
        words[..5]
            == [
                "--format",
                "json",
                "--non-zero-exit-code",
                "informational",
                "--config-file",
            ],
        "cfn-lint argv has the wrong shape",
    )?;
    fake_check(Path::new(&words[5]).is_file(), "config file exists")?;
    fake_check(
        words[6] == "--",
        "cfn-lint argv must separate the files with --",
    )?;
    let mut entries = Vec::new();
    for name in &words[7..] {
        if std::fs::read_to_string(name)?.contains("Bogus") {
            entries.push(format!(
                r#"{{"Filename":"{name}","Level":"Error","Location":{{"End":{{"ColumnNumber":12,"LineNumber":6}},"Path":null,"Start":{{"ColumnNumber":7,"LineNumber":6}}}},"Message":"Additional properties are not allowed ('Bogus' was unexpected)","Rule":{{"Id":"E3002"}}}}"#,
name = json_escape(name)
            ));
        }
    }
    Ok(ChildOutput {
        code: Some(if entries.is_empty() { 0 } else { 2 }),
        stdout: format!("[{}]", entries.join(",")).into_bytes(),
        stderr: Vec::new(),
    })
}

fn cfn_lint_exit_one(
    _argv: &[OsString],
    _cwd: &Path,
    _env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    Ok(ChildOutput {
        code: Some(1),
        stdout: b"Invalid configuration key 'x'\n".to_vec(),
        stderr: Vec::new(),
    })
}

pub(super) fn cfn_lint_crash(
    _argv: &[OsString],
    _cwd: &Path,
    _env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    Ok(ChildOutput {
        code: None,
        stdout: Vec::new(),
        stderr: Vec::new(),
    })
}

fn cfn_lint_malformed(
    _argv: &[OsString],
    _cwd: &Path,
    _env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    Ok(ChildOutput {
        code: Some(0),
        stdout: b"not json".to_vec(),
        stderr: Vec::new(),
    })
}

pub(super) fn cfn_lint_missing_binary(
    _argv: &[OsString],
    _cwd: &Path,
    _env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    Err(io::Error::new(io::ErrorKind::NotFound, "no such file"))
}

#[test]
fn cfn_lint_lints_every_template_in_one_run() {
    let backend = backend_for(
        "cfn_lint",
        cfn_lint_tool("regions:\n  - eu-west-1\n"),
        cfn_lint_fake,
    );
    let mut files = single("infra/a.yaml", CFN_TEMPLATE);
    let _unused_11 = files.insert("infra/b.yaml".to_owned(), CFN_CLEAN.to_owned());
    let before = CFN_LINT_SPAWNS.get();
    let findings = backend
        .diagnose("cfn_lint", "lint", &files)
        .expect("diagnosed");
    assert_eq!(CFN_LINT_SPAWNS.get() - before, 1);
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].path, "infra/a.yaml");
    assert_eq!(findings[0].rule_id, "E3002");
    assert_eq!(findings[0].tool_id, "cfn_lint");
    assert_eq!(
        backend
            .apply_fix("cfn_lint", "infra/a.yaml", CFN_TEMPLATE, "lint")
            .expect("check-only"),
        CFN_TEMPLATE
    );
}

#[test]
fn cfn_lint_always_passes_a_config_file() {
    let backend = backend_for("cfn_lint", plain_tool(), cfn_lint_fake);
    let findings = backend
        .diagnose("cfn_lint", "lint", &single("infra/a.yaml", CFN_CLEAN))
        .expect("the shipped config is written when none is bound");
    assert_eq!(findings, []);
}

#[test]
fn cfn_lint_plain_yaml_never_reaches_the_tool() {
    let backend = backend_for("cfn_lint", plain_tool(), cfn_lint_fake);
    let before = CFN_LINT_SPAWNS.get();
    let findings = backend
        .diagnose("cfn_lint", "lint", &single("infra/data.yaml", "a: 1\n"))
        .expect("diagnosed");
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].rule_id, "dx/cloudformation-root");
    assert_eq!(CFN_LINT_SPAWNS.get(), before);
}

#[test]
fn cfn_lint_rejects_a_config_key_outside_the_allowlist() {
    let backend = backend_for(
        "cfn_lint",
        cfn_lint_tool("custom_rules: evil.txt\n"),
        cfn_lint_fake,
    );
    let err = backend
        .diagnose("cfn_lint", "lint", &single("infra/a.yaml", CFN_CLEAN))
        .expect_err("disallowed key");
    assert!(err.to_string().contains("not allowed"), "{err}");
}

#[test]
fn cfn_lint_failures_are_never_clean() {
    let one = single("infra/a.yaml", CFN_CLEAN);
    let spawns: [Spawn; 4] = [
        cfn_lint_exit_one,
        cfn_lint_crash,
        cfn_lint_malformed,
        cfn_lint_missing_binary,
    ];
    for spawn in spawns {
        let _unused_12 = backend_for("cfn_lint", plain_tool(), spawn)
            .diagnose("cfn_lint", "lint", &one)
            .expect_err("a failed run is an error");
    }
}

#[test]
fn cfn_lint_has_no_delegated_mode() {
    let tool = RealTool {
        upstream_diagnostics: vec![PathBuf::from("/fake/up.json")],
        ..plain_tool()
    };
    let err = backend_for("cfn_lint", tool, cfn_lint_fake)
        .diagnose("cfn_lint", "lint", &single("infra/a.yaml", CFN_CLEAN))
        .expect_err("delegated");
    assert!(err.to_string().contains("no delegated mode"), "{err}");
}
