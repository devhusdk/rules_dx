use core::cell::RefCell;
use std::fs;

use super::*;

fn write_tool(tool: &Path) {
    fs::create_dir_all(tool.parent().expect("parent")).expect("dir");
    fs::write(tool, b"fake").expect("fixture");
}

type Builds = RefCell<Vec<(String, Vec<String>)>>;

#[derive(Default)]
struct FakeBazel {
    builds: Builds,
    cquery_stdout: String,
    execution_root: String,
    output_base: String,
    written_by_build: Option<PathBuf>,
}

impl Bazel for FakeBazel {
    fn build(&self, label: &str, args: &[String]) -> Result<(), ResolveError> {
        self.builds
            .borrow_mut()
            .push((label.to_owned(), args.to_vec()));
        if let Some(tool) = &self.written_by_build {
            write_tool(tool);
        }
        Ok(())
    }

    fn cquery_files(&self, _label: &str, _args: &[String]) -> Result<String, ResolveError> {
        Ok(self.cquery_stdout.clone())
    }

    fn execution_root(&self) -> Result<String, ResolveError> {
        Ok(self.execution_root.clone())
    }

    fn output_base(&self) -> Result<String, ResolveError> {
        Ok(self.output_base.clone())
    }
}

struct FailingBazel {
    detail: String,
}

impl Bazel for FailingBazel {
    fn build(&self, label: &str, _args: &[String]) -> Result<(), ResolveError> {
        Err(ResolveError::BuildFailed {
            label: label.to_owned(),
            detail: self.detail.clone(),
        })
    }

    fn cquery_files(&self, label: &str, _args: &[String]) -> Result<String, ResolveError> {
        Err(ResolveError::CqueryFailed {
            label: label.to_owned(),
            detail: self.detail.clone(),
        })
    }

    fn execution_root(&self) -> Result<String, ResolveError> {
        Ok("/exec".to_owned())
    }

    fn output_base(&self) -> Result<String, ResolveError> {
        Ok("/base".to_owned())
    }
}

fn fake_with(output_base: &str, cquery_stdout: &str) -> FakeBazel {
    FakeBazel {
        cquery_stdout: cquery_stdout.to_owned(),
        execution_root: "/exec".to_owned(),
        output_base: output_base.to_owned(),
        ..FakeBazel::default()
    }
}

#[test]
fn context_dir_prefers_the_explicit_workspace() {
    let dir = context_dir(
        Some(Path::new("/explicit")),
        Some(OsStr::new("/invocation")),
        Path::new("/current"),
    );
    assert_eq!(dir, Path::new("/explicit"));
}

#[test]
fn context_dir_falls_back_to_the_invocation_root_then_cwd() {
    let invoked = context_dir(None, Some(OsStr::new("/invocation")), Path::new("/current"));
    assert_eq!(invoked, Path::new("/invocation"));
    let bare = context_dir(None, None, Path::new("/current"));
    assert_eq!(bare, Path::new("/current"));
    let empty = context_dir(None, Some(OsStr::new("")), Path::new("/current"));
    assert_eq!(empty, Path::new("/current"));
}

#[test]
fn failure_summaries_stay_on_one_line() {
    assert_eq!(exit_detail(Some(1i32), b""), "exit 1");
    assert_eq!(exit_detail(None, b""), "exit -1");
    assert_eq!(
        exit_detail(Some(1i32), b"  \nsecond\nthird\n"),
        "exit 1: second"
    );
    assert_eq!(
        exit_detail(
            Some(1i32),
            b"INFO: Invocation ID: 1\nERROR: no such package\nERROR: later\n"
        ),
        "exit 1: ERROR: no such package"
    );
    assert_eq!(
        exit_detail(
            Some(1i32),
            b"INFO: Invocation ID: 1\n\r\x1b[31m\x1b[1mERROR: \x1b[0mno such package\n"
        ),
        "exit 1: ERROR: no such package"
    );
    assert_eq!(first_line(b""), None);
}

#[test]
fn var_names_accept_letters_digits_and_underscores() {
    for valid in ["DX_GITLEAKS_BIN", "_X", "A1", "a"] {
        validate_var(valid).unwrap_or_else(|_| panic!("{valid:?} must validate"));
    }
}

#[test]
fn var_names_reject_empty_dotted_and_dashed_names() {
    for invalid in ["", "DX-BIN", "DX.BIN", "1DX", "DX BIN", "DX=BIN"] {
        assert!(
            validate_var(invalid).is_err(),
            "{invalid:?} must not validate"
        );
    }
}

