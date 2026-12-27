#[cfg(test)]
mod tests {
    fn ldc(args: &[&str], source_env: &str) -> dx_testing::Run {
        let source_path = dx_testing::env_file(source_env);
        let source = source_path.to_string_lossy();
        let mut all = args.to_vec();
        all.push(source.as_ref());
        dx_testing::run(&dx_testing::env_file("DX_LDC"), &all, &[]).expect("ldc runs")
    }

    fn ldc_and_frontend_version(compiler_env: &str) -> String {
        let run = dx_testing::run(&dx_testing::env_file(compiler_env), &["--version"], &[])
            .expect("ldc runs");
        assert!(run.status.success(), "{}", run.combined());
        let output = run.combined();
        let (versions, _llvm) = output
            .split_once(" and LLVM ")
            .expect("the version names the frontend before LLVM");
        versions.to_owned()
    }

    #[test]
    fn our_compiler_reports_the_official_ldc_and_frontend_version() {
        assert_eq!(
            ldc_and_frontend_version("DX_LDC"),
            ldc_and_frontend_version("DX_OFFICIAL_LDC")
        );
    }

    #[test]
    fn compile_error_names_file_and_line() {
        let run = ldc(&["-c", "-o-"], "DX_COMPILE_ERROR");
        assert!(!run.status.success());
        assert!(
            run.combined()
                .contains("compile_error.d(3): Error: cannot implicitly convert"),
            "{}",
            run.combined()
        );
    }

    #[test]
    fn missing_dependency_cannot_be_read() {
        let run = ldc(&["-c", "-o-"], "DX_MISSING_DEP");
        assert!(!run.status.success());
        assert!(
            run.combined()
                .contains("missing_dep.d(1): Error: unable to read module `module_name`"),
            "{}",
            run.combined()
        );
    }

    #[test]
    fn failing_unittest_assert_reports_its_line() {
        let run = ldc(&["-unittest", "-c", "-o-"], "DX_FAILING_UNITTEST");
        assert!(!run.status.success());
        assert!(
            run.combined()
                .contains("failing_unittest.d(8): Error: static assert"),
            "{}",
            run.combined()
        );
    }
}
