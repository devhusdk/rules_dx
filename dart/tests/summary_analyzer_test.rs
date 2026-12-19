use dx_testing::CommandExt as _;
use std::fs;
use std::path::Path;
use std::process::Command;

use dx_testing::env_file;
use serde_json::Value;

const PLUGINS: &str = "plugins:\n  some_plugin: ^1.0.0\n";

const LEGACY_PLUGINS: &str = "analyzer:\n  plugins:\n    - custom_lint\n";

const EXCLUDES_GENERATED: &str = "analyzer:\n  exclude:\n    - \"**/*.g.dart\"\n";

const PACKAGE_CONFIG: &str = r#"{"configVersion": 2, "packages": [{"name": "app", "rootUri": "../", "packageUri": "lib/", "languageVersion": "3.13"}]}"#;

const CLEAN: &str = "int a = 1;\n";

const TYPE_ERROR: &str = "int a = 'not an int';\n";

struct Case {
    name: &'static str,
    options: &'static str,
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
        files: &[("lib/a.dart", CLEAN), ("README.md", "app\n")],
        named: &["lib/a.dart", "README.md"],
        flags: &["--no-plugins"],
        code: 64,
        reported: None,
        says: "README.md",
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

fn run(case: &Case) {
    let (_scratch, root) = dx_testing::canonical_tempdir("summary_analyzer");
    write(
        &root,
        "pubspec.yaml",
        "name: app\nenvironment:\n  sdk: ^3.13.0\n",
    );
    write(&root, ".dart_tool/package_config.json", PACKAGE_CONFIG);
    write(&root, "analysis_options.yaml", case.options);
    write(&root, "fetched_packages.txt", "");
    for (rel, text) in case.files {
        write(&root, rel, text);
    }
    let report = root.join("report.json");
    let out = Command::new(env_file("SUMMARY_ANALYZER"))
        .env_clear()
        .arg("analyze")
        .arg("--project")
        .arg(&root)
        .arg("--sdk-summary")
        .arg(env_file("SDK_SUMMARY"))
        .arg("--json")
        .arg(&report)
        .args(case.flags)
        .arg("--")
        .args(case.named.iter().map(|rel| root.join(rel)))
        .run_output()
        .expect("spawn the summary analyzer");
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
fn summary_analyzer_reports_only_named_files_and_runs_without_plugins() {
    for case in CASES {
        run(case);
    }
}
