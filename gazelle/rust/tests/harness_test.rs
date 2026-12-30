#[cfg(test)]
mod tests {
    use dx_test_scratch::write_file;
    use dx_testing::CommandExt as _;
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::process::Command;

    fn workspace(prefix: &str) -> dx_test_scratch::TempDir {
        dx_test_scratch::tempdir(prefix)
    }

    fn run_gazelle(root: &Path, extra_env: &[(&str, &str)]) -> dx_testing::Run {
        let bin = dx_testing::env_file("DX_GAZELLE_BIN");
        let repo = format!("-repo_root={}", root.display());
        Command::new(&bin)
            .args([repo.as_str()])
            .envs(extra_env.iter().copied())
            .current_dir(root)
            .run_output()
            .map(|output| dx_testing::Run {
                status: output.status,
                stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
                stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
            })
            .expect("gazelle must execute")
    }

    fn generated_builds(root: &Path) -> Vec<(PathBuf, Vec<u8>)> {
        let mut out = Vec::new();
        let mut stack = vec![root.to_path_buf()];
        while let Some(dir) = stack.pop() {
            let entries = fs::read_dir(&dir).expect("read workspace dir");
            for entry in entries {
                let child = entry.expect("workspace entry");
                let path = child.path();
                if path.is_dir() {
                    stack.push(path);
                    continue;
                }
                if path.file_name().and_then(|name| name.to_str()) == Some("BUILD.bazel") {
                    let rel = path.strip_prefix(root).expect("rel").to_path_buf();
                    let bytes = fs::read(&path).expect("read build file");
                    out.push((rel, bytes));
                }
            }
        }
        out.sort();
        out
    }

    fn assert_unchanged(path: &Path, before: Option<&[u8]>, what: &str) {
        match before {
            None => assert!(
                !path.exists(),
                "{what}: failed generation wrote {}",
                path.display()
            ),
            Some(bytes) => assert_eq!(
                fs::read(path).expect("read build file").as_slice(),
                bytes,
                "{what}: failed generation rewrote {}",
                path.display()
            ),
        }
    }

    #[test]
    fn failure_case() {
        let scratch = workspace("gazelle-failure-");
        let root = scratch.path();
        write_file(root, "WORKSPACE", "");
        write_file(root, "crate/src/lib.rs", "use missing_crate::Thing;\n");

        let first = run_gazelle(root, &[]);
        assert!(!first.status.success(), "unresolved import must fail");
        assert!(
            first
                .combined()
                .contains("unresolved import \"missing_crate\""),
            "missing actionable unresolved-import diagnostic\n{}",
            first.combined()
        );
        assert!(
            !first.combined().contains("panic") && !first.combined().contains("goroutine"),
            "failure printed Go panic text\n{}",
            first.combined()
        );
        assert!(
            !root.join("crate/BUILD.bazel").exists() && !root.join("crate/BUILD").exists(),
            "failed generation wrote a BUILD file"
        );

        write_file(
            root,
            "BUILD.bazel",
            "# gazelle:dx_ignore_import rust missing_crate\n",
        );
        let allowed = run_gazelle(root, &[]);
        assert!(
            allowed.status.success(),
            "exact inherited ignore must permit generation\n{}",
            allowed.combined()
        );
        assert!(
            root.join("crate/BUILD.bazel").is_file(),
            "exact inherited ignore did not permit generation"
        );

        write_file(root, "crate/src/lib.rs", "pub fn current() {}\n");
        fs::remove_file(root.join("crate/BUILD.bazel")).expect("remove build");
        let stale = run_gazelle(root, &[]);
        assert!(
            !stale.status.success()
                && stale
                    .combined()
                    .contains("stale # gazelle:dx_ignore_import"),
            "stale ignore did not fail\n{}",
            stale.combined()
        );
        assert!(
            !stale.combined().contains("panic") && !stale.combined().contains("goroutine"),
            "failure printed Go panic text\n{}",
            stale.combined()
        );
        assert_unchanged(&root.join("crate/BUILD.bazel"), None, "stale ignore");

        fs::remove_file(root.join("BUILD.bazel")).expect("remove root build");
        let intended = root.join("intended.json");
        let bad_mode = run_gazelle(
            root,
            &[
                ("DX_GENERATE_MODE", "print"),
                ("DX_GENERATE_INTENDED", intended.to_string_lossy().as_ref()),
            ],
        );
        assert!(!bad_mode.status.success(), "bad DX_GENERATE_MODE must fail");
        assert!(
            bad_mode
                .combined()
                .contains("must be \"check\" or \"default\""),
            "missing actionable mode diagnostic\n{}",
            bad_mode.combined()
        );
        assert!(
            !bad_mode.combined().contains("panic") && !bad_mode.combined().contains("goroutine"),
            "failure printed Go panic text\n{}",
            bad_mode.combined()
        );
        assert!(!intended.exists(), "bad mode wrote intended output");
        assert_unchanged(&root.join("crate/BUILD.bazel"), None, "bad mode");

        let good_mode = run_gazelle(root, &[]);
        assert!(
            good_mode.status.success(),
            "default mode must pass\n{}",
            good_mode.combined()
        );
        assert!(
            root.join("crate/BUILD.bazel").is_file(),
            "default mode did not write crate/BUILD.bazel"
        );
    }

