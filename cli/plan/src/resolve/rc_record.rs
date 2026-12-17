use std::fs::File;
use std::io::BufReader;
use std::path::{Path, PathBuf};

use dx_tree_digest::stamp_key::{self, Host};

const BEP: &str = "bep";

#[derive(Debug)]
pub struct RcRecording {
    argv: Vec<String>,
    dir: tempfile::TempDir,
}

impl RcRecording {
    #[inline]
    #[must_use]
    pub fn start(argv: &[String], workspace: &Path, run_dir: &Path) -> Option<Self> {
        Self::of(argv, workspace, run_dir, &stamp_key::QUERY_VERBS)
    }

    #[inline]
    #[must_use]
    pub fn probe(argv: &[String], workspace: &Path, run_dir: &Path) -> Option<Self> {
        Self::of(argv, workspace, run_dir, &stamp_key::PROBED_VERBS)
    }

    fn of(argv: &[String], workspace: &Path, run_dir: &Path, verbs: &[&str]) -> Option<Self> {
        if stamp_key::wrappers(workspace, &Host::current()).is_empty() {
            return None;
        }
        let dir = tempfile::Builder::new()
            .prefix("dx-bep-")
            .tempdir_in(run_dir)
            .ok()?;
        let argv = stamp_key::recorded_argv(argv, &dir.path().join(BEP), verbs)?;
        Some(Self { argv, dir })
    }

    #[inline]
    #[must_use]
    pub fn argv(&self) -> &[String] {
        &self.argv
    }

    #[inline]
    pub fn finish(self, workspace: &Path) {
        if let Some(sources) = self.sources() {
            stamp_key::observe(workspace, &sources);
            drop(stamp_key::record_rc_sources(
                workspace,
                &Host::current(),
                &sources,
            ));
        }
    }

    #[inline]
    #[must_use]
    pub fn sources(self) -> Option<Vec<PathBuf>> {
        let file = File::open(self.dir.path().join(BEP)).ok()?;
        dx_bep::rc_sources(BufReader::new(file)).ok().flatten()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dx_test_scratch::write;
    use dx_testing::cli::strings;

    #[test]
    fn a_wrapped_query_records_the_rc_files_bazel_loaded() {
        let scratch = dx_test_scratch::tempdir("dx-rc-record-");
        let workspace = scratch.path();
        let argv = strings(&["bazel", "query", "//..."]);
        assert!(RcRecording::start(&argv, workspace, scratch.path()).is_none());
        write(workspace, "tools/bazel", "x\n").unwrap();
        write(workspace, "ci.rc", "build -c opt\n").unwrap();
        let recording = RcRecording::start(&argv, workspace, scratch.path()).expect("wrapped");
        let bep = recording.dir.path().join(BEP);
        assert_eq!(
            recording.argv(),
            strings(&[
                "bazel",
                "query",
                &format!("--build_event_binary_file={}", bep.display()),
                "//...",
            ])
        );
        let line = format!(
            r#"{{"id":{{"unstructuredCommandLine":{{}}}},"unstructuredCommandLine":{{"args":["bazel","--rc_source=client","--rc_source={}","query"]}}}}"#,
            workspace.join("ci.rc").display()
        );
        std::fs::write(&bep, dx_bep_testing::encode_stream(&line).unwrap()).unwrap();
        let host = Host::current();
        assert_eq!(
            stamp_key::wrapped(workspace, &host),
            stamp_key::Wrapped::Unrecorded
        );
        recording.finish(workspace);
        let stamp_key::Wrapped::Recorded { files, .. } = stamp_key::wrapped(workspace, &host)
        else {
            panic!("recorded");
        };
        assert_eq!(
            files,
            vec![workspace.join("tools/bazel"), workspace.join("ci.rc")]
        );
    }

    #[test]
    fn a_verb_probe_reports_the_rc_files_without_recording_them() {
        let scratch = dx_test_scratch::tempdir("dx-rc-probe-");
        let workspace = scratch.path();
        write(workspace, "tools/bazel", "x\n").unwrap();
        write(workspace, "test.rc", "test -c opt\n").unwrap();
        let query = strings(&["bazel", "query", "set()"]);
        assert!(RcRecording::probe(&query, workspace, scratch.path()).is_none());
        let argv = strings(&["bazel", "test", "--nobuild"]);
        let probe = RcRecording::probe(&argv, workspace, scratch.path()).expect("wrapped");
        let bep = probe.dir.path().join(BEP);
        assert_eq!(
            probe.argv(),
            strings(&[
                "bazel",
                "test",
                &format!("--build_event_binary_file={}", bep.display()),
                "--nobuild",
            ])
        );
        let line = format!(
            r#"{{"id":{{"unstructuredCommandLine":{{}}}},"unstructuredCommandLine":{{"args":["bazel","--rc_source=client","--rc_source={}","test"]}}}}"#,
            workspace.join("test.rc").display()
        );
        std::fs::write(&bep, dx_bep_testing::encode_stream(&line).unwrap()).unwrap();
        assert_eq!(probe.sources(), Some(vec![workspace.join("test.rc")]));
        assert_eq!(
            stamp_key::wrapped(workspace, &Host::current()),
            stamp_key::Wrapped::Unrecorded
        );
    }
}
