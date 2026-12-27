#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::Path;

    fn stage(dir: &Path) {
        for (env, name) in [
            ("DX_TSCONFIG_BASE", "tsconfig.json"),
            ("DX_TSCONFIG_GOOD", "tsconfig_good.json"),
            ("DX_TSCONFIG_CLEAN", "tsconfig_clean.json"),
            ("DX_TSCONFIG_MAPS", "maps.tsconfig.json"),
            ("DX_TSCONFIG_MAPPED", "tsconfig_mapped.json"),
            ("DX_SRC_GOOD", "good.ts"),
            ("DX_SRC_CLEAN", "clean.ts"),
            ("DX_SRC_BAD", "bad.ts"),
        ] {
            let from = dx_testing::env_file(env);
            let _bytes = fs::copy(&from, dir.join(name))
                .unwrap_or_else(|error| panic!("cannot stage {}: {error}", from.display()));
        }
    }

    fn list_files(dir: &Path, config: &str) -> (bool, Vec<String>, String) {
        let tsc = dx_testing::env_file("DX_TSC");
        let project = dir.join(config);
        let run = dx_testing::run(
            &tsc,
            &[
                "--listFilesOnly",
                "--noEmit",
                "-p",
                project.to_str().unwrap(),
            ],
            &[],
        )
        .expect("tsc must execute");
        let root = dx_path::posix(dir);
        let files = run
            .stdout
            .lines()
            .map(|line| dx_path::posix_str(line.trim()))
            .filter_map(|line| {
                line.strip_prefix(root.as_str())
                    .map(|rest| rest.trim_start_matches('/').to_owned())
            })
            .collect();
        (run.status.success(), files, run.combined())
    }

    #[test]
    fn scoped_tsconfig_lists_only_its_own_sources() {
        let dir_guard = dx_test_scratch::tempdir("scoped-boundary");
        let dir = dir_guard.path();
        stage(dir);

        let (_, inherited, _) = list_files(dir, "tsconfig.json");
        assert!(
            inherited.iter().any(|file| file == "bad.ts"),
            "control: inherited include must see bad.ts, saw {inherited:?}"
        );

        let (good_ok, good, good_output) = list_files(dir, "tsconfig_good.json");
        assert!(good_ok, "good must typecheck beside bad.ts:\n{good_output}");
        assert_eq!(good, vec!["good.ts"], "good root files");

        let (clean_ok, clean, clean_output) = list_files(dir, "tsconfig_clean.json");
        assert!(
            clean_ok,
            "clean must typecheck beside bad.ts:\n{clean_output}"
        );
        assert_eq!(clean, vec!["clean.ts"], "clean root files");
    }

    #[test]
    fn only_output_options_differ_from_the_inherited_config() {
        let dir_guard = dx_test_scratch::tempdir("scoped-options");
        let dir = dir_guard.path();
        stage(dir);
        let project = dir.join("tsconfig_mapped.json");
        let run = dx_testing::run(
            &dx_testing::env_file("DX_TSC"),
            &["--showConfig", "-p", project.to_str().unwrap()],
            &[],
        )
        .expect("tsc must execute");
        assert!(run.status.success(), "{}", run.combined());
        let config: serde_json::Value = serde_json::from_str(&run.stdout).unwrap();
        assert_eq!(
            config["compilerOptions"]["noImplicitReturns"], true,
            "{config}"
        );
        assert_eq!(config["compilerOptions"]["sourceMap"], false, "{config}");
    }
}
