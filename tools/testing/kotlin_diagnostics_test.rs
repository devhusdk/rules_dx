#[cfg(test)]
mod tests {
    use dx_testing::env_file as file;
    use std::path::PathBuf;

    fn compile(label: &str, sources: &[PathBuf], vars: &[&str]) -> dx_testing::Run {
        dx_testing::compile_jvm(
            "DX_KOTLINC",
            label,
            &["-Werror", "-no-stdlib", "-no-reflect"],
            sources,
            vars,
        )
    }

    fn kotlinc(label: &str, source: &str) -> dx_testing::Run {
        compile(label, &[file(source)], &["DX_STDLIB"])
    }

    fn ktfmt(sources: &[&str]) -> dx_testing::Run {
        let paths: Vec<String> = sources
            .iter()
            .map(|source| dx_testing::path_text(&file(source)))
            .collect();
        let mut args = vec!["--kotlinlang-style", "--dry-run", "--set-exit-if-changed"];
        args.extend(paths.iter().map(String::as_str));
        dx_testing::run(&file("DX_KTFMT"), &args, &[]).expect("ktfmt runs")
    }

    #[test]
    fn compiler_syntax_error_is_rejected() {
        let run = kotlinc("syntax", "DX_SYNTAX");
        assert!(!run.status.success());
        assert!(run.combined().contains("error:"), "{}", run.combined());
    }

    #[test]
    fn type_error_is_rejected() {
        let run = kotlinc("type", "DX_TYPE");
        assert!(!run.status.success());
        assert!(
            run.combined().contains("type mismatch"),
            "{}",
            run.combined()
        );
    }

    #[test]
    fn compiler_warning_is_an_error() {
        let run = kotlinc("warning", "DX_WARNING");
        assert!(!run.status.success());
        assert!(
            run.combined().contains("nchecked cast"),
            "{}",
            run.combined()
        );
        assert!(
            run.combined()
                .contains("warnings found and -Werror specified"),
            "{}",
            run.combined()
        );
    }

    #[test]
    fn syntax_error_is_rejected() {
        let formatted = ktfmt(&["DX_SYNTAX"]);
        assert!(!formatted.status.success());
        assert!(
            formatted.combined().contains("Expecting an element"),
            "{}",
            formatted.combined()
        );
    }

    #[test]
    fn only_the_unformatted_source_is_rejected() {
        let run = ktfmt(&["DX_CLEAN", "DX_FORMAT"]);
        assert!(!run.status.success());
        assert!(run.stdout.contains("Unformatted.kt"), "{}", run.combined());
        assert!(!run.stdout.contains("Clean.kt"), "{}", run.combined());
    }

    #[test]
    fn app_without_gson_is_rejected() {
        let run = compile(
            "no-gson",
            &dx_testing::env_files("DX_APP_SRCS"),
            &["DX_STDLIB", "DX_GUAVA"],
        );
        assert!(!run.status.success());
        assert!(
            run.combined().contains("unresolved reference 'gson'"),
            "{}",
            run.combined()
        );
    }

    #[test]
    fn app_without_guava_is_rejected() {
        let run = compile(
            "no-guava",
            &dx_testing::env_files("DX_APP_SRCS"),
            &["DX_STDLIB", "DX_GSON"],
        );
        assert!(!run.status.success());
        assert!(
            run.combined().contains("unresolved reference 'common'"),
            "{}",
            run.combined()
        );
    }

    #[test]
    fn clean_source_and_app_with_declared_dependencies_compile() {
        let mut sources = dx_testing::env_files("DX_APP_SRCS");
        sources.push(file("DX_CLEAN"));
        let run = compile("declared", &sources, &["DX_STDLIB", "DX_GSON", "DX_GUAVA"]);
        assert!(run.status.success(), "{}", run.combined());
    }
}