#[test]
fn labels_reject_empty_and_whitespace() {
    for invalid in ["", "  ", "@dx_tools//:git leaks", "label\nlabel"] {
        assert!(
            validate_label(invalid).is_err(),
            "{invalid:?} must not validate"
        );
    }
    validate_label("@dx_tools//:gitleaks").expect("@dx_tools//:gitleaks must validate");
}

#[test]
fn selection_takes_the_last_non_empty_line() {
    let selected = select_artifact(
        "external/a/tool\n\nexternal/b/tool\n   \n",
        "@dx_tools//:gitleaks",
    )
    .expect("one artifact must be selected");
    assert_eq!(selected, "external/b/tool");
}

#[test]
fn selection_trims_each_line() {
    let selected = select_artifact("  external/a/tool  \r\n", "@dx_tools//:gitleaks")
        .expect("one artifact must be selected");
    assert_eq!(selected, "external/a/tool");
}

#[test]
fn selection_fails_closed_on_empty_output() {
    let error = select_artifact("  \n\n", "@dx_tools//:gitleaks").unwrap_err();
    assert!(
        error.to_string().contains("@dx_tools//:gitleaks"),
        "the diagnostic must name the label: {error}"
    );
}

#[test]
fn env_lines_render_name_equals_value() {
    let line = env_line("DX_GITLEAKS_BIN", Path::new("/base/external/g/tool"))
        .expect("the line must render");
    assert_eq!(line, "DX_GITLEAKS_BIN=/base/external/g/tool\n");
}

#[test]
fn env_lines_reject_bad_variable_names() {
    let _unused = env_line("DX-BIN", Path::new("/base/tool")).unwrap_err();
}

#[test]
fn resolve_joins_the_base_with_the_selected_artifact() {
    let dir = dx_test_scratch::tempdir("dx-tool-resolve-");
    let tool = dir.path().join("external/a/tool");
    write_tool(&tool);
    let bazel = fake_with(&dir.path().to_string_lossy(), "external/a/tool\n");
    let resolved = resolve(&bazel, "@dx_tools//:gitleaks", &[]).expect("the artifact must resolve");
    assert_eq!(resolved, tool);
}

#[test]
fn resolve_joins_a_built_output_with_the_execution_root() {
    let dir = dx_test_scratch::tempdir("dx-tool-resolve-");
    let tool = dir.path().join("bazel-out/k8-fastbuild/bin/tool");
    write_tool(&tool);
    let mut bazel = fake_with("/base", "bazel-out/k8-fastbuild/bin/tool\n");
    bazel.execution_root = dir.path().to_string_lossy().into_owned();
    let resolved = resolve(&bazel, "//:tool", &[]).expect("the output must resolve");
    assert_eq!(resolved, tool);
}

#[test]
fn resolve_never_asks_for_the_execution_root_for_external_paths() {
    struct ExternalOnly(PathBuf);
    impl Bazel for ExternalOnly {
        fn build(&self, _label: &str, _args: &[String]) -> Result<(), ResolveError> {
            Ok(())
        }
        fn cquery_files(&self, _label: &str, _args: &[String]) -> Result<String, ResolveError> {
            Ok("external/a/tool\n".to_owned())
        }
        fn execution_root(&self) -> Result<String, ResolveError> {
            Err(ResolveError::Usage {
                detail: "external paths live under output_base".to_owned(),
            })
        }
        fn output_base(&self) -> Result<String, ResolveError> {
            Ok(self.0.to_string_lossy().into_owned())
        }
    }
    let dir = dx_test_scratch::tempdir("dx-tool-resolve-");
    let tool = dir.path().join("external/a/tool");
    write_tool(&tool);
    let resolved = resolve(&ExternalOnly(dir.path().to_owned()), "@a//:tool", &[]).expect("path");
    assert_eq!(resolved, tool);
}

#[test]
fn resolve_builds_a_tool_that_is_not_on_disk_yet() {
    for rel in ["external/a/tool", "bazel-out/k8-fastbuild/bin/tool"] {
        let dir = dx_test_scratch::tempdir("dx-tool-resolve-");
        let root = dir.path().to_string_lossy().into_owned();
        let tool = dir.path().join(rel);
        let bazel = FakeBazel {
            execution_root: root.clone(),
            written_by_build: Some(tool.clone()),
            ..fake_with(&root, rel)
        };
        assert!(!tool.exists(), "{rel}");
        let args = ["--repository_disable_download".to_owned()];
        let resolved = resolve(&bazel, "@dx_tools//:tool", &args).expect("the tool must resolve");
        assert_eq!(resolved, tool);
        assert_eq!(fs::read(&resolved).expect("tool"), b"fake");
        assert_eq!(
            bazel.builds.take(),
            [(
                "@dx_tools//:tool".to_owned(),
                vec![
                    args[0].clone(),
                    dx_process::DOWNLOAD_TOPLEVEL_FLAG.to_owned()
                ]
            )]
        );
    }
}

