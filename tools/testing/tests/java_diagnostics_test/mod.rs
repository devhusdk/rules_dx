#[cfg(test)]
mod tests {
    use dx_testing::{JvmBatch, JvmRun, JvmTool, env_file as file, env_files, path_text};
    use std::collections::BTreeMap;
    use std::fs;
    use std::path::PathBuf;
    use std::sync::LazyLock;

    const FORMATTER: JvmTool = JvmTool {
        entry: "com.google.googlejavaformat.java.Main.main",
        jars_var: Some("DX_FORMATTER_JARS"),
    };
    const JAVAC: JvmTool = JvmTool {
        entry: "com.sun.tools.javac.Main.compile",
        jars_var: None,
    };
    const PMD: JvmTool = JvmTool {
        entry: "net.sourceforge.pmd.cli.PmdCli.mainWithoutExit",
        jars_var: Some("DX_PMD_JARS"),
    };

    static RUNS: LazyLock<BTreeMap<&str, JvmRun>> = LazyLock::new(|| {
        let mut batch = JvmBatch::new();
        for (label, source) in [
            ("clean", "DX_CLEAN"),
            ("syntax", "DX_SYNTAX"),
            ("type", "DX_TYPE"),
            ("warning", "DX_WARNING"),
        ] {
            compile(&mut batch, label, &[file(source)], &[]);
        }
        let app = env_files("DX_APP_SRCS");
        compile(&mut batch, "no-gson", &app, &["DX_GUAVA", "DX_ANNOTATIONS"]);
        compile(&mut batch, "no-guava", &app, &["DX_GSON", "DX_ANNOTATIONS"]);
        compile(
            &mut batch,
            "declared",
            &app,
            &["DX_GSON", "DX_GUAVA", "DX_ANNOTATIONS"],
        );
        pmd(&mut batch, "lint-clean", "DX_CLEAN");
        pmd(&mut batch, "lint", "DX_LINT");
        format_check(&mut batch, "format-clean", "DX_CLEAN");
        format_check(&mut batch, "format", "DX_FORMAT");
        batch.run()
    });

    fn compile(batch: &mut JvmBatch, label: &'static str, sources: &[PathBuf], vars: &[&str]) {
        batch.compile(
            label,
            JAVAC,
            &["-Xlint:all", "-Werror", "-proc:none"],
            sources,
            vars,
        );
    }

    fn pmd(batch: &mut JvmBatch, label: &'static str, source: &str) {
        let dir = batch.scratch().join(label);
        fs::create_dir_all(&dir).expect("create the PMD directory");
        let ruleset = dir.join("ruleset.xml");
        fs::write(
            &ruleset,
            "<?xml version=\"1.0\"?>\n<ruleset name=\"t\" xmlns=\"http://pmd.sourceforge.net/ruleset/2.0.0\">\n  <description>t</description>\n  <rule ref=\"category/java/codestyle.xml/UnnecessaryImport\"/>\n</ruleset>\n",
        )
        .expect("write ruleset");
        let original = file(source);
        let copy = dir.join(original.file_name().expect("source has a file name"));
        let _bytes = fs::copy(&original, &copy).expect("copy source");
        batch.call(
            label,
            PMD,
            &[
                "check",
                "--no-cache",
                "--rulesets",
                &path_text(&ruleset),
                "--dir",
                &path_text(&copy),
            ],
        );
    }

    fn format_check(batch: &mut JvmBatch, label: &'static str, source: &str) {
        batch.call(
            label,
            FORMATTER,
            &[
                "--dry-run",
                "--set-exit-if-changed",
                &path_text(&file(source)),
            ],
        );
    }

    #[test]
    fn clean_source_compiles_lints_and_formats() {
        let built = &RUNS["clean"];
        assert!(built.success(), "{}", built.combined());
        let linted = &RUNS["lint-clean"];
        assert!(linted.success(), "{}", linted.combined());
        let formatted = &RUNS["format-clean"];
        assert!(formatted.success(), "{}", formatted.combined());
    }

    #[test]
    fn syntax_error_is_rejected() {
        let run = &RUNS["syntax"];
        assert!(!run.success());
        assert!(run.stderr.contains("';' expected"), "{}", run.stderr);
    }

    #[test]
    fn type_error_is_rejected() {
        let run = &RUNS["type"];
        assert!(!run.success());
        assert!(run.stderr.contains("incompatible types"), "{}", run.stderr);
    }

    #[test]
    fn compiler_warning_is_an_error() {
        let run = &RUNS["warning"];
        assert!(!run.success());
        assert!(run.stderr.contains("[rawtypes]"), "{}", run.stderr);
    }

    #[test]
    fn lint_finding_is_an_error() {
        let run = &RUNS["lint"];
        assert!(!run.success());
        assert!(
            run.combined().contains("Unused import"),
            "{}",
            run.combined()
        );
    }

    #[test]
    fn unformatted_source_is_rejected() {
        let run = &RUNS["format"];
        assert!(!run.success());
        assert!(
            run.stdout.contains("Unformatted.java"),
            "{}",
            run.combined()
        );
    }

    #[test]
    fn app_without_gson_is_rejected() {
        let run = &RUNS["no-gson"];
        assert!(!run.success());
        assert!(
            run.stderr
                .contains("package com.google.gson does not exist"),
            "{}",
            run.stderr
        );
    }

    #[test]
    fn app_without_guava_is_rejected() {
        let run = &RUNS["no-guava"];
        assert!(!run.success());
        assert!(
            run.stderr
                .contains("package com.google.common.collect does not exist"),
            "{}",
            run.stderr
        );
    }

    #[test]
    fn app_with_declared_dependencies_compiles() {
        let run = &RUNS["declared"];
        assert!(run.success(), "{}", run.combined());
    }
}
