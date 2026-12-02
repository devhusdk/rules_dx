#![expect(
    clippy::disallowed_methods,
    reason = "tests run local programs under the Bazel test timeout"
)]

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

const FAKE_BAZEL: &str = r#"#!/bin/sh
echo "bazel $1" >> "$FAKE_LOG"
case "$1" in
info) echo "$FAKE_BIN_DIR" ;;
build)
  printf 'Target x up-to-date:\n  bazel-bin/tools/ci/gate_base/gate_base_bin\n  bazel-bin/cli/cli/dx\n  bazel-bin/tools/ci/producers/producers_bin\n  bazel-bin/tools/ci/other/other\n' >&2
  ;;
cquery) exit 1 ;;
query) printf '\npkg\n@external\n' ;;
esac
"#;

const FAKE_GH: &str = r#"#!/bin/sh
echo "gh $*" >> "$FAKE_LOG"
case "$1 $2" in
"release upload")
  for last; do :; done
  cp "$last" "$FAKE_RELEASE/"
  ;;
esac
"#;

struct Fixture {
    work: PathBuf,
    repo: PathBuf,
}

impl Fixture {
    fn new(name: &str) -> Self {
        let work = dx_test_scratch::scratch(name).unwrap().keep();
        let repo = work.join("repo");
        let tools = work.join("exec");
        let fake = work.join("fake");
        for dir in [&repo, &fake, &work.join("release")] {
            fs::create_dir_all(dir).unwrap();
        }
        for tool in [
            "tools/ci/gate_base/gate_base_bin",
            "cli/cli/dx",
            "tools/ci/producers/producers_bin",
            "tools/ci/other/other",
        ] {
            fs::create_dir_all(tools.join(tool).parent().unwrap()).unwrap();
            executable(&tools.join(tool), "#!/bin/sh\n");
        }
        executable(&fake.join("bazel"), FAKE_BAZEL);
        executable(&fake.join("gh"), FAKE_GH);
        dx_test_scratch::git(&repo, &repo, &["init", "-q", "-b", "main"]).unwrap();
        let fixture = Self { work, repo };
        fixture.commit("pkg/input.txt", "one");
        fixture.commit("README.md", "docs");
        fixture.commit("unrelated/file.txt", "one");
        fixture
    }

    fn commit(&self, path: &str, text: &str) {
        dx_test_scratch::write(&self.repo, path, text).unwrap();
        dx_test_scratch::git(&self.repo, &self.repo, &["add", path]).unwrap();
        dx_test_scratch::git(&self.repo, &self.repo, &["commit", "-q", "-m", path]).unwrap();
    }

    fn log(&self) -> String {
        fs::read_to_string(self.work.join("log")).unwrap_or_default()
    }

    fn installed(&self) -> bool {
        ["gate_base_bin", "dx", "producers_bin"]
            .iter()
            .all(|tool| self.work.join("bin").join(tool).is_file())
    }

    fn run(&self, command: &str) -> bool {
        let work = &self.work;
        let path = format!("{}:/usr/bin:/bin", work.join("fake").display());
        let done = Command::new("bash")
            .arg(dx_testing::env_file("DX_GATE_TOOLS_SH"))
            .arg(command)
            .current_dir(&self.repo)
            .env_clear()
            .env("PATH", path)
            .env("RUNNER_OS", "Linux")
            .env("RUNNER_ARCH", "X64")
            .env("ImageOS", "ubuntu24")
            .env("GATE_TOOLS_BIN", work.join("bin"))
            .env(
                "GATE_TOOLS_BASE_URL",
                format!("file://{}", work.join("release").display()),
            )
            .env("FAKE_LOG", work.join("log"))
            .env("FAKE_RELEASE", work.join("release"))
            .env("FAKE_BIN_DIR", work.join("exec"))
            .output()
            .expect("run bash");
        done.status.success()
    }
}

fn executable(path: &Path, text: &str) {
    fs::write(path, text).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
}

#[test]
fn published_tools_are_fetched_only_while_their_inputs_are_unchanged() {
    let cases = [
        ("README.md", "edited docs", true),
        ("unrelated/file.txt", "two", true),
        ("pkg/input.txt", "two", false),
        ("pkg/src/lib.rs", "fn main() {}", false),
        ("MODULE.bazel", "module()", false),
    ];
    for (path, text, hit) in cases {
        let fixture = Fixture::new("gate_tools");
        assert!(fixture.run("publish"));
        assert!(fixture.installed());
        assert!(fixture.log().contains("gh release upload"));
        fixture.commit(path, text);
        fs::remove_dir_all(fixture.work.join("bin")).unwrap();
        assert_eq!(fixture.run("fetch"), hit, "{path}");
        assert_eq!(fixture.installed(), hit, "{path}");
    }
}

#[test]
fn a_corrupt_download_is_rejected_and_install_builds_from_source() {
    let fixture = Fixture::new("gate_tools_corrupt");
    assert!(fixture.run("publish"));
    let tar = fs::read_dir(fixture.work.join("release"))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .find(|path| path.extension().is_some_and(|ext| ext == "tar"))
        .unwrap();
    fs::write(&tar, "not a tar").unwrap();
    fs::remove_dir_all(fixture.work.join("bin")).unwrap();
    assert!(!fixture.run("fetch"));
    assert!(!fixture.installed());
    assert!(fixture.run("install"));
    assert!(fixture.installed());
}

#[test]
fn install_builds_from_source_when_nothing_is_published() {
    let fixture = Fixture::new("gate_tools_miss");
    assert!(fixture.run("install"));
    assert!(fixture.installed());
    assert!(fixture.log().contains("bazel build"));
    assert!(!fixture.log().contains("cquery"));
    assert!(!fixture.work.join("bin/other").exists());
}

#[test]
fn install_keeps_the_prebuilt_when_it_matches() {
    let fixture = Fixture::new("gate_tools_hit");
    assert!(fixture.run("publish"));
    fs::remove_dir_all(fixture.work.join("bin")).unwrap();
    fs::remove_file(fixture.work.join("log")).unwrap();
    assert!(fixture.run("install"));
    assert!(fixture.installed());
    assert!(!fixture.log().contains("bazel build"));
}

#[test]
fn publishing_an_unchanged_input_set_uploads_nothing() {
    let fixture = Fixture::new("gate_tools_again");
    assert!(fixture.run("publish"));
    fs::remove_file(fixture.work.join("log")).unwrap();
    assert!(fixture.run("publish"));
    assert!(!fixture.log().contains("gh release upload"));
}