#[test]
fn resolve_reports_a_failed_build_even_when_an_old_file_is_there() {
    struct BuildFails(FakeBazel);
    impl Bazel for BuildFails {
        fn build(&self, label: &str, _args: &[String]) -> Result<(), ResolveError> {
            Err(ResolveError::BuildFailed {
                label: label.to_owned(),
                detail: "exit 1: ERROR: download failed".to_owned(),
            })
        }
        fn cquery_files(&self, label: &str, args: &[String]) -> Result<String, ResolveError> {
            self.0.cquery_files(label, args)
        }
        fn execution_root(&self) -> Result<String, ResolveError> {
            self.0.execution_root()
        }
        fn output_base(&self) -> Result<String, ResolveError> {
            self.0.output_base()
        }
    }
    let dir = dx_test_scratch::tempdir("dx-tool-resolve-");
    write_tool(&dir.path().join("external/a/tool"));
    let bazel = BuildFails(fake_with(
        &dir.path().to_string_lossy(),
        "external/a/tool\n",
    ));
    let error = resolve(&bazel, "@dx_tools//:tool", &[]).unwrap_err();
    assert_eq!(
        error.to_string(),
        "tool_resolve_failed: build of @dx_tools//:tool failed: exit 1: ERROR: download failed"
    );
}

#[test]
fn resolve_reports_cquery_failures_with_the_label() {
    let bazel = FailingBazel {
        detail: "exit 7: no such target".to_owned(),
    };
    let error = resolve(&bazel, "@dx_tools//:gitleaks", &[]).unwrap_err();
    let text = error.to_string();
    assert!(text.contains("@dx_tools//:gitleaks"), "{text}");
    assert!(text.contains("no such target"), "{text}");
}

#[test]
fn resolve_refuses_a_missing_artifact_file() {
    let bazel = fake_with("/base", "external/gone/tool\n");
    let error = resolve(&bazel, "@dx_tools//:gitleaks", &[]).unwrap_err();
    match error {
        ResolveError::MissingArtifact { label, path } => {
            assert_eq!(label, "@dx_tools//:gitleaks");
            assert!(Path::new(&path).ends_with("external/gone/tool"), "{path}");
        }
        other @ (ResolveError::Usage { .. }
        | ResolveError::BuildFailed { .. }
        | ResolveError::CqueryFailed { .. }
        | ResolveError::NoArtifact { .. }
        | ResolveError::InfoFailed { .. }
        | ResolveError::EnvWrite { .. }) => {
            panic!("missing files must fail closed: {other}")
        }
    }
}

#[test]
fn resolve_rejects_bad_labels_before_touching_bazel() {
    struct PanicBazel;
    impl Bazel for PanicBazel {
        fn build(&self, _label: &str, _args: &[String]) -> Result<(), ResolveError> {
            Err(ResolveError::Usage {
                detail: "build must not run for a bad label".to_owned(),
            })
        }
        fn cquery_files(&self, _label: &str, _args: &[String]) -> Result<String, ResolveError> {
            Err(ResolveError::Usage {
                detail: "cquery must not run for a bad label".to_owned(),
            })
        }
        fn execution_root(&self) -> Result<String, ResolveError> {
            Err(ResolveError::Usage {
                detail: "execution_root must not run for a bad label".to_owned(),
            })
        }
        fn output_base(&self) -> Result<String, ResolveError> {
            Err(ResolveError::Usage {
                detail: "output_base must not run for a bad label".to_owned(),
            })
        }
    }
    let _unused = resolve(&PanicBazel, "not a label", &[]).unwrap_err();
}

#[test]
fn env_file_appends_keep_existing_entries() {
    let dir = dx_test_scratch::tempdir("dx-tool-resolve-");
    let env = dir.path().join("github_env");
    fs::write(&env, "FIRST=1\n").expect("fixture");
    append_env_file(&env, "DX_GITLEAKS_BIN=/base/tool\n").expect("append");
    let text = fs::read_to_string(&env).expect("read");
    assert_eq!(text, "FIRST=1\nDX_GITLEAKS_BIN=/base/tool\n");
}

