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
  case "$*" in
  *generate_check*) printf 'Target x up-to-date:\n  bazel-bin/dx/generate_check\n' >&2 ;;
  *) printf 'Target x up-to-date:\n  bazel-bin/tools/ci/gate_base/gate_base_bin\n  bazel-bin/cli/cli/dx\n  bazel-bin/tools/ci/producers/producers_bin\n  bazel-bin/tools/ci/other/other\n' >&2 ;;
  esac
  ;;
cquery) exit 1 ;;
query)
  case "$*" in
  *streamed_jsonproto*) echo '{"type":"RULE","rule":{"attribute":[{"name":"args","stringListValue":["update","-exclude=**/node_modules"]}]}}' ;;
  *generate_check*) printf '\ngazelle\n' ;;
  *) [ -z "${FAKE_QUERY_FAIL:-}" ] || exit 1
    printf '\npkg\n@external\n' ;;
  esac
  ;;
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
        fs::create_dir_all(tools.join("dx")).unwrap();
        executable(
            &tools.join("dx/generate_check"),
            "#!/bin/sh\nprintf '%s\\n' \"$@\"\n",
        );
        executable(&fake.join("bazel"), FAKE_BAZEL);
        executable(&fake.join("gh"), FAKE_GH);
        dx_test_scratch::git(&repo, &repo, &["init", "-q", "-b", "main"]).unwrap();
        let fixture = Self { work, repo };
        fixture.commit("pkg/input.txt", "one");
        fixture.commit("README.md", "docs");
        fixture.commit("unrelated/file.txt", "one");
        fixture.commit("gazelle/lang.go", "one");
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

    fn generate_check_installed(&self) -> bool {
        ["generate_check", "generate_check.bin"]
            .iter()
            .all(|tool| self.work.join("bin").join(tool).is_file())
    }

    fn github_output(&self) -> String {
        fs::read_to_string(self.work.join("github_output")).unwrap_or_default()
    }

    fn reset(&self) {
        fs::remove_dir_all(self.work.join("bin")).unwrap();
        for file in ["log", "github_output"] {
            let path = self.work.join(file);
            if path.exists() {
                fs::remove_file(path).unwrap();
            }
        }
    }

    fn run(&self, command: &str) -> bool {
        self.run_with(command, &[])
    }

    fn run_with(&self, command: &str, extra: &[(&str, &str)]) -> bool {
        let work = &self.work;
        let path = format!("{}:/usr/bin:/bin", work.join("fake").display());
        let done = Command::new("bash")
            .arg(dx_testing::env_file("DX_GATE_TOOLS_SH"))
            .args(command.split(' '))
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
            .env("GITHUB_OUTPUT", work.join("github_output"))
            .envs(extra.iter().copied())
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

fn corrupt(fixture: &Fixture, bundle: &str) {
    let tar = fs::read_dir(fixture.work.join("release"))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .find(|path| {
            path.extension().is_some_and(|ext| ext == "tar")
                && path
                    .file_name()
                    .is_some_and(|name| name.to_string_lossy().starts_with(&format!("{bundle}-")))
        })
        .unwrap();
    fs::write(&tar, "not a tar").unwrap();
}

#[test]
fn a_corrupt_download_is_rejected_and_install_builds_from_source() {
    let fixture = Fixture::new("gate_tools_corrupt");
    assert!(fixture.run("publish"));
    corrupt(&fixture, "gate-tools");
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

#[test]
fn install_points_dx_at_the_published_generate_check_with_the_rule_args() {
    let fixture = Fixture::new("gate_tools_generate");
    assert!(fixture.run("publish"));
    fixture.reset();
    assert!(fixture.run("install"));
    assert!(fixture.generate_check_installed());
    let runner = fixture.work.join("bin/generate_check");
    assert_eq!(
        fixture.github_output(),
        format!("generate_check={}\n", runner.display())
    );
    let ran = Command::new(&runner)
        .args(["-patch=/t/x.patch", "a"])
        .output()
        .expect("run the generate_check runner");
    assert!(ran.status.success());
    assert_eq!(
        String::from_utf8_lossy(&ran.stdout),
        "update\n-exclude=**/node_modules\n-patch=/t/x.patch\na\n"
    );
}

#[test]
fn each_bundle_misses_only_on_its_own_inputs() {
    let fixture = Fixture::new("gate_tools_bundles");
    assert!(fixture.run("publish"));
    fixture.commit("gazelle/lang.go", "two");
    fixture.reset();
    assert!(fixture.run("install"));
    assert!(fixture.installed());
    assert!(!fixture.log().contains("bazel build"));
    assert!(!fixture.generate_check_installed());
    assert_eq!(fixture.github_output(), "");

    let fixture = Fixture::new("gate_tools_bundles_gate");
    assert!(fixture.run("publish"));
    fixture.commit("pkg/input.txt", "two");
    fixture.reset();
    assert!(!fixture.run("fetch gate-tools"));
    assert!(fixture.run("fetch generate-check"));
    assert!(fixture.generate_check_installed());
}

#[test]
fn a_corrupt_generate_check_download_points_dx_at_nothing() {
    let fixture = Fixture::new("gate_tools_corrupt_generate");
    assert!(fixture.run("publish"));
    corrupt(&fixture, "generate-check");
    fixture.reset();
    assert!(fixture.run("install"));
    assert!(fixture.installed());
    assert!(!fixture.generate_check_installed());
    assert_eq!(fixture.github_output(), "");
}

#[test]
fn a_failure_during_publish_uploads_nothing() {
    let fixture = Fixture::new("gate_tools_publish_fails");
    assert!(!fixture.run_with("publish", &[("FAKE_QUERY_FAIL", "1")]));
    assert!(
        !fixture.log().contains("gh release upload"),
        "{}",
        fixture.log()
    );
    assert_eq!(
        fs::read_dir(fixture.work.join("release")).unwrap().count(),
        0
    );
}
