#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::Path;

    use dx_lock as _;
    use java_lock::{MARKER, Outcome, Request, Tools, config, lock, run_process};
    use serde_json::{Value, from_str, json};
    use toml as _;

    const MANIFEST: &str = "[versions]\nlib = \"2.0\"\n\n[libraries]\napp = \"com.example:app:1.0\"\nlib = { module = \"com.example:lib\", version.ref = \"lib\" }\n";

    const CANONICAL: &str = "https://repo.example/maven2/";

    fn repository() -> String {
        let marker = dx_testing::env_file("REPO");
        let root = marker
            .ancestors()
            .find(|path| path.ends_with("repo"))
            .expect("repository root");
        let root = dx_path::posix(&dx_path::without_verbatim(root));
        format!("file:/{}/", root.trim_start_matches('/'))
    }

    fn set_request(dir: &Path, check: bool) -> Request {
        let hub = dx_families::hub("maven").expect("maven is registered");
        Request {
            check,
            dir: dir.to_owned(),
            lock: hub.lock.clone().expect("lock"),
            manifest: hub.manifest.clone(),
            repositories: vec![repository()],
        }
    }

    fn manifest_dir() -> dx_lock_testing::TempDir {
        let hub = dx_families::hub("maven").expect("maven is registered");
        dx_lock_testing::dir_with(&[(&hub.manifest, MANIFEST)])
    }

    #[test]
    fn runfiles_repository_writes_the_golden_lock() {
        let dir = manifest_dir();
        let request = set_request(dir.path(), false);
        let tools = Tools {
            jar: dx_testing::env_file("DX_MAVEN_RESOLVER"),
            java: dx_testing::env_file("DX_MAVEN_JAVA"),
        };
        assert_eq!(lock(&tools, &request), Ok(Outcome::Written));
        let lock_path = dir.path().join(&request.lock);
        let written = fs::read_to_string(&lock_path).expect("lock");
        let canonical = dir.path().join("canonical.json");
        fs::write(&canonical, written.replace(&repository(), CANONICAL)).expect("canonical lock");
        dx_lock_testing::assert_golden(
            "GOLDEN",
            &canonical,
            "java/tests/fixtures/maven_lock/golden.json",
        );
        assert_eq!(
            lock(&tools, &set_request(dir.path(), true)),
            Ok(Outcome::Fresh)
        );
    }

    #[test]
    fn run_process_without_java_exits_2() {
        let dir = dx_lock_testing::dir_with(&[]);
        let args = [
            format!(
                "--resolver-jar={}",
                dx_testing::env_file("DX_MAVEN_RESOLVER").display()
            ),
            format!("--dir={}", dir.path().display()),
        ];
        assert_eq!(run_process(&args), 2i32);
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
        assert_eq!(parsed["globalExclusions"], json!(["org.example:skip"]));
    }

    #[test]
    fn check_reads_only_the_marker_without_running_java() {
        let dir = manifest_dir();
        let request = set_request(dir.path(), true);
        let tools = Tools {
            jar: "/nonexistent/resolver.jar".into(),
            java: "/nonexistent/java".into(),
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
