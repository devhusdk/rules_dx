#[cfg(test)]
mod tests {
    use std::path::Path;

    use dx_lock::{MarkedSet, Outcome, recorded};
    use dx_lock_testing::TempDir;
    use julia_lock::resolve;
    use std::fs;

    const DATES: &str = "[deps]\nDates = \"ade2ca70-3891-5945-98fb-dc099432e06a\"\n";

    const TOML: &str = "TOML = \"fa267f1f-6049-4f14-aa54-33bafae1ed76\"\n";

    fn set() -> TempDir {
        dx_lock_testing::dir_with(&[("Project.toml", DATES)])
    }

    fn lock(dir: &Path, check: bool, upgrade: Option<&[&str]>) -> Result<Outcome, String> {
        let tools = ["DX_JULIA", "DX_SCRIPT", "DX_GENERATOR"].map(dx_testing::env_file);
        MarkedSet {
            check,
            dir: dir.to_path_buf(),
            ecosystem: "julia".to_owned(),
            lock: "Manifest.bazel.json".to_owned(),
            manifest: "Project.toml".to_owned(),
            state: Some("Manifest.toml".to_owned()),
            upgrade: upgrade.map(dx_testing::cli::strings),
        }
        .refresh(|request, scratch| resolve(&tools, request, scratch))
        .map_err(|error| error.to_string())
    }

    #[test]
    fn a_set_is_locked_checked_and_relocked_after_an_edit() {
        let scratch = set();
        let dir = scratch.path();
        assert_eq!(lock(dir, true, None), Ok(Outcome::Stale));
        assert!(!dir.join("Manifest.toml").exists());
        assert_eq!(lock(dir, false, None), Ok(Outcome::Written));
        let state = dx_testing::read(&dir.join("Manifest.toml"));
        assert!(recorded(&state).is_some(), "{state}");
        assert!(state.contains("[[deps.Dates]]"), "{state}");
        assert_eq!(dx_testing::read(&dir.join("Manifest.bazel.json")), "{}\n");
        assert_eq!(lock(dir, true, None), Ok(Outcome::Fresh));
        assert_eq!(lock(dir, false, None), Ok(Outcome::Fresh));
        assert_eq!(lock(dir, false, Some(&[])), Ok(Outcome::Written));
        assert_eq!(dx_testing::read(&dir.join("Manifest.toml")), state);

        dx_testing::write(&dir.join("Project.toml"), format!("{DATES}{TOML}"));
        assert_eq!(lock(dir, true, None), Ok(Outcome::Stale));
        assert_eq!(lock(dir, false, None), Ok(Outcome::Written));
        assert!(dx_testing::read(&dir.join("Manifest.toml")).contains("[[deps.TOML]]"));

        fs::remove_file(dir.join("Manifest.bazel.json")).expect("removed");
        assert_eq!(lock(dir, true, None), Ok(Outcome::Stale));
    }

    #[test]
    fn a_project_julia_cannot_read_fails_with_its_output() {
        let scratch = set();
        let dir = scratch.path();
        dx_testing::write(&dir.join("Project.toml"), "[deps]\nDates = \"no uuid\"\n");
        let error = lock(dir, false, None).expect_err("an invalid project");
        assert!(error.contains("UUID"), "{error}");
        assert!(!dir.join("Manifest.toml").exists());
    }
}
