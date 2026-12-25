use dx_testing::CommandExt as _;
use std::ffi::OsString;
use std::fs;
use std::path::Path;
use std::process::{Command, Output};

use dx_testing::env_file;
use serde_json::Value;

const PLUGINS: &str = "plugins:\n  some_plugin: ^1.0.0\n";

const LEGACY_PLUGINS: &str = "analyzer:\n  plugins:\n    - custom_lint\n";

const EXCLUDES_GENERATED: &str = "analyzer:\n  exclude:\n    - \"**/*.g.dart\"\n";

const PACKAGE_CONFIG: &str = r#"{"configVersion": 2, "packages": [{"name": "app", "rootUri": "../", "packageUri": "lib/", "languageVersion": "3.13"}]}"#;

const PREFERS_RELATIVE: &str = "linter:\n  rules:\n    - prefer_relative_imports\n";

const PACKAGE_IMPORTS: &str = "import 'package:app/b.dart';\n// ignore: prefer_relative_imports\nimport 'package:app/c.dart';\nimport 'd.dart';\n\nint a = b + c + d;\n";

const CLEAN: &str = "int a = 1;\n";

const TYPE_ERROR: &str = "int a = 'not an int';\n";

struct Case {
    name: &'static str,
    options: &'static str,
    other_target: &'static [(&'static str, &'static str)],
    files: &'static [(&'static str, &'static str)],
    named: &'static [&'static str],
    flags: &'static [&'static str],
    code: i32,
    reported: Option<&'static [&'static str]>,
    says: &'static str,
}

const CASES: &[Case] = &[
    Case {
        name: "plugins refuse the project",
        options: PLUGINS,
        other_target: &[],
        files: &[("lib/a.dart", CLEAN)],
        named: &["analysis_options.yaml", "lib/a.dart"],
        flags: &[],
        code: 4,
        reported: None,
        says: "some_plugin",
    },
    Case {
        name: "no-plugins analyzes without them",
        options: PLUGINS,
        other_target: &[],
        files: &[("lib/a.dart", TYPE_ERROR)],
        named: &["analysis_options.yaml", "lib/a.dart"],
        flags: &["--no-plugins"],
        code: 3,
        reported: Some(&["invalid_assignment"]),
        says: "",
    },
    Case {
        name: "legacy plugins refuse the project",
        options: LEGACY_PLUGINS,
        other_target: &[],
        files: &[("lib/a.dart", CLEAN)],
        named: &["analysis_options.yaml", "lib/a.dart"],
        flags: &[],
        code: 4,
        reported: None,
        says: "custom_lint",
    },
    Case {
        name: "no-plugins reports legacy plugins as deprecated",
        options: LEGACY_PLUGINS,
        other_target: &[],
        files: &[("lib/a.dart", CLEAN)],
        named: &["analysis_options.yaml", "lib/a.dart"],
        flags: &["--no-plugins"],
        code: 2,
        reported: Some(&["analysis_options_deprecated_plugins"]),
        says: "",
    },
    Case {
        name: "only the named files are analyzed",
        options: "",
        other_target: &[],
        files: &[("lib/a.dart", CLEAN), ("lib/b.dart", TYPE_ERROR)],
        named: &["lib/a.dart"],
        flags: &["--no-plugins"],
        code: 0,
        reported: Some(&[]),
        says: "",
    },
    Case {
        name: "a named file the options exclude is analyzed",
        options: EXCLUDES_GENERATED,
        other_target: &[],
        files: &[("lib/a.g.dart", TYPE_ERROR)],
        named: &["lib/a.g.dart"],
        flags: &["--no-plugins"],
        code: 3,
        reported: Some(&["invalid_assignment"]),
        says: "",
    },
    Case {
        name: "a missing named file fails",
        options: "",
        other_target: &[],
        files: &[("lib/a.dart", CLEAN)],
        named: &["lib/a.dart", "lib/gone.dart"],
        flags: &["--no-plugins"],
        code: 64,
        reported: None,
        says: "lib/gone.dart",
    },
    Case {
        name: "a named file the analyzer does not read fails",
        options: "",
        other_target: &[],
        files: &[("lib/a.dart", CLEAN), ("README.md", "app\n")],
        named: &["lib/a.dart", "README.md"],
        flags: &["--no-plugins"],
        code: 64,
        reported: None,
        says: "README.md",
    },
    Case {
        name: "package imports of another target in the same package are reported",
        options: PREFERS_RELATIVE,
        other_target: &[
            ("lib/b.dart", "int b = 1;\n"),
            ("lib/c.dart", "int c = 1;\n"),
            ("lib/d.dart", "int d = 1;\n"),
        ],
        files: &[("lib/a.dart", PACKAGE_IMPORTS)],
        named: &["lib/a.dart"],
        flags: &["--no-plugins"],
        code: 0,
        reported: Some(&["prefer_relative_imports"]),
        says: "",
    },
];