    #[test]
    fn idempotent_case() {
        let scratch = workspace("gazelle-idempotent-");
        let root = scratch.path();
        write_file(root, "WORKSPACE", "");
        write_file(
            root,
            "crate/src/lib.rs",
            "pub fn current() {}\n\n#[test]\nfn works() {}\n",
        );
        write_file(root, "crate/src/main.rs", "fn main() {}\n");
        write_file(root, "crate/tests/smoke.rs", "#[test]\nfn smoke() {}\n");

        let first = run_gazelle(root, &[]);
        assert!(
            first.status.success(),
            "first generation must pass\n{}",
            first.combined()
        );
        let first_builds = generated_builds(root);
        let second = run_gazelle(root, &[]);
        assert!(
            second.status.success(),
            "second generation must pass\n{}",
            second.combined()
        );
        assert_eq!(
            first_builds,
            generated_builds(root),
            "repository generation is not idempotent"
        );
    }

    fn dev_feature_workspace(root: &Path, dev_dependency: &str) {
        write_file(root, "WORKSPACE", "");
        write_file(
            root,
            "Cargo.toml",
            "[workspace]\nmembers = [\"app\", \"base\", \"mid\"]\nresolver = \"2\"\n",
        );
        let manifest = |name: &str, rest: &str| {
            format!("[package]\nname = \"{name}\"\nversion = \"0.1.0\"\nedition = \"2024\"\n{rest}")
        };
        write_file(
            root,
            "base/Cargo.toml",
            &manifest("base", "[features]\nextra = []\n"),
        );
        write_file(root, "base/src/lib.rs", "pub fn base() {}\n");
        write_file(
            root,
            "mid/Cargo.toml",
            &manifest("mid", "[dependencies]\nbase = { path = \"../base\" }\n"),
        );
        write_file(root, "mid/src/lib.rs", "pub fn mid() { base::base() }\n");
        write_file(
            root,
            "app/Cargo.toml",
            &manifest(
                "app",
                &format!(
                    "[dev-dependencies]\nbase = {dev_dependency}\nmid = {{ path = \"../mid\" }}\n"
                ),
            ),
        );
        write_file(root, "app/src/lib.rs", "pub fn app() {}\n");
        write_file(
            root,
            "app/tests/it.rs",
            "#[test]\nfn works() { base::base(); mid::mid(); app::app() }\n",
        );
    }

    fn generate(root: &Path) -> Vec<(PathBuf, Vec<u8>)> {
        let outcome = run_gazelle(root, &[]);
        assert!(outcome.status.success(), "{}", outcome.combined());
        assert!(
            !outcome.combined().contains("could not merge"),
            "{}",
            outcome.combined()
        );
        generated_builds(root)
    }

    #[test]
    fn dev_dependency_features_are_idempotent_and_removable() {
        let plain = workspace("gazelle-plain-");
        dev_feature_workspace(plain.path(), "{ path = \"../base\" }");
        let without = generate(plain.path());

        let scratch = workspace("gazelle-variant-");
        let root = scratch.path();
        dev_feature_workspace(root, "{ path = \"../base\", features = [\"extra\"] }");
        let with = generate(root);
        assert_ne!(with, without);
        assert_eq!(with, generate(root), "variants are not idempotent");

        dev_feature_workspace(root, "{ path = \"../base\" }");
        assert_eq!(generate(root), without, "variants are left behind");
    }

    #[test]
    fn dev_variants_of_a_crate_with_tests_and_renamed_dependencies_are_idempotent() {
        let scratch = workspace("gazelle-variant-renamed-");
        let root = scratch.path();
        dev_feature_workspace(root, "{ path = \"../base\", features = [\"extra\"] }");
        write_file(
            root,
            "MODULE.bazel",
            "bazel_dep(name = \"rules_rs\", version = \"0.2.7\")\n\ncrate = use_extension(\"@rules_rs//rs:extensions.bzl\", \"crate\")\ncrate.from_cargo(\n    name = \"crates\",\n    cargo_lock = \"//:Cargo.lock\",\n    cargo_toml = \"//:Cargo.toml\",\n)\nuse_repo(crate, \"crates\")\n",
        );
        write_file(
            root,
            "Cargo.lock",
            "version = 4\n\n[[package]]\nname = \"app\"\nversion = \"0.1.0\"\ndependencies = [\"base\", \"mid\"]\n\n[[package]]\nname = \"base\"\nversion = \"0.1.0\"\ndependencies = [\"itoa\"]\n\n[[package]]\nname = \"itoa\"\nversion = \"1.0.15\"\nsource = \"registry+https://github.com/rust-lang/crates.io-index\"\n\n[[package]]\nname = \"mid\"\nversion = \"0.1.0\"\ndependencies = [\"base\"]\n",
        );
        write_file(
            root,
            "base/Cargo.toml",
            "[package]\nname = \"base\"\nversion = \"0.1.0\"\nedition = \"2024\"\n\n[features]\ndefault = [\"std\"]\nstd = []\nextra = []\n\n[dependencies]\nnumber = { package = \"itoa\", version = \"1\" }\n",
        );
        write_file(
            root,
            "base/src/lib.rs",
            "pub fn base() { number::Buffer::new(); }\n\n#[cfg(test)]\nmod tests;\n",
        );
        write_file(
            root,
            "base/src/tests.rs",
            "#[test]\nfn works() { super::base() }\n",
        );

        let first = generate(root);
        assert_eq!(first, generate(root), "variants are not idempotent");
    }
}
