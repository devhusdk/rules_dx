//! Checks the maven lock resolver against runfile repositories.

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::{Path, PathBuf};

    use maven_lock::{MARKER, Outcome, Request, Tools, config, lock, run_process};
    use serde_json::{Value, from_str, json};
    use toml as _;

    const MANIFEST: &str = "[versions]\nlib = \"2.0\"\n\n[libraries]\napp = \"com.example:app:1.0\"\nlib = { module = \"com.example:lib\", version.ref = \"lib\" }\n";

    const CANONICAL: &str = "https://repo.example/maven2/";

    fn runfile(var: &str) -> PathBuf {
        dx_testing::rlocation(&dx_testing::env_text(var)).expect(var)
    }

    fn repository() -> String {
        let marker = dx_testing::env_file("REPO");
        let root = marker
            .ancestors()
            .find(|path| path.ends_with("repo"))
            .expect("repository root");
        format!("file:{}/", root.display())
    }

    fn set_request(dir: &Path, check: bool) -> Request {
        let hub = dx_families::hub("maven").expect("maven is registered");
        Request {
            dir: dir.to_owned(),
            manifest: hub.manifest.clone(),
            lock: hub.lock.clone().expect("lock"),
            repositories: vec![repository()],
            check,
        }
    }

    #[test]
    fn runfiles_repository_writes_the_golden_lock() {
        let dir = tempfile::tempdir().expect("set directory");
        let request = set_request(dir.path(), false);
        fs::write(dir.path().join(&request.manifest), MANIFEST).expect("manifest");
        let tools = Tools {
            java: runfile("DX_MAVEN_JAVA"),
            jar: runfile("DX_MAVEN_RESOLVER"),
        };
        assert_eq!(lock(&tools, &request), Ok(Outcome::Written));
        let lock_path = dir.path().join(&request.lock);
        let written = fs::read_to_string(&lock_path).expect("lock");
        let canonical = dir.path().join("canonical.json");
        fs::write(&canonical, written.replace(&repository(), CANONICAL)).expect("canonical lock");
        dx_testing::snapshot_diff(
            &dx_testing::env_file("GOLDEN"),
            &canonical,
            Some("java/tests/fixtures/maven_lock/golden.json"),
        )
        .expect("the lock matches the golden");
        assert_eq!(
            lock(&tools, &set_request(dir.path(), true)),
            Ok(Outcome::Fresh)
        );
    }

    #[test]
    fn run_process_without_java_exits_2() {
        let dir = tempfile::tempdir().expect("set directory");
        let args = [
            format!("--resolver-jar={}", runfile("DX_MAVEN_RESOLVER").display()),
            format!("--dir={}", dir.path().display()),
        ];
        assert_eq!(run_process(&args), 2_i32);
    }

    #[test]
    fn version_refs_and_strings_become_artifacts() {
        let rendered = config(MANIFEST, &[]).expect("config");
        let parsed: Value = from_str(&rendered).expect("json");
        assert_eq!(
            parsed["artifacts"],
            json!([
                {"group": "com.example", "artifact": "app", "version": "1.0"},
                {"group": "com.example", "artifact": "lib", "version": "2.0"},
            ])
        );
        assert_eq!(
            parsed["repositories"],
            json!(["https://repo1.maven.org/maven2/"])
        );
    }

    #[test]
    fn a_library_without_a_version_fails() {
        let error = config("[libraries]\nx = { module = \"a:b\" }\n", &[]).expect_err("no version");
        assert_eq!(error, "library x has no version");
    }

    #[test]
    fn excluded_artifacts_become_global_exclusions() {
        let manifest = format!("excluded_artifacts = [\"org.example:skip\"]\n\n{MANIFEST}");
        let rendered = config(&manifest, &[]).expect("config");
        let parsed: Value = from_str(&rendered).expect("json");
        assert_eq!(
            parsed["globalExclusions"],
            json!(["org.example:skip"])
        );
    }

    #[test]
    fn check_reads_only_the_marker_without_running_java() {
        let dir = tempfile::tempdir().expect("set directory");
        let request = set_request(dir.path(), true);
        fs::write(dir.path().join(&request.manifest), MANIFEST).expect("manifest");
        let tools = Tools {
            java: "/nonexistent/java".into(),
            jar: "/nonexistent/resolver.jar".into(),
        };
        assert_eq!(lock(&tools, &request), Ok(Outcome::Stale));
        let lock_path = dir.path().join(&request.lock);
        fs::write(&lock_path, "{\n  \"artifacts\": {}\n}\n").expect("lock");
        assert_eq!(lock(&tools, &request), Ok(Outcome::Stale));
        let digest = dx_digest::sha256_hex(MANIFEST.as_bytes());
        let fresh = format!("{{\n  \"{MARKER}\": \"{digest}\",\n  \"artifacts\": {{}}\n}}\n");
        fs::write(&lock_path, &fresh).expect("lock");
        assert_eq!(lock(&tools, &request), Ok(Outcome::Fresh));
        assert_eq!(
            lock(&tools, &set_request(dir.path(), false)),
            Ok(Outcome::Fresh)
        );
        fs::write(dir.path().join(&request.manifest), format!("{MANIFEST}\n")).expect("edit");
        assert_eq!(lock(&tools, &request), Ok(Outcome::Stale));
        assert_eq!(fs::read_to_string(&lock_path).expect("lock"), fresh);
    }
}
