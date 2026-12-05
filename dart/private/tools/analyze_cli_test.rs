//! Crate root.
#![expect(
    clippy::disallowed_methods,
    reason = "tests run local programs under the Bazel test timeout"
)]

#[cfg(test)]
mod tests {
    use dx_testing::env_file;
    use std::env;
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::process;
    use std::process::{Command, Output};

    const CLEAN: &str = "void main() {\n  print(1);\n}\n";
    const WARNING: &str = "void main() {\n  var unused = 1;\n}\n";
    const ERROR: &str = "void main() {\n  int x = 'a';\n  print(x);\n}\n";
    const ASTRAL: &str = "void main() {\n  var s = '\u{1F600}'; int x = 'a'; print(s + x);\n}\n";

    struct Project {
        root: PathBuf,
    }

    impl Project {
        fn analyze(&self, paths: &[&Path]) -> Output {
            let bin = env_file("DART");
            Command::new(bin)
                .env_clear()
                .env("DART_SUPPRESS_ANALYTICS", "true")
                .arg("--suppress-analytics")
                .arg("analyze")
                .arg("--format=json")
                .arg(format!("--cache={}", self.root.join(".cache").display()))
                .args(paths)
                .output()
                .expect("spawn")
        }
        fn new(name: &str, options: &str) -> Self {
            let tmp = env::var("TEST_TMPDIR").unwrap_or_else(|_| "/tmp".into());
            let raw_root =
                PathBuf::from(tmp).join(format!("dart_analyze_{}_{name}", process::id()));
            fs::create_dir_all(raw_root.join("lib")).expect("mkdir");
            let root =
                dx_testing::without_verbatim(&fs::canonicalize(raw_root).expect("canonicalize"));
            let project = Self { root };
            drop(project.write("analysis_options.yaml", options));
            project
        }

        fn write(&self, rel: &str, text: &str) -> PathBuf {
            let path = rel
                .split('/')
                .fold(self.root.clone(), |acc, part| acc.join(part));
            fs::write(&path, text).expect("write");
            path
        }
    }

    fn report(out: &Output) -> serde_json::Value {
        serde_json::from_slice(&out.stdout).unwrap_or_else(|error| {
            panic!(
                "json: {error}: {}{}",
                String::from_utf8_lossy(&out.stdout),
                String::from_utf8_lossy(&out.stderr)
            )
        })
    }

    fn diagnostics(out: &Output) -> Vec<serde_json::Value> {
        let value = report(out);
        assert_eq!(value["version"], 1i32);
        value["diagnostics"]
            .as_array()
            .expect("diagnostics")
            .clone()
    }

    #[test]
    fn clean_exits_0() {
        let project = Project::new("clean", "");
        let file = project.write("lib/a.dart", CLEAN);
        let out = project.analyze(&[&file]);
        assert_eq!(out.status.code(), Some(0i32));
        assert_eq!(diagnostics(&out), Vec::<serde_json::Value>::new());
    }

    #[test]
    fn warning_exits_2_and_error_exits_3() {
        let project = Project::new("severity", "");
        let warn = project.write("lib/w.dart", WARNING);
        let out = project.analyze(&[&warn]);
        assert_eq!(out.status.code(), Some(2i32));
        let found = diagnostics(&out);
        assert_eq!(found[0]["severity"], "WARNING");
        assert_eq!(found[0]["code"], "unused_local_variable");
        assert_eq!(found[0]["type"], "STATIC_WARNING");
        assert!(found[0]["problemMessage"].is_string());
        assert_eq!(found[0]["location"]["file"], warn.to_str().unwrap());
        assert_eq!(found[0]["location"]["range"]["start"]["line"], 2i32);
        let bad = project.write("lib/e.dart", ERROR);
        let error_out = project.analyze(&[&bad]);
        assert_eq!(error_out.status.code(), Some(3i32));
        let error_found = diagnostics(&error_out);
        assert_eq!(error_found[0]["severity"], "ERROR");
        assert_eq!(error_found[0]["type"], "COMPILE_TIME_ERROR");
    }

    #[test]
    fn missing_path_exits_64() {
        let project = Project::new("missing", "");
        let out = project.analyze(&[&project.root.join("lib").join("none.dart")]);
        assert_eq!(out.status.code(), Some(64i32));
    }

    #[test]
    fn unlisted_files_are_not_reported() {
        let project = Project::new("unlisted", "");
        let clean = project.write("lib/a.dart", CLEAN);
        drop(project.write("lib/b.dart", ERROR));
        let out = project.analyze(&[&clean]);
        assert_eq!(out.status.code(), Some(0i32));
        assert_eq!(diagnostics(&out), Vec::<serde_json::Value>::new());
    }

    #[test]
    fn listed_options_file_reports_its_own_problems() {
        let project = Project::new("options", "linter:\n  rules:\n    - no_such_lint_rule\n");
        let file = project.write("lib/a.dart", CLEAN);
        let options = project.root.join("analysis_options.yaml");
        let out = project.analyze(&[&options, &file]);
        let found = diagnostics(&out);
        assert!(found.iter().any(|diag| {
            diag["code"] == "undefined_lint"
                && diag["location"]["file"] == options.to_str().unwrap()
        }));
        let unlisted = project.analyze(&[&file]);
        assert_eq!(diagnostics(&unlisted), Vec::<serde_json::Value>::new());
    }

    #[cfg(unix)]
    #[test]
    fn symlinked_scratch_reports_canonical_paths() {
        use std::os::unix::fs::symlink;

        let project = Project::new("link", "");
        let bad = project.write("lib/e.dart", ERROR);
        let link = project.root.join("link");
        symlink(&project.root, &link).expect("symlink");
        let out = project.analyze(&[&link.join("lib/e.dart")]);
        let found = diagnostics(&out);
        assert_eq!(found[0]["location"]["file"], bad.to_str().unwrap());
    }

    #[test]
    fn columns_count_utf16_units() {
        let project = Project::new("utf16", "");
        let file = project.write("lib/a.dart", ASTRAL);
        let out = project.analyze(&[&file]);
        let found = diagnostics(&out);
        let invalid = found
            .iter()
            .find(|diag| diag["code"] == "invalid_assignment")
            .expect("invalid_assignment");
        let line = ASTRAL.lines().nth(1).expect("line");
        let scalars = line.find("'a'").expect("literal");
        let before = line.get(..scalars).expect("string slice within bounds");
        let utf16 = u64::try_from(before.encode_utf16().count()).expect("column fits u64") + 1;
        assert_eq!(invalid["location"]["range"]["start"]["column"], utf16);
    }
}
