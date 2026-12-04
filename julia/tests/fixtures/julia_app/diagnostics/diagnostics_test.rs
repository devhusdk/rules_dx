//! Crate root.

#[cfg(test)]
mod tests {
    use core::slice;
    use std::env;
    use std::fs;
    use std::path::{Path, PathBuf};

    fn julia_bin() -> PathBuf {
        let file = dx_testing::env_file("DX_JULIA_PATH_FILE");
        let key = fs::read_to_string(file).expect("julia path file is readable");
        if let Some(dir) = env::var_os("RUNFILES_DIR") {
            let direct = PathBuf::from(dir).join(&key);
            if direct.exists() {
                return direct;
            }
        }
        dx_testing::resolve_runfiles(&key)
    }

    fn julia(home: &Path, args: &[&str]) -> dx_testing::Run {
        let depot = home.join("depot");
        let vars = [
            ("HOME", home.to_string_lossy().into_owned()),
            ("USERPROFILE", home.to_string_lossy().into_owned()),
            ("JULIA_DEPOT_PATH", depot.to_string_lossy().into_owned()),
        ];
        let env: Vec<(&str, &str)> = vars
            .iter()
            .map(|entry| (entry.0, entry.1.as_str()))
            .collect();
        dx_testing::run(&julia_bin(), args, &env).expect("julia runs")
    }

    fn run_file(name: &str, var: &str) -> dx_testing::Run {
        let scratch = dx_test_scratch::scratch(name).unwrap();
        let home = scratch.path();
        let path = dx_testing::env_file(var).to_string_lossy().into_owned();
        let run = julia(home, &["--startup-file=no", "--color=no", path.as_str()]);
        assert!(
            !home.join(".julia").exists(),
            "julia created a user depot in {}",
            home.display()
        );
        run
    }

    fn format_check(paths: &[String]) -> dx_testing::Run {
        let mut args = vec!["--check"];
        args.extend(paths.iter().map(String::as_str));
        dx_testing::run(&dx_testing::env_file("DX_FORMAT"), &args, &[]).expect("julia_format runs")
    }

    #[test]
    fn clean_source_runs() {
        let run = run_file("clean", "DX_CLEAN");
        assert!(run.status.success(), "{}", run.combined());
        assert_eq!(run.stdout.trim(), "Hello, julia!");
    }

    #[test]
    fn syntax_error_is_rejected_with_its_position() {
        let run = run_file("syntax", "DX_SYNTAX");
        assert!(!run.status.success());
        assert!(run.stderr.contains("ParseError:"), "{}", run.stderr);
        assert!(run.stderr.contains("syntax_error.jl:3:1"), "{}", run.stderr);
        assert!(run.stderr.contains("invalid identifier"), "{}", run.stderr);
    }

    #[test]
    fn runtime_error_names_the_line() {
        let run = run_file("runtime", "DX_RUNTIME");
        assert!(!run.status.success());
        assert!(run.stderr.contains("boom 1"), "{}", run.stderr);
        assert!(run.stderr.contains("runtime_error.jl:2"), "{}", run.stderr);
        assert!(run.stderr.contains("runtime_error.jl:5"), "{}", run.stderr);
    }

    #[test]
    fn missing_dependency_is_reported() {
        let run = run_file("missing", "DX_MISSING_DEP");
        assert!(!run.status.success());
        assert!(
            run.stderr.contains("Package OrderedCollections not found"),
            "{}",
            run.stderr
        );
    }

    #[test]
    fn unformatted_source_fails_the_format_check() {
        let path = dx_testing::env_file("DX_UNFORMATTED")
            .to_string_lossy()
            .into_owned();
        let run = format_check(slice::from_ref(&path));
        assert_eq!(run.status.code(), Some(1i32), "{}", run.combined());
        assert_eq!(run.stdout.trim(), path);
    }

    #[test]
    fn example_sources_are_formatted() {
        let srcs = env::var("DX_FORMAT_SRCS").expect("DX_FORMAT_SRCS is set");
        let paths: Vec<String> = srcs
            .split_whitespace()
            .map(|rel| {
                dx_testing::resolve_runfiles(rel)
                    .to_string_lossy()
                    .into_owned()
            })
            .collect();
        assert!(paths.len() > 5);
        let run = format_check(&paths);
        assert!(run.status.success(), "{}", run.combined());
    }
}
