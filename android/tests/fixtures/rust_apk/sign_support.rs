//! Helpers shared by the apk and aab signing tests.

use dx_testing::CommandExt as _;
use std::env::consts::EXE_SUFFIX;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

pub(crate) const STORE_SECRET: &str = "dx-store-secret";

pub(crate) fn combined(run: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&run.stdout),
        String::from_utf8_lossy(&run.stderr)
    )
}

pub(crate) fn real_path(path: &Path) -> PathBuf {
    let resolved = fs::canonicalize(path)
        .unwrap_or_else(|error| panic!("resolve {}: {error}", path.display()));
    dx_testing::without_verbatim(&resolved)
}

pub(crate) fn javabase() -> PathBuf {
    let release = real_path(&dx_testing::env_file("SIGN_JAVABASE").join("release"));
    release
        .parent()
        .expect("java release has a parent")
        .to_path_buf()
}

pub(crate) fn java_tool(javabase: &Path, name: &str) -> PathBuf {
    javabase.join("bin").join(format!("{name}{EXE_SUFFIX}"))
}

pub(crate) fn keygen(javabase: &Path, args: &[&str]) {
    let run = Command::new(java_tool(javabase, "keytool"))
        .arg("-genkeypair")
        .args(args)
        .run_output()
        .expect("keytool runs");
    assert!(
        run.status.success(),
        "keytool -genkeypair failed\n{}",
        combined(&run)
    );
}

pub(crate) fn extract(javabase: &Path, archive: &Path, dest: &Path) {
    fs::create_dir_all(dest).expect("extract dir");
    let run = Command::new(java_tool(javabase, "jar"))
        .arg("xf")
        .arg(archive)
        .current_dir(dest)
        .run_output()
        .expect("jar runs");
    assert!(run.status.success(), "jar xf failed\n{}", combined(&run));
}

pub(crate) fn tree_contains(dir: &Path, needle: &str) -> bool {
    fs::read_dir(dir)
        .unwrap_or_else(|error| panic!("read {}: {error}", dir.display()))
        .map(|entry| entry.expect("directory entry").path())
        .any(|path| {
            if path.is_dir() {
                tree_contains(&path, needle)
            } else {
                dx_testing::contains_bytes(&fs::read(&path).expect("read file"), needle.as_bytes())
            }
        })
}

pub(crate) struct Signer {
    bin: PathBuf,
    env: Vec<(&'static str, String)>,
}

impl Signer {
    pub(crate) fn new(bin: PathBuf, env: Vec<(&'static str, String)>) -> Self {
        Self { bin, env }
    }

    pub(crate) fn run(&self, changes: &[(&str, Option<&str>)]) -> (Option<i32>, String) {
        let mut command = dx_testing::command_for(&self.bin, &[]).expect("signer command");
        for (key, value) in &self.env {
            let _set = command.env(key, value);
        }
        for (key, value) in changes {
            let _change = match value {
                Some(text) => command.env(key, text),
                None => command.env_remove(key),
            };
        }
        let run = command.run_output().expect("signer runs");
        (run.status.code(), combined(&run))
    }

    pub(crate) fn expect_failure(
        &self,
        outputs: &[&Path],
        label: &str,
        pattern: &str,
        want: i32,
        changes: &[(&str, Option<&str>)],
    ) -> String {
        for output in outputs {
            let _removed = fs::remove_file(output);
        }
        let (code, log) = self.run(changes);
        assert_eq!(
            code,
            Some(want),
            "{label} exited {code:?}, want {want}\n{log}"
        );
        assert!(log.contains(pattern), "{label} misses '{pattern}'\n{log}");
        for output in outputs {
            assert!(!output.exists(), "{label} left {} behind", output.display());
        }
        log
    }
}
