#[cfg(test)]
mod tests {
    use dx_testing::{RootPath, Run, Staged, env_file as file, env_text};
    use std::sync::LazyLock;

    static ACCEPTED: LazyLock<Run> = LazyLock::new(|| tsc(&["DX_CLEAN", "DX_ISOLATED"], &[]));

    static REJECTED: LazyLock<Run> = LazyLock::new(|| tsc(&["DX_TYPE", "DX_MISSING_DEP"], &[]));

    static ISOLATED: LazyLock<Run> = LazyLock::new(|| {
        tsc(
            &["DX_CLEAN", "DX_ISOLATED"],
            &["--declaration", "--isolatedDeclarations"],
        )
    });

    fn tsc(sources: &[&str], extra: &[&str]) -> Run {
        let paths: Vec<String> = sources
            .iter()
            .map(|source| dx_testing::path_text(&file(source)))
            .collect();
        let mut args = vec![
            "--noEmit",
            "--strict",
            "--skipLibCheck",
            "--target",
            "ES2022",
            "--module",
            "ESNext",
            "--moduleResolution",
            "Bundler",
            "--typeRoots",
            "node_modules/@types",
        ];
        args.extend_from_slice(extra);
        args.extend(paths.iter().map(String::as_str));
        dx_testing::run(&file("DX_TSC"), &args, &[]).expect("tsc runs")
    }

    fn findings<'run>(run: &'run Run, source: &str) -> Vec<&'run str> {
        let path = file(source);
        let name = path
            .file_name()
            .and_then(|name| name.to_str())
            .expect("the source has a name");
        let mark = format!("{name}(");
        run.stdout
            .lines()
            .filter(|line| line.contains(&mark))
            .collect()
    }

    fn assert_rejected(run: &Run, source: &str, code: &str) {
        assert!(!run.status.success());
        let found = findings(run, source);
        assert!(
            found.iter().any(|line| line.contains(code)),
            "{}",
            run.combined()
        );
    }

    fn biome(command: &str, source: &str, config: &str) -> Run {
        let inputs = [source, config, "DX_CONFIG_BASE"].map(|var| RootPath::new(&env_text(var)));
        let staged = Staged::copy(&inputs);
        let [path, config_path, _] = inputs.map(|input| staged.path(&input));
        let config_arg = format!("--config-path={config_path}");
        dx_testing::run(
            &file("DX_BIOME"),
            &[command, config_arg.as_str(), path.as_str()],
            &[],
        )
        .expect("biome runs")
    }

    #[test]
    fn clean_source_typechecks_lints_and_formats() {
        assert!(ACCEPTED.status.success(), "{}", ACCEPTED.combined());
        assert_eq!(findings(&ISOLATED, "DX_CLEAN"), Vec::<&str>::new());
        let linted = biome("lint", "DX_CLEAN", "DX_CONFIG");
        assert!(linted.status.success(), "{}", linted.combined());
        let formatted = biome("format", "DX_CLEAN", "DX_CONFIG");
        assert!(formatted.status.success(), "{}", formatted.combined());
    }

    #[test]
    fn syntax_error_is_rejected() {
        assert_rejected(&tsc(&["DX_SYNTAX"], &[]), "DX_SYNTAX", "TS1109");
        let formatted = biome("format", "DX_SYNTAX", "DX_CONFIG");
        assert!(!formatted.status.success());
    }

    #[test]
    fn type_error_is_rejected() {
        assert_rejected(&REJECTED, "DX_TYPE", "TS2322");
    }

    #[test]
    fn unresolvable_dependency_is_rejected() {
        assert_rejected(&REJECTED, "DX_MISSING_DEP", "TS2307");
    }

    #[test]
    fn isolated_declarations_mode_rejects_an_inferred_export() {
        assert!(ACCEPTED.status.success(), "{}", ACCEPTED.combined());
        assert_rejected(&ISOLATED, "DX_ISOLATED", "TS9007");
    }

    #[test]
    fn lint_finding_is_an_error_in_both_languages() {
        for var in ["DX_LINT_TS", "DX_LINT_JS"] {
            let run = biome("lint", var, "DX_CONFIG");
            assert!(!run.status.success(), "{var}");
            assert!(
                run.combined().contains("noDoubleEquals"),
                "{var}: {}",
                run.combined()
            );
        }
    }

    #[test]
    fn unformatted_source_is_rejected() {
        let run = biome("format", "DX_FORMAT", "DX_CONFIG");
        assert!(!run.status.success());
        assert!(
            run.combined().contains("Formatter would have printed"),
            "{}",
            run.combined()
        );
    }

    #[test]
    fn the_consumer_config_changes_the_verdict() {
        let repo_cfg = biome("format", "DX_CLEAN", "DX_CONFIG");
        assert!(repo_cfg.status.success(), "{}", repo_cfg.combined());
        let other = biome("format", "DX_CLEAN", "DX_OTHER_CONFIG");
        assert!(!other.status.success());
        assert!(
            other.combined().contains("Formatter would have printed"),
            "{}",
            other.combined()
        );
    }
}