fn codes(report: &Value) -> Vec<String> {
    report["diagnostics"]
        .as_array()
        .expect("diagnostics")
        .iter()
        .map(|diagnostic| diagnostic["code"].as_str().expect("code").to_owned())
        .collect()
}

fn write(root: &Path, rel: &str, text: &str) {
    let path = root.join(rel);
    fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
    fs::write(path, text).expect("write");
}

fn stage(root: &Path, options: &str, files: &[(&str, &str)]) {
    write(
        root,
        "pubspec.yaml",
        "name: app\nenvironment:\n  sdk: ^3.13.0\n",
    );
    write(root, ".dart_tool/package_config.json", PACKAGE_CONFIG);
    write(root, "analysis_options.yaml", options);
    write(root, "fetched_packages.txt", "");
    for (rel, text) in files {
        write(root, rel, text);
    }
}

fn run_analyzer(command: &str, project: &Path, args: &[OsString]) -> Output {
    Command::new(env_file("SUMMARY_ANALYZER"))
        .env_clear()
        .arg(command)
        .arg("--project")
        .arg(project)
        .arg("--sdk-summary")
        .arg(env_file("SDK_SUMMARY"))
        .args(args)
        .run_output()
        .expect("spawn the summary analyzer")
}

fn summarize(case: &Case, project: &Path, summary: &Path) {
    stage(project, case.options, case.other_target);
    let out = run_analyzer(
        "summarize",
        project,
        &[
            "--file".into(),
            project.join("lib").into(),
            "--out".into(),
            summary.into(),
        ],
    );
    assert!(
        out.status.success(),
        "{}: {}",
        case.name,
        String::from_utf8_lossy(&out.stderr)
    );
}

fn run(case: &Case) {
    let (_scratch, scratch) = dx_testing::canonical_tempdir("summary_analyzer");
    let root = scratch.join("target");
    stage(&root, case.options, case.files);
    let report = scratch.join("report.json");
    let mut args: Vec<OsString> = vec!["--json".into(), report.clone().into()];
    if !case.other_target.is_empty() {
        let summary = scratch.join("other_target.sum");
        summarize(case, &scratch.join("other_target"), &summary);
        args.extend(["--summary".into(), summary.into()]);
    }
    args.extend(case.flags.iter().map(OsString::from));
    args.push("--".into());
    args.extend(case.named.iter().map(|rel| root.join(rel).into()));
    let out = run_analyzer("analyze", &root, &args);
    let said = String::from_utf8_lossy(&out.stderr).replace('\\', "/");
    assert_eq!(out.status.code(), Some(case.code), "{}: {said}", case.name);
    assert!(said.contains(case.says), "{}: {said}", case.name);
    let written = fs::read(&report)
        .ok()
        .map(|bytes| codes(&serde_json::from_slice(&bytes).expect("report json")));
    assert_eq!(
        written,
        case.reported
            .map(|reported| reported.iter().map(|&code| code.to_owned()).collect()),
        "{}: {said}",
        case.name
    );
}

#[test]
fn summary_analyzer_reports_named_files_against_summaries() {
    for case in CASES {
        run(case);
    }
}
