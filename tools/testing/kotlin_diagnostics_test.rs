#[cfg(test)]
mod tests {
    use dx_testing::{JvmBatch, JvmRun, JvmTool, env_file as file, env_files};
    use std::collections::BTreeMap;
    use std::path::PathBuf;
    use std::sync::LazyLock;

    const KOTLINC: JvmTool = JvmTool {
        entry: "org.jetbrains.kotlin.cli.jvm.K2JVMCompiler.main",
        jars_var: Some("DX_KOTLINC_JARS"),
    };
    const KTFMT: JvmTool = JvmTool {
        entry: "com.facebook.ktfmt.cli.Main.main",
        jars_var: Some("DX_KTFMT_JARS"),
    };

    static RUNS: LazyLock<BTreeMap<&str, JvmRun>> = LazyLock::new(|| {
        let mut batch = JvmBatch::new();
        for (label, source) in [
            ("syntax", "DX_SYNTAX"),
            ("type", "DX_TYPE"),
            ("warning", "DX_WARNING"),
        ] {
            compile(&mut batch, label, &[file(source)], &["DX_STDLIB"]);
        }
        let app = env_files("DX_APP_SRCS");
        compile(&mut batch, "no-gson", &app, &["DX_STDLIB", "DX_GUAVA"]);
        compile(&mut batch, "no-guava", &app, &["DX_STDLIB", "DX_GSON"]);
        let declared = [app, vec![file("DX_CLEAN")]].concat();
        compile(
            &mut batch,
            "declared",
            &declared,
            &["DX_STDLIB", "DX_GSON", "DX_GUAVA"],
        );
        ktfmt(&mut batch, "format-syntax", &["DX_SYNTAX"]);
        ktfmt(&mut batch, "format", &["DX_CLEAN", "DX_FORMAT"]);
        batch.run()
    });

    fn compile(batch: &mut JvmBatch, label: &'static str, sources: &[PathBuf], vars: &[&str]) {
        batch.compile(
            label,
            KOTLINC,
            &["-Werror", "-no-stdlib", "-no-reflect"],
            sources,
            vars,
        );
    }

    fn ktfmt(batch: &mut JvmBatch, label: &'static str, sources: &[&str]) {
        let paths: Vec<String> = sources
            .iter()
            .map(|source| dx_testing::path_text(&file(source)))
            .collect();
        let mut args = vec!["--kotlinlang-style", "--dry-run", "--set-exit-if-changed"];
        args.extend(paths.iter().map(String::as_str));
        batch.call(label, KTFMT, &args);
    }

    #[test]
    fn compiler_syntax_error_is_rejected() {
        let run = &RUNS["syntax"];
        assert!(!run.success());
        assert!(run.combined().contains("error:"), "{}", run.combined());
    }

    #[test]
    fn type_error_is_rejected() {
        let run = &RUNS["type"];
        assert!(!run.success());
        assert!(
            run.combined().contains("type mismatch"),
            "{}",
            run.combined()
        );
    }

    #[test]
    fn compiler_warning_is_an_error() {
        let run = &RUNS["warning"];
        assert!(!run.success());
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
        let formatted = &RUNS["format-syntax"];
        assert!(!formatted.success());
        assert!(
            formatted.combined().contains("Expecting an element"),
            "{}",
            formatted.combined()
        );
    }

    #[test]
    fn only_the_unformatted_source_is_rejected() {
        let run = &RUNS["format"];
        assert!(!run.success());
        assert!(run.stdout.contains("Unformatted.kt"), "{}", run.combined());
        assert!(!run.stdout.contains("Clean.kt"), "{}", run.combined());
    }

    #[test]
    fn app_without_gson_is_rejected() {
        let run = &RUNS["no-gson"];
        assert!(!run.success());
        assert!(
            run.combined().contains("unresolved reference 'gson'"),
            "{}",
            run.combined()
        );
    }

    #[test]
    fn app_without_guava_is_rejected() {
        let run = &RUNS["no-guava"];
        assert!(!run.success());
        assert!(
            run.combined().contains("unresolved reference 'common'"),
            "{}",
            run.combined()
        );
    }

    #[test]
    fn clean_source_and_app_with_declared_dependencies_compile() {
        let run = &RUNS["declared"];
        assert!(run.success(), "{}", run.combined());
    }
}
