#[cfg(test)]
mod tests {
    use dx_test_scratch::{TempDir, tempdir, write_file};
    use dx_testing::CommandExt as _;
    use std::collections::BTreeSet;
    use std::process::{Command, Output};

    const PINS: &str = "cli/prebuilt/prebuilt.json";
    const NO_PINS: &str = r#"{"tools": {}, "urls": ["https://prebuilts/{release}/{asset}"]}"#;
    const GH: &str = r#"printf '%s ' "$@" | tr '\n' ' ' >> calls
echo >> calls
case "$*" in
  *"$(cat refused)"*) echo refused >&2; exit 1 ;;
esac
releases=repos/owner/repo/releases
case "$1 $2 $*" in
  "release create "*)
    tag=$3
    assets=
    for file in "$@"; do
      if [ -f "$file" ]; then
        sum=$(sha256sum "$file")
        assets="$assets,{\"name\":\"${file##*/}\",\"digest\":\"sha256:${sum%% *}\"}"
      fi
    done
    echo "{\"id\":$(wc -l < calls),\"tag\":\"$tag\",\"draft\":true,\"assets\":[${assets#,}]}" >> releases ;;
  "api $releases "*) cat releases ;;
  "api $releases/"*"--method PATCH -F draft=false "*) sed -i "/\"id\":${2##*/},/s/\"draft\":true/\"draft\":false/" releases ;;
  *) echo "unexpected: $*" >&2; exit 1 ;;
