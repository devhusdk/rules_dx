#[cfg(test)]
mod tests {
    use dx_testing::{env_rlocation, runfiles_manifest, scratch_dir};
    use std::fs;
    use std::path::Path;
    use std::process::{Command, Output};

    type Listed = dyn Fn(&str, &Path) -> Option<String>;

    const ARGUMENTS: [&str; 2] = ["plain", "two words"];

    fn start(case: &str, listed: &Listed) -> Output {
        let mut configs = 0;
        let lines: Vec<String> = runfiles_manifest()
            .lines()
            .filter_map(|line| match line.split_once(' ') {
                Some((name, file))
                    if name.contains("/launcher_probe") && name.ends_with("_config.toml") =>
                {
                    configs += 1;
                    listed(name, Path::new(file))
                }
                _ => Some(line.to_owned()),
            })
            .collect();
        assert_eq!(configs, 1, "{case}: configs in the manifest");
        let manifest = scratch_dir(case).join("MANIFEST");
        fs::write(&manifest, lines.join("\n")).expect("write the manifest");
        Command::new(env_rlocation("DX_PROGRAM"))
            .args(ARGUMENTS)
            .env("RUNFILES_MANIFEST_FILE", manifest)
            .output()
            .expect("start the program")
    }

    fn reads(case: &str, output: &Output) -> u64 {
        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert_eq!(output.status.code(), Some(3), "{case}: {stdout}{stderr}");
        let mut lines = stdout.lines();
        let count = lines.next().and_then(|line| line.parse().ok());
        assert_eq!(lines.collect::<Vec<_>>(), ARGUMENTS, "{case}");
        count.unwrap_or_else(|| panic!("{case}: no read count in {stdout}"))
    }

    #[test]
    fn a_program_starts_with_its_arguments_and_exit_code() {
        let spaced = |name: &str, file: &Path| {
            let copy = scratch_dir("a copy").join("config.toml");
            let _copied = fs::copy(file, &copy).expect("copy the config");
            Some(format!("{name} {}", copy.display()))
        };
        let below_directory = |name: &str, file: &Path| {
            let (directory, _) = name.rsplit_once('/').expect("a directory");
            Some(format!(
                "{directory} {}",
                file.parent().expect("a directory").display()
            ))
        };
        let unchanged = |name: &str, file: &Path| Some(format!("{name} {}", file.display()));
        let cases: [(&str, &Listed, u64); 3] = [
            ("listed", &unchanged, 300),
            ("path with a space", &spaced, 300),
            ("below a listed directory", &below_directory, u64::MAX),
        ];
        for (case, listed, limit) in cases {
            let count = reads(case, &start(case, listed));
            assert!(count < limit, "{case}: cmd.exe made {count} reads");
        }
    }

    #[test]
    fn a_missing_file_is_named() {
        let output = start("missing", &|_, _| None);
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(!output.status.success(), "{stderr}");
        assert!(
            stderr.contains("_config.toml not found in runfiles"),
            "{stderr}"
        );
    }
}
