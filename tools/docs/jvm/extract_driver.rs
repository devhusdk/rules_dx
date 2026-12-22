use dx_testing::CommandExt as _;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

pub(crate) struct Driver {
    scratch: dx_test_scratch::TempDir,
    tool: PathBuf,
}

impl Driver {
    pub(crate) fn classpath(&self, jars: &[&str]) -> PathBuf {
        self.lines("classpath.txt", jars)
    }

    pub(crate) fn dir(&self) -> &Path {
        self.scratch.path()
    }

    fn lines(&self, name: &str, lines: &[&str]) -> PathBuf {
        let text = lines
            .iter()
            .map(|line| format!("{line}\n"))
            .collect::<Vec<_>>()
            .concat();
        self.source(name, &text)
    }

    pub(crate) fn manifest(&self, files: &[PathBuf]) -> PathBuf {
        let text = files
            .iter()
            .map(|file| format!("{}\t{}\t0\n", file.display(), file.display()))
            .collect::<Vec<_>>()
            .concat();
        self.source("srcs.tsv", &text)
    }

    pub(crate) fn new(name: &str, tool_env: &str) -> Self {
        Self {
            scratch: dx_test_scratch::tempdir(name),
            tool: dx_testing::env_file(tool_env),
        }
    }

    pub(crate) fn out(&self) -> PathBuf {
        self.dir().join("out.api.json")
    }

    pub(crate) fn run(&self, manifest: &Path, classpath: &Path) -> (i32, String) {
        self.run_owning(manifest, classpath, &[])
    }

    pub(crate) fn run_owning(
        &self,
        manifest: &Path,
        classpath: &Path,
        own_jars: &[&str],
    ) -> (i32, String) {
        let output = Command::new(&self.tool)
            .arg("--srcs-manifest")
            .arg(manifest)
            .arg("--classpath-file")
            .arg(classpath)
            .arg("--own-jars-file")
            .arg(self.lines("own_jars.txt", own_jars))
            .arg("--release")
            .arg("11")
            .arg("--out")
            .arg(self.out())
            .run_output()
            .expect("run the extractor");
        (
            output.status.code().unwrap_or(-1),
            String::from_utf8_lossy(&output.stderr).into_owned(),
        )
    }

    pub(crate) fn source(&self, name: &str, text: &str) -> PathBuf {
        let path = self.dir().join(name);
        fs::write(&path, text).expect("write a source file");
        path
    }
}