esac
"#;

    struct Workspace(TempDir);

    impl Workspace {
        fn new() -> Self {
            let dir = tempdir("prebuilt-release");
            for (path, text) in [
                (PINS, NO_PINS),
                ("releases", ""),
                ("refused", "nothing is refused"),
                ("calls", ""),
            ] {
                write_file(dir.path(), path, text);
            }
            dx_testing::shell_script(&dir.path().join("bin/gh"), GH);
            for asset in registry().lines().filter_map(|line| line.split(' ').nth(2)) {
                for (suffix, text) in [
                    ("", asset),
                    (".SOURCE", "repo rules_dx\n"),
                    (".source.tar.gz", "sources"),
                    (".licenses.tar.gz", "texts"),
                ] {
                    write_file(dir.path(), &format!("assets/{asset}{suffix}"), text);
                }
            }
            Self(dir)
        }

        fn run(&self, args: &[&str]) -> Output {
            Command::new(dx_testing::env_file("DX_PREBUILT_RELEASE"))
                .args(args)
                .current_dir(self.0.path())
                .env_remove("BUILD_WORKSPACE_DIRECTORY")
                .env(
                    "PATH",
                    dx_testing::path_prepended([
                        self.0.path().join("bin").as_path(),
                        dx_test_git::git_program().parent().expect("a directory"),
                    ]),
                )
                .run_output()
                .expect("run release")
        }

        fn read(&self, path: &str) -> String {
            dx_testing::read(&self.0.path().join(path))
        }

        fn calls(&self, start: &str) -> Vec<String> {
            self.read("calls")
                .lines()
                .filter(|call| call.starts_with(start))
                .map(str::to_owned)
                .collect()
        }

        fn plan(&self) {
            dx_testing::assert_success(&self.run(&["plan", "--assets", "assets", "--out", "plan"]));
        }

        fn publish(&self) -> Output {
            self.run(&[
                "publish",
                "--assets",
                "assets",
                "--plan",
                "plan",
                "--repo",
                "owner/repo",
                "--commit",
                "https://commit",
                "--run",
                "https://run",
            ])
        }

        fn git(&self, args: &[&str]) -> String {
            let done = Command::new(dx_test_git::git_program())
                .args(["-c", "user.name=t", "-c", "user.email=t@t"])
                .args(args)
                .current_dir(self.0.path())
                .run_output()
                .expect("run git");
            dx_testing::assert_success(&done);
            String::from_utf8(done.stdout).expect("git prints text")
        }

        fn branch(&self) {
            for args in [
                &["init", "--quiet", "--bare", "origin.git"][..],
                &["init", "--quiet", "branch"],
            ] {
                let _done = self.git(args);
            }
            write_file(self.0.path(), &format!("branch/{PINS}"), NO_PINS);
            for args in [
                &["add", "."][..],
                &["commit", "--quiet", "-m", "base"],
                &["remote", "add", "origin", "../origin.git"],
                &["push", "--quiet", "origin", "HEAD:refs/heads/topic"],
            ] {
                let _done = self.git(&[&["-C", "branch"], args].concat());
            }
        }

        fn pin(&self) -> Output {
            self.run(&[
                "pin", "--assets", "assets", "--plan", "plan", "--dir", "branch", "--branch",
                "topic",
            ])
        }

        fn releases(&self) -> BTreeSet<(String, bool)> {
            self.read("releases")
                .lines()
                .map(|line| {
                    let release: serde_json::Value =
                        serde_json::from_str(line).expect("a release is JSON");
                    (
                        release["tag"].as_str().expect("a tag").to_owned(),
                        release["draft"].as_bool().expect("a draft flag"),
                    )
                })
                .collect()
        }
    }

    fn public(pins: &serde_json::Value) -> BTreeSet<(String, bool)> {
        pins["tools"]
            .as_object()
            .expect("tools are an object")
            .values()
            .map(|pin| (pin["release"].as_str().expect("release").to_owned(), false))
            .collect()
    }

    fn registry() -> String {
        dx_testing::read(&dx_testing::env_file("DX_PREBUILT_REGISTRY"))
    }

    #[test]
    fn a_plan_is_published_whole_then_pinned_on_the_branch_and_a_second_run_changes_nothing() {
        let workspace = Workspace::new();
        workspace.branch();
        workspace.plan();
        dx_testing::assert_success(&workspace.publish());
        dx_testing::assert_success(&workspace.pin());
        let show = || workspace.git(&["-C", "origin.git", "show", &format!("topic:{PINS}")]);
        let pushed = show();
        let pins: serde_json::Value = serde_json::from_str(&pushed).expect("pins are JSON");
        assert_eq!(workspace.releases(), public(&pins));
        assert!(!workspace.releases().is_empty());
        assert_eq!(
            pins["urls"],
            serde_json::json!(["https://prebuilts/{release}/{asset}"])
        );
        let created = workspace.calls("release create ");
        for call in &created {
            for part in [
                " --draft ",
                " --repo owner/repo ",
                "built from https://commit in https://run.",
            ] {
                assert!(call.contains(part), "{call}");
            }
        }

        dx_testing::assert_success(&workspace.publish());
        dx_testing::assert_success(&workspace.pin());
        assert_eq!(workspace.calls("release create "), created);
        assert_eq!(show(), pushed);
    }

    #[test]
    fn a_publish_that_fails_halfway_fails_and_a_second_one_finishes_the_rest() {
        let workspace = Workspace::new();
        workspace.plan();
        dx_testing::assert_success(&workspace.publish());
        let every = workspace.releases();
        let (last, _) = every.last().expect("a release").clone();
        write_file(workspace.0.path(), "releases", "");
        write_file(
            workspace.0.path(),
            "refused",
            &format!("release create {last} "),
        );
        let done = workspace.publish();
        dx_testing::assert_exit_code(&done, 1);
        let stderr = dx_testing::exit_codes::stderr(&done);
        assert!(stderr.contains("refused"), "{stderr}");
        assert!(!workspace.releases().contains(&(last, false)));

        write_file(workspace.0.path(), "refused", "nothing is refused");
        write_file(workspace.0.path(), "calls", "");
        dx_testing::assert_success(&workspace.publish());
        assert_eq!(workspace.releases(), every);
        assert_eq!(workspace.calls("release create ").len(), 1);
    }

    #[test]
    fn a_forged_plan_reaches_github_with_nothing() {
        let workspace = Workspace::new();
        workspace.plan();
        let asset = registry()
            .lines()
            .find_map(|line| line.split(' ').nth(2))
            .expect("an asset")
            .to_owned();
        write_file(workspace.0.path(), &format!("assets/{asset}"), "tampered");
        dx_testing::assert_exit_code(&workspace.publish(), 1);
        assert_eq!(workspace.read("calls"), "");
        assert_eq!(workspace.read(PINS), NO_PINS);
    }

    #[test]
    fn verify_names_the_attested_assets_only_when_the_rebuild_matches_the_pins() {
        let workspace = Workspace::new();
        workspace.branch();
        workspace.plan();
        dx_testing::assert_success(&workspace.pin());
        write_file(
            workspace.0.path(),
            PINS,
            &workspace.read(&format!("branch/{PINS}")),
        );
        let verify = |manifest: &str| {
            workspace.run(&["verify", "--assets", "assets", "--manifest", manifest])
        };
        dx_testing::assert_success(&verify("sums.txt"));
        let sums = workspace.read("sums.txt");
        let asset = registry()
            .lines()
            .find_map(|line| line.split(' ').nth(2))
            .expect("an asset")
            .to_owned();
        let digest = dx_testing::sha256_file(&workspace.0.path().join("assets").join(&asset))
            .expect("digest");
        assert!(sums.contains(&format!("{digest}  {asset}\n")), "{sums}");
        assert_eq!(sums.lines().count(), registry().lines().count());

        write_file(workspace.0.path(), &format!("assets/{asset}"), "tampered");
        let done = verify("tampered.txt");
        dx_testing::assert_exit_code(&done, 1);
        let stderr = dx_testing::exit_codes::stderr(&done);
        assert!(
            stderr.contains(&format!("pins sha256 {digest}")),
            "{stderr}"
        );
        assert!(!workspace.0.path().join("tampered.txt").exists());
    }
}