#[test]
fn every_failure_diagnostic_carries_the_resolve_code() {
    let errors = [
        ResolveError::Usage {
            detail: "bad".to_owned(),
        },
        ResolveError::NoArtifact {
            label: "l".to_owned(),
        },
        ResolveError::InfoFailed {
            key: "output_base".to_owned(),
            detail: "d".to_owned(),
        },
        ResolveError::BuildFailed {
            label: "l".to_owned(),
            detail: "d".to_owned(),
        },
        ResolveError::MissingArtifact {
            label: "l".to_owned(),
            path: "/p".to_owned(),
        },
        ResolveError::EnvWrite {
            var: "V".to_owned(),
            path: "/e".to_owned(),
            detail: "d".to_owned(),
        },
    ];
    for error in errors {
        assert!(
            error.to_string().starts_with("tool_resolve_failed: "),
            "{error}"
        );
    }
}

#[test]
fn resolve_error_kinds_map_to_dx_error_kinds() {
    let usage = dx_error::DxError::from(ResolveError::Usage {
        detail: "x".to_owned(),
    });
    assert_eq!(usage.kind(), dx_error::ErrorKind::Usage);
    let infra = dx_error::DxError::from(ResolveError::NoArtifact {
        label: "//a:b".to_owned(),
    });
    assert_eq!(infra.kind(), dx_error::ErrorKind::Infra);
}

#[test]
fn labels_reject_a_leading_dash_and_control_characters() {
    assert!(validate_label("--output=build").is_err());
    assert!(validate_label("-k").is_err());
    assert!(validate_label("//pkg:tool\0").is_err());
    assert!(validate_label("//pkg:to\u{7}ol").is_err());
    validate_label("@repo//pkg:tool").unwrap();
}

#[test]
fn resolve_refuses_artifact_paths_that_leave_the_root() {
    let dir = dx_test_scratch::tempdir("dx-tool-resolve-");
    let root = dir.path().join("root");
    fs::create_dir_all(&root).expect("root");
    fs::write(dir.path().join("secret"), "x").expect("fixture");
    let outside = dir.path().join("secret").display().to_string();
    let root_text = root.display().to_string();
    for rel in [
        "../secret",
        "bazel-out/../../secret",
        outside.as_str(),
        "C:/Windows/x.exe",
    ] {
        let base = fake_with(&root_text, rel);
        let fake = FakeBazel {
            execution_root: root_text.clone(),
            ..base
        };
        assert!(resolve(&fake, "//pkg:tool", &[]).is_err(), "{rel}");
    }
}

#[test]
fn env_file_appends_start_a_new_line_after_an_unterminated_entry() {
    let dir = dx_test_scratch::tempdir("dx-tool-resolve-");
    let env = dir.path().join("github_env");
    fs::write(&env, "FIRST=1").expect("fixture");
    append_env_file(&env, "SECOND=2\n").expect("append");
    assert_eq!(
        fs::read_to_string(&env).expect("read"),
        "FIRST=1\nSECOND=2\n"
    );
}

#[test]
fn env_file_appends_reject_lines_that_are_not_exactly_one_line() {
    let dir = dx_test_scratch::tempdir("dx-tool-resolve-");
    let env = dir.path().join("github_env");
    for line in ["A=1\nB=2\n", "A=1", "", "A=1\r\n"] {
        assert!(append_env_file(&env, line).is_err(), "{line:?}");
    }
    assert!(!env.exists());
}

#[test]
fn env_lines_reject_nul_in_the_path() {
    let _unused = env_line("TOOL", Path::new("/base/to\0ol")).unwrap_err();
}

#[test]
fn env_lines_reject_paths_that_are_not_utf8() {
    let path = dx_test_scratch::non_utf8_name("/base/", "/tool");
    let _unused = env_line("TOOL", Path::new(&path)).unwrap_err();
}

#[test]
fn env_lines_quote_the_exact_bytes_of_a_non_utf8_path() {
    let path = dx_test_scratch::non_utf8_name("/base/", "\n\x1b[31m/tool");
    let ResolveError::Usage { detail } = env_line("TOOL", Path::new(&path)).unwrap_err() else {
        panic!("non-UTF-8 paths are a usage error");
    };
    let odd = dx_test_scratch::non_utf8_name("", "");
    let odd = odd.as_encoded_bytes().escape_ascii();
    assert_eq!(
        detail,
        format!(r#"resolved path "/base/{odd}\n\x1b[31m/tool" is not valid UTF-8"#)
    );
}

#[test]
fn failure_summaries_are_capped() {
    let long = "x".repeat(100_000);
    assert!(exit_detail(Some(1i32), long.as_bytes()).len() < 1_000);
}
