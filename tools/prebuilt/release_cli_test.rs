#[cfg(test)]
mod tests {
    use dx_test_scratch::{TempDir, tempdir, write_file};
    use dx_testing::CommandExt as _;
    use std::collections::BTreeSet;
    use std::process::{Command, Output};

    const PINS: &str = "cli/prebuilt/prebuilt.json";
    const NO_PINS: &str = r#"{"tools": {}, "urls": ["https://github.com/owner/repo/releases/download/{release}/{asset}"]}"#;
    const GH: &str = r#"printf '%s ' "$@" | tr '\n' ' ' >> calls
echo >> calls
say() { printf 'HTTP/2.0 %s\r\nContent-Type: application/json\r\n%s\r\n' "$1" "$2"; }
case "$*" in
  *"$(cat refused)"*) say '500 Oops' ''; echo refused >&2; exit 1 ;;
esac
[ "$1" != attestation ] || exit 0
if [ -f limited ]; then
  case "$*" in
    *"$(cat limited)"*) rm limited; say '403 Forbidden' "$(printf 'Retry-After: 1\r\n.')" | tr -d .; echo limited >&2; exit 1 ;;
  esac
fi
releases=repos/owner/repo/releases
id=${2#https://uploads.github.com/}
id=${id#"$releases"/}
id=${id%%/*}
case "$2 $* " in
  "$releases "*" --paginate "*) find listed -type f -exec cat {} + ;;
  "$releases "*" --method POST "*)
    id=$(wc -l < calls)
    tag=${7#tag_name=}
    echo "{\"id\":$id,\"tag\":\"$tag\",\"draft\":true,\"assets\":[]}" > "held/$id"
    say '201 Created' ''
    echo "{\"id\":$id}" ;;
  "https://uploads.github.com/$releases/$id/assets?name="*" --method POST "*)
    sum=$(sha256sum "$9")
    sed -i "s/]}/,{\"name\":\"${2##*=}\",\"digest\":\"sha256:${sum%% *}\"}]}/; s/\[,/[/" "held/$id"
    say '201 Created' '' ;;
  "$releases/$id "*" --jq "*) cat "held/$id" ;;
  "$releases/$id "*" --method PATCH -F draft=false "*)
    sed -i 's/"draft":true/"draft":false/' "held/$id"
    say '200 OK' '' ;;
  "$releases/$id "*" --method DELETE "*)
    rm "held/$id"
    say '204 No Content' '' ;;
  *) echo "unexpected: $*" >&2; exit 1 ;;
esac
"#;

    const CURL: &str = r#"echo "$*" >> downloads
cp "assets/${9##*/}" "$8"
"#;

    const CREATE: &str = "api repos/owner/repo/releases --include --method POST ";

    struct Workspace(TempDir);

    impl Workspace {
        fn new() -> Self {
            let dir = tempdir("prebuilt-release");
            for (path, text) in [
                (PINS, NO_PINS),
                ("refused", "nothing is refused"),
                ("calls", ""),
            ] {
                write_file(dir.path(), path, text);
            }
            std::fs::create_dir_all(dir.path().join("held")).expect("create");
            dx_testing::shell_script(&dir.path().join("bin/gh"), GH);
            dx_testing::shell_script(&dir.path().join("bin/curl"), CURL);
            write_file(dir.path(), "downloads", "");
            for asset in registry().lines().filter_map(|line| line.split(' ').nth(2)) {
                for (suffix, text) in [
                    ("", asset),
                    (".SOURCE", "repo rules_dx\n"),
                    (".source.tar.gz", "sources"),
                    (".licenses.tar.gz", "texts"),
                ] {
                    for build in ["assets", "second"] {
                        write_file(dir.path(), &format!("{build}/{asset}{suffix}"), text);
                    }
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

        fn try_plan(&self) -> Output {
            self.run(&[
                "plan", "--assets", "assets", "--second", "second", "--out", "plan",
            ])
        }

        fn plan(&self) {
            dx_testing::assert_success(&self.try_plan());
        }

        fn list_held(&self) {
            let listed = self.0.path().join("listed");
            if listed.exists() {
                std::fs::remove_dir_all(&listed).expect("remove");
            }
            std::fs::create_dir_all(&listed).expect("create");
            for entry in self.held() {
                let _copied = std::fs::copy(&entry, listed.join(entry.file_name().expect("name")))
                    .expect("copy");
            }
        }

        fn publish(&self) -> Output {
            self.list_held();
            self.run(&[
                "publish",
                "--assets",
                "assets",
                "--second",
                "second",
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
                "pin", "--assets", "assets", "--second", "second", "--plan", "plan", "--dir",
                "branch", "--branch", "topic",
            ])
        }

        fn pin_here(&self) {
            self.branch();
            self.plan();
            dx_testing::assert_success(&self.publish());
            dx_testing::assert_success(&self.pin());
            write_file(self.0.path(), PINS, &self.read(&format!("branch/{PINS}")));
        }

        fn verify(&self, manifest: &str) -> Output {
            self.list_held();
            self.run(&[
                "verify",
                "--assets",
                "assets",
                "--second",
                "second",
                "--manifest",
                manifest,
            ])
        }

        fn held(&self) -> Vec<std::path::PathBuf> {
            std::fs::read_dir(self.0.path().join("held"))
                .expect("list")
                .map(|entry| entry.expect("an entry").path())
                .collect()
        }

        fn releases(&self) -> BTreeSet<(String, bool)> {
            self.held()
                .iter()
                .map(|path| dx_testing::read(path))
                .collect::<String>()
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
            serde_json::json!([
                "https://github.com/owner/repo/releases/download/{release}/{asset}"
            ])
        );
        let created = workspace.calls(CREATE);
        for call in &created {
            for part in [
                " -F draft=true ",
                "built from https://commit in https://run.",
            ] {
                assert!(call.contains(part), "{call}");
            }
        }

        dx_testing::assert_success(&workspace.publish());
        dx_testing::assert_success(&workspace.pin());
        assert_eq!(workspace.calls(CREATE), created);
        assert_eq!(show(), pushed);
    }

    #[test]
    fn two_builds_that_differ_in_any_file_give_no_plan() {
        let line = registry().lines().next().expect("an asset").to_owned();
        let [tool, platform, asset] = line.split(' ').collect::<Vec<_>>()[..] else {
            panic!("{line}");
        };
        let workspace = Workspace::new();
        for build in ["assets", "second"] {
            for suffix in ["", ".SOURCE", ".source.tar.gz", ".licenses.tar.gz"] {
                for missing in [false, true] {
                    let file = format!("{asset}{suffix}");
                    let path = workspace.0.path().join(build).join(&file);
                    let whole = std::fs::read(&path).expect("read");
                    if missing {
                        std::fs::remove_file(&path).expect("remove");
                    } else {
                        std::fs::write(&path, "other bytes").expect("write");
                    }
                    let done = workspace.try_plan();
                    dx_testing::assert_exit_code(&done, 1);
                    let stderr = dx_testing::exit_codes::stderr(&done);
                    assert!(
                        stderr.contains(&format!("{tool} {platform}: {file}: the first build")),
                        "{stderr}"
                    );
                    assert_eq!(stderr.contains("no file"), missing, "{stderr}");
                    assert!(!workspace.0.path().join("plan").exists());
                    std::fs::write(&path, whole).expect("write");
                }
            }
        }
        workspace.plan();
    }

    #[test]
    fn a_publish_that_fails_halfway_leaves_a_draft_that_the_next_one_replaces() {
        let workspace = Workspace::new();
        workspace.plan();
        dx_testing::assert_success(&workspace.publish());
        let every = workspace.releases();
        let (last, _) = every.last().expect("a release").clone();
        let tool_file = workspace
            .calls("api https://uploads.github.com/")
            .pop()
            .expect("an upload");
        let url = tool_file.split(' ').nth(1).expect("a url");
        let name = url.rsplit('=').next().expect("a name").to_owned();
        for release in workspace.held() {
            std::fs::remove_file(release).expect("remove");
        }
        write_file(workspace.0.path(), "refused", &format!("?name={name} "));
        for _run in 0..2 {
            let done = workspace.publish();
            dx_testing::assert_exit_code(&done, 1);
            let stderr = dx_testing::exit_codes::stderr(&done);
            assert!(stderr.contains("refused"), "{stderr}");
            let mut half = every.clone();
            assert!(half.remove(&(last.clone(), false)));
            assert!(half.insert((last.clone(), true)));
            assert_eq!(workspace.releases(), half);
        }

        write_file(workspace.0.path(), "refused", "nothing is refused");
        write_file(workspace.0.path(), "calls", "");
        dx_testing::assert_success(&workspace.publish());
        assert_eq!(workspace.releases(), every);
        assert_eq!(workspace.held().len(), every.len());
        assert_eq!(workspace.calls(CREATE).len(), 1);
    }

    #[test]
    fn a_write_that_github_limits_is_sent_again_after_the_time_it_names() {
        let workspace = Workspace::new();
        workspace.plan();
        write_file(workspace.0.path(), "limited", "uploads.github.com");
        dx_testing::assert_success(&workspace.publish());
        let uploads = workspace.calls("api https://uploads.github.com/");
        assert_eq!(uploads[0], uploads[1]);
        assert!(workspace.releases().iter().all(|&(_, draft)| !draft));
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
        for build in ["assets", "second"] {
            write_file(workspace.0.path(), &format!("{build}/{asset}"), "tampered");
        }
        dx_testing::assert_exit_code(&workspace.publish(), 1);
        assert_eq!(workspace.read("calls"), "");
        assert_eq!(workspace.read(PINS), NO_PINS);
    }

    #[test]
    fn a_plan_that_hides_a_differing_second_build_reaches_neither_github_nor_the_branch() {
        let line = registry().lines().next().expect("an asset").to_owned();
        let [tool, platform, asset] = line.split(' ').collect::<Vec<_>>()[..] else {
            panic!("{line}");
        };
        let workspace = Workspace::new();
        workspace.branch();
        workspace.plan();
        write_file(
            workspace.0.path(),
            &format!("second/{asset}"),
            "other bytes",
        );
        for done in [workspace.publish(), workspace.pin()] {
            dx_testing::assert_exit_code(&done, 1);
            let stderr = dx_testing::exit_codes::stderr(&done);
            assert!(
                stderr.contains(&format!("{tool} {platform}: {asset}: the first build")),
                "{stderr}"
            );
        }
        assert_eq!(workspace.read("calls"), "");
        assert_eq!(
            workspace.git(&["-C", "origin.git", "show", &format!("topic:{PINS}")]),
            NO_PINS
        );
    }

    #[test]
    fn a_second_set_that_is_missing_or_empty_reaches_neither_github_nor_the_branch() {
        let workspace = Workspace::new();
        workspace.branch();
        workspace.plan();
        let second = workspace.0.path().join("second");
        for (empty, reason) in [(false, "second: "), (true, ", the second no file")] {
            if empty {
                std::fs::create_dir_all(&second).expect("create");
            } else {
                std::fs::remove_dir_all(&second).expect("remove");
            }
            for done in [workspace.publish(), workspace.pin()] {
                dx_testing::assert_exit_code(&done, 1);
                let stderr = dx_testing::exit_codes::stderr(&done);
                assert!(stderr.contains(reason), "{stderr}");
            }
        }
        assert_eq!(workspace.read("calls"), "");
        assert_eq!(
            workspace.git(&["-C", "origin.git", "show", &format!("topic:{PINS}")]),
            NO_PINS
        );
    }

    #[test]
    fn verify_names_the_attested_assets_only_when_the_rebuild_matches_the_pins() {
        let workspace = Workspace::new();
        workspace.pin_here();
        dx_testing::assert_success(&workspace.verify("sums.txt"));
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
        let once = workspace.verify("tampered.txt");
        dx_testing::assert_exit_code(&once, 1);
        let differ = dx_testing::exit_codes::stderr(&once);
        assert!(
            differ.contains(&format!("{asset}: the first build made")),
            "{differ}"
        );

        write_file(workspace.0.path(), &format!("second/{asset}"), "tampered");
        let done = workspace.verify("tampered.txt");
        dx_testing::assert_exit_code(&done, 1);
        let stderr = dx_testing::exit_codes::stderr(&done);
        assert!(
            stderr.contains(&format!("pins sha256 {digest}")),
            "{stderr}"
        );
        assert!(!workspace.0.path().join("tampered.txt").exists());
    }

    #[test]
    fn verify_wants_every_pinned_file_in_a_public_release_with_the_pinned_digest() {
        let workspace = Workspace::new();
        workspace.pin_here();
        let asset = registry()
            .lines()
            .find_map(|line| line.split(' ').nth(2))
            .expect("an asset")
            .to_owned();
        let binary = format!("\"name\":\"{asset}\"");
        let release = workspace
            .held()
            .into_iter()
            .find(|path| dx_testing::read(path).contains(&binary))
            .expect("a release of the asset");
        let whole = dx_testing::read(&release);
        let tag =
            serde_json::from_str::<serde_json::Value>(&whole).expect("a release is JSON")["tag"]
                .as_str()
                .expect("a tag")
                .to_owned();
        write_file(workspace.0.path(), "calls", "");
        let digest = dx_testing::sha256_file(&workspace.0.path().join("assets").join(&asset))
            .expect("digest");
        for (held, reason) in [
            (String::new(), format!("{tag}: no public release")),
            (
                whole.replace("\"draft\":false", "\"draft\":true"),
                format!("{tag}: no public release"),
            ),
            (
                whole.replace(&binary, "\"name\":\"other\""),
                format!("{tag}: {asset} is missing"),
            ),
            (
                whole.replace(
                    &format!("\"name\":\"{asset}.SOURCE\""),
                    "\"name\":\"other\"",
                ),
                format!("{tag}: {asset}.SOURCE is missing"),
            ),
            (
                whole.replace(&digest, "0"),
                format!("{tag}: {asset} has digest sha256:0"),
            ),
        ] {
            assert_ne!(held, whole);
            std::fs::write(&release, held).expect("write");
            let done = workspace.verify("sums.txt");
            dx_testing::assert_exit_code(&done, 1);
            let stderr = dx_testing::exit_codes::stderr(&done);
            assert!(
                stderr.contains(&format!("owner/repo: {reason}")),
                "{stderr}"
            );
            assert!(!workspace.0.path().join("sums.txt").exists());
        }
        std::fs::write(&release, whole).expect("write");
        dx_testing::assert_success(&workspace.verify("sums.txt"));
        assert_eq!(
            workspace.calls(""),
            workspace.calls("api repos/owner/repo/releases --paginate ")
        );
    }

    #[test]
    fn every_changed_pin_and_no_other_must_be_public_and_attested_by_the_workflow_of_main() {
        let workspace = Workspace::new();
        workspace.pin_here();
        let attested = |base: &str| {
            workspace.run(&[
                "attested",
                "--dir",
                "branch",
                "--base",
                base,
                "--repo",
                "owner/source",
                "--out",
                "fetched",
            ])
        };
        let signed = || workspace.calls("attestation ");
        dx_testing::assert_success(&attested("HEAD"));
        assert_eq!(signed(), Vec::<String>::new());
        assert_eq!(workspace.read("downloads"), "");

        let pins = workspace.read(&format!("branch/{PINS}"));
        let mut before: serde_json::Value = serde_json::from_str(&pins).expect("pins are JSON");
        let _pin = before["tools"]
            .as_object_mut()
            .expect("tools are an object")
            .remove("deadnix")
            .expect("a pin");
        for text in [before.to_string(), pins] {
            write_file(workspace.0.path(), &format!("branch/{PINS}"), &text);
            let _done = workspace.git(&["-C", "branch", "commit", "--quiet", "-a", "-m", "pins"]);
        }
        let assets: Vec<String> = registry()
            .lines()
            .filter_map(|line| line.strip_prefix("deadnix ")?.split(' ').nth(1))
            .map(str::to_owned)
            .collect();
        dx_testing::assert_success(&attested("HEAD^1"));
        assert_eq!(signed().len(), assets.len());
        let checks = " --repo owner/source --signer-workflow owner/source/.github/workflows/prebuilt.yml --source-ref refs/heads/main --deny-self-hosted-runners ";
        assert!(signed().iter().all(|call| call.ends_with(checks)));
        let downloads = workspace.read("downloads");
        assert_eq!(downloads.lines().count(), assets.len());
        for asset in &assets {
            let download = format!("/{asset}");
            assert!(
                downloads.lines().any(|line| {
                    line.contains(
                        " https://github.com/owner/repo/releases/download/prebuilt-deadnix-",
                    ) && line.ends_with(&download)
                }),
                "{asset}"
            );
        }

        let first = assets.first().expect("an asset");
        let refused = |reason: &str| {
            let done = attested("HEAD^1");
            dx_testing::assert_exit_code(&done, 1);
            let stderr = dx_testing::exit_codes::stderr(&done);
            let of_first = format!("/{first}: {reason}");
            assert!(stderr.contains(&of_first), "{stderr}");
        };
        write_file(
            workspace.0.path(),
            "refused",
            &format!("verify fetched/{first} "),
        );
        refused("");
        write_file(workspace.0.path(), "refused", "nothing is refused");
        write_file(workspace.0.path(), &format!("assets/{first}"), "other");
        refused(&format!("{PINS} pins sha256 "));
    }

    #[test]
    fn verify_needs_a_github_release_url_to_check() {
        let workspace = Workspace::new();
        write_file(
            workspace.0.path(),
            PINS,
            r#"{"tools": {}, "urls": ["https://mirror/{release}/{asset}"]}"#,
        );
        let done = workspace.verify("sums.txt");
        dx_testing::assert_exit_code(&done, 1);
        let stderr = dx_testing::exit_codes::stderr(&done);
        assert!(stderr.contains("urls names no GitHub release"), "{stderr}");
    }
}
