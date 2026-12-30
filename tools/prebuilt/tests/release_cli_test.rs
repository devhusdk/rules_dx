#[cfg(test)]
mod tests {
    use dx_test_scratch::{TempDir, tempdir, write_file};
    use dx_testing::CommandExt as _;
    use std::collections::BTreeSet;
    use std::path::PathBuf;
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
  "repos/owner/source/pulls?state=open&"*" --paginate "*) cat pulls ;;
  "repos/owner/source/actions/workflows/prebuilt.yml/runs?"*" --paginate "*) cat runs ;;
  "repos/owner/repo/git/refs/tags/"*" --method DELETE "*) say '204 No Content' '' ;;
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
    [ ! -f meanwhile ] || . ./meanwhile
    say '204 No Content' '' ;;
  *) echo "unexpected: $*" >&2; exit 1 ;;
esac
"#;

    const CURL: &str = r#"echo "$*" >> downloads
if [ -e "published/${9##*/}" ]; then cp "published/${9##*/}" "$8"; else cp "assets/${9##*/}" "$8"; fi
"#;

    const CREATE: &str = "api repos/owner/repo/releases --include --method POST ";

    struct Workspace(TempDir, PathBuf);

    impl Workspace {
        fn new() -> Self {
            Self::of(&registry(), dx_testing::env_file("DX_FEW_ASSETS_RELEASE"))
        }

        fn of(registry: &str, release: PathBuf) -> Self {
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
            for asset in registry.lines().filter_map(|line| line.split(' ').nth(2)) {
                for (suffix, text) in [
                    ("", asset),
                    (".fingerprint", "f0"),
                    (".SOURCE", "repo rules_dx\n"),
                    (".source.tar.gz", "sources"),
                    (".licenses.tar.gz", "texts"),
                ] {
                    for build in ["assets", "second"] {
                        write_file(dir.path(), &format!("{build}/{asset}{suffix}"), text);
                    }
                }
            }
            Self(dir, release)
        }

        fn run(&self, args: &[&str]) -> Output {
            Command::new(&self.1)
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
            dx_testing::assert_success(&self.check());
        }

        fn check(&self) -> Output {
            self.run(&[
                "check", "--assets", "assets", "--second", "second", "--plan", "plan", "--out",
                "checked",
            ])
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
                "--attested",
                "checked",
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
            self.branch_with(NO_PINS);
        }

        fn branch_with(&self, pins: &str) {
            let root = self.0.path();
            write_file(root, &format!("branch/{PINS}"), pins);
            dx_test_git::init_bare(&root.join("origin.git"), root);
            dx_test_git::init_branch(&root.join("branch"), root, "base");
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
            self.pin_for("{}")
        }

        fn pin_for(&self, inputs: &str) -> Output {
            self.run(&[
                "pin", "--assets", "assets", "--second", "second", "--plan", "plan", "--dir",
                "branch", "--branch", "topic", "--inputs", inputs,
            ])
        }

        fn pushed(&self) -> serde_json::Value {
            let pins = self.git(&["-C", "origin.git", "show", &format!("topic:{PINS}")]);
            serde_json::from_str(&pins).expect("pins are JSON")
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

        fn held(&self) -> Vec<PathBuf> {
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
        dx_testing::read(&dx_testing::env_file("DX_FEW_ASSETS_REGISTRY"))
    }

    #[test]
    fn an_archive_is_pinned_only_when_the_merged_branch_still_has_the_inputs_it_was_built_from() {
        const ASSET: &str = "dx-maven-resolver-any.jar";
        let old = serde_json::json!({
            "inputs_sha256": "old",
            "release": "prebuilt-maven_resolver-000000000000",
            "sha256": {"any": "0"},
        });
        let mut pinned: serde_json::Value = serde_json::from_str(NO_PINS).expect("JSON");
        pinned["tools"]["maven_resolver"] = old.clone();
        for (before, inputs, key, warning) in [
            (
                pinned.to_string(),
                r#"{"maven_resolver": "built"}"#,
                "built",
                None,
            ),
            (
                pinned.to_string(),
                r#"{"maven_resolver": "old"}"#,
                "old",
                Some("changed its inputs"),
            ),
            (pinned.to_string(), "{}", "old", Some("removed the archive")),
            (
                NO_PINS.to_owned(),
                r#"{"maven_resolver": "new"}"#,
                "",
                Some("changed its inputs"),
            ),
        ] {
            let workspace = Workspace::new();
            for build in ["assets", "second"] {
                write_file(
                    workspace.0.path(),
                    &format!("{build}/{ASSET}.SOURCE"),
                    "repo rules_dx\nkey built\n",
                );
            }
            workspace.branch_with(&before);
            workspace.plan();
            let done = workspace.pin_for(inputs);
            dx_testing::assert_success(&done);
            let pins = workspace.pushed();
            let pin = &pins["tools"]["maven_resolver"];
            assert_eq!(pin["inputs_sha256"].as_str().unwrap_or_default(), key);
            assert_eq!(*pin == old, key == "old");
            assert!(pins["tools"]["deadnix"]["release"].is_string(), "{pins}");
            let printed = String::from_utf8_lossy(&done.stdout);
            let expected = warning.map(|reason| {
                format!("::warning::maven_resolver keeps its old pin: main or topic {reason} ")
            });
            match expected {
                Some(text) => assert!(printed.contains(&text), "{printed}"),
                None => assert!(!printed.contains("::warning::"), "{printed}"),
            }
        }
    }

    #[test]
    fn an_archive_without_a_key_is_refused_when_the_merged_branch_has_one() {
        let workspace = Workspace::new();
        workspace.branch();
        workspace.plan();
        let before = workspace.pushed();
        let refused = workspace.pin_for(r#"{"maven_resolver": "new"}"#);
        assert!(!refused.status.success());
        let printed = String::from_utf8_lossy(&refused.stderr);
        assert!(printed.contains("maven_resolver: "), "{printed}");
        assert_eq!(workspace.pushed(), before);
        dx_testing::assert_success(&workspace.pin_for(r#"{"maven_resolver": ""}"#));
        assert_ne!(workspace.pushed(), before);
    }

    const LIBRARY: &str = "dx-maven-resolver-any.jar";
    const PROGRAMS: [&str; 2] = ["dx-deadnix-linux-x86_64", "dx-deadnix-macos-arm64"];

    fn tar_gz(members: &[(&str, &str)]) -> Vec<u8> {
        let mut tar = dx_archive::TarStream::new(Vec::new());
        for (name, text) in members {
            let size = u64::try_from(text.len()).expect("a size");
            tar.add_file_from(name, size, &mut text.as_bytes(), 0o644)
                .expect("add");
        }
        dx_archive::gzip(&tar.finish().expect("finish")).expect("gzip")
    }

    fn write_bytes(workspace: &Workspace, path: &str, bytes: &[u8]) {
        let path = workspace.0.path().join(path);
        std::fs::create_dir_all(path.parent().expect("a directory")).expect("create");
        std::fs::write(path, bytes).expect("write");
    }

    fn built_from(workspace: &Workspace, asset: &str, members: &[(&str, &str)]) {
        for build in ["assets", "second"] {
            write_bytes(
                workspace,
                &format!("{build}/{asset}.source.tar.gz"),
                &tar_gz(members),
            );
        }
    }

    fn keep_only(workspace: &Workspace, assets: &[&str]) {
        for build in ["assets", "second"] {
            for entry in std::fs::read_dir(workspace.0.path().join(build)).expect("list") {
                let path = entry.expect("an entry").path();
                let name = path.file_name().expect("a name").to_string_lossy();
                if !assets.iter().any(|asset| name.starts_with(asset)) {
                    std::fs::remove_file(&path).expect("remove");
                }
            }
        }
    }

    fn stale_library() -> serde_json::Value {
        serde_json::json!({
            "inputs_sha256": "old",
            "release": "prebuilt-maven_resolver-000000000000",
            "sha256": {"any": "0"},
        })
    }

    fn named(workspace: &Workspace, command: &str, tools: &str) -> Output {
        let args: &[&str] = match command {
            "plan" => &["--out", "plan"],
            "check" => &["--plan", "plan", "--out", "checked"],
            "publish" => &[
                "--plan",
                "plan",
                "--attested",
                "checked",
                "--repo",
                "owner/repo",
                "--commit",
                "https://commit",
                "--run",
                "https://run",
            ],
            _ => &[
                "--plan", "plan", "--dir", "branch", "--branch", "topic", "--inputs", "{}",
            ],
        };
        workspace.list_held();
        let all = [
            &[
                command, "--assets", "assets", "--second", "second", "--tools", tools,
            ][..],
            args,
        ];
        workspace.run(&all.concat())
    }

    fn refused(done: &Output, reason: &str) {
        dx_testing::assert_exit_code(done, 1);
        let stderr = dx_testing::exit_codes::stderr(done);
        assert!(stderr.contains(reason), "{stderr}");
    }

    fn with_one_stale_pin(published: Option<&[(&str, &str)]>) -> Workspace {
        let workspace = Workspace::new();
        let mut pinned: serde_json::Value = serde_json::from_str(NO_PINS).expect("JSON");
        pinned["tools"]["maven_resolver"] = stale_library();
        workspace.branch_with(&pinned.to_string());
        keep_only(&workspace, &PROGRAMS);
        for program in PROGRAMS {
            built_from(
                &workspace,
                program,
                &[
                    ("program-source/rules_dx/shared.rs", "new"),
                    ("program-source/rules_dx/program.rs", "program"),
                ],
            );
        }
        if let Some(members) = published {
            write_bytes(
                &workspace,
                &format!("published/{LIBRARY}.source.tar.gz"),
                &tar_gz(members),
            );
        }
        for command in ["plan", "check", "publish"] {
            dx_testing::assert_success(&named(&workspace, command, "deadnix"));
        }
        workspace
    }

    #[test]
    fn named_tools_are_published_and_pinned_and_every_other_pin_stays() {
        let workspace = with_one_stale_pin(Some(&[
            ("library-source/rules_dx/shared.rs", "new"),
            ("library-source/rules_dx/library.rs", "library"),
        ]));
        let done = named(&workspace, "pin", "deadnix");
        dx_testing::assert_success(&done);
        let pins = workspace.pushed();
        assert_eq!(pins["tools"]["maven_resolver"], stale_library());
        assert!(pins["tools"]["deadnix"]["release"].is_string(), "{pins}");
        let tags: Vec<String> = workspace
            .releases()
            .into_iter()
            .map(|(tag, _)| tag)
            .collect();
        assert_eq!(tags.len(), 1, "{tags:?}");
        assert!(tags[0].starts_with("prebuilt-deadnix-"), "{tags:?}");
        let printed = String::from_utf8_lossy(&done.stdout);
        assert!(!printed.contains("::warning::"), "{printed}");
    }

    #[test]
    fn a_named_tool_warns_of_a_pinned_tool_built_from_other_bytes_of_a_shared_source() {
        let workspace = with_one_stale_pin(Some(&[("library-source/rules_dx/shared.rs", "old")]));
        let done = named(&workspace, "pin", "deadnix");
        dx_testing::assert_success(&done);
        let printed = String::from_utf8_lossy(&done.stdout);
        for part in [
            "::warning::maven_resolver is pinned to a build from other sources",
            "rules_dx/shared.rs",
            "Name it in tools too.",
        ] {
            assert!(printed.contains(part), "{printed}");
        }
        assert_eq!(
            workspace.pushed()["tools"]["maven_resolver"],
            stale_library()
        );
    }

    #[test]
    fn a_pinned_tool_whose_sources_cannot_be_read_stops_the_pin() {
        let workspace = with_one_stale_pin(None);
        let before = workspace.pushed();
        refused(&named(&workspace, "pin", "deadnix"), LIBRARY);
        assert_eq!(workspace.pushed(), before);
    }

    #[test]
    fn a_set_that_differs_from_the_named_tools_reaches_neither_github_nor_the_branch() {
        let workspace = Workspace::new();
        workspace.branch();
        refused(&named(&workspace, "plan", "nope"), "no recipe builds nope");
        refused(&named(&workspace, "plan", "deadnix"), LIBRARY);
        assert!(!workspace.0.path().join("plan").exists());

        workspace.plan();
        for command in ["check", "publish", "pin"] {
            refused(
                &named(&workspace, command, "deadnix"),
                "not named: maven_resolver",
            );
        }

        keep_only(&workspace, &PROGRAMS);
        refused(
            &named(&workspace, "plan", "deadnix,maven_resolver"),
            &format!("not built: assets/{LIBRARY}"),
        );
        dx_testing::assert_success(&named(&workspace, "plan", "deadnix"));
        for command in ["check", "publish", "pin"] {
            refused(
                &named(&workspace, command, "deadnix,maven_resolver"),
                "not built: maven_resolver",
            );
        }
        assert_eq!(workspace.releases(), BTreeSet::new());
        assert_eq!(
            workspace.calls("api repos/owner/repo/releases "),
            Vec::<String>::new()
        );
    }

    #[test]
    fn an_empty_tool_list_means_every_tool() {
        let workspace = Workspace::new();
        dx_testing::assert_success(&named(&workspace, "plan", ""));
        dx_testing::assert_success(&named(&workspace, "check", ""));
        let every = workspace.read("checked");
        workspace.plan();
        assert_eq!(workspace.read("checked"), every);
        keep_only(&workspace, &PROGRAMS);
        refused(
            &named(&workspace, "plan", ""),
            &format!("not built: assets/{LIBRARY}"),
        );
    }

    #[test]
    fn a_run_is_refused_before_its_builds_when_main_changed_what_it_builds() {
        let workspace = Workspace::new();
        let current = |merged, tools| {
            workspace.run(&[
                "current",
                "--branch-inputs",
                r#"{"deadnix":"a","maven_resolver":"b"}"#,
                "--inputs",
                merged,
                "--tools",
                tools,
            ])
        };
        let moved = r#"{"deadnix":"a","maven_resolver":"c","new":"d"}"#;
        dx_testing::assert_success(&current(moved, "deadnix"));
        refused(&current(moved, ""), "inputs of maven_resolver,");
        refused(&current("{}", "deadnix"), "inputs of deadnix,");
        refused(&current("[]", ""), "--inputs: ");
    }

    #[test]
    fn hosts_are_those_that_build_the_named_tools_or_every_tool() {
        let workspace = Workspace::new();
        let hosts = |tools| workspace.run(&["hosts", "--tools", tools, "--out", "outputs"]);
        for (tools, platforms) in [
            ("maven_resolver", r#"["linux_x86_64"]"#),
            (
                "maven_resolver,deadnix",
                r#"["linux_x86_64","macos_arm64"]"#,
            ),
            ("", r#"["linux_x86_64","macos_arm64"]"#),
        ] {
            dx_testing::assert_success(&hosts(tools));
            assert_eq!(
                workspace.read("outputs"),
                format!("platforms={platforms}\n")
            );
        }
        refused(&hosts("nope"), "no recipe builds nope");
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
    fn every_registered_asset_fits_in_a_plan_that_check_accepts() {
        let registry = dx_testing::read(&dx_testing::env_file("DX_PREBUILT_REGISTRY"));
        let workspace = Workspace::of(&registry, dx_testing::env_file("DX_PREBUILT_RELEASE"));
        workspace.plan();
        let sums = workspace.read("checked");
        let listed: BTreeSet<&str> = sums
            .lines()
            .filter_map(|line| line.split_once("  "))
            .map(|(_, name)| name)
            .collect();
        for asset in registry.lines().filter_map(|line| line.split(' ').nth(2)) {
            assert!(listed.contains(asset), "{asset}");
        }
    }

    #[test]
    fn two_builds_that_differ_in_any_file_give_no_plan() {
        let line = registry().lines().next().expect("an asset").to_owned();
        let [tool, platform, asset, _] = line.split(' ').collect::<Vec<_>>()[..] else {
            panic!("{line}");
        };
        let workspace = Workspace::new();
        for build in ["assets", "second"] {
            for suffix in [
                "",
                ".SOURCE",
                ".source.tar.gz",
                ".licenses.tar.gz",
                ".fingerprint",
            ] {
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
    fn only_a_plan_that_lists_the_files_as_they_are_gives_digests_to_sign() {
        let workspace = Workspace::new();
        dx_testing::assert_success(&workspace.try_plan());
        let checked = workspace.0.path().join("checked");
        let sums = workspace.read("plan/sha256sums.txt");
        let (digest, rest) = sums.split_once(' ').expect("a digest and a name");
        let asset = rest.lines().next().expect("a name").trim();
        for (path, forged, reason) in [
            (
                "plan/sha256sums.txt".to_owned(),
                format!("{} {rest}", "0".repeat(digest.len())),
                "does not list the files as they are",
            ),
            (
                "plan/sha256sums.txt".to_owned(),
                format!("{sums}{digest}  another-file\n"),
                "does not list the files as they are",
            ),
            (
                format!("second/{asset}"),
                "other bytes".to_owned(),
                "the first build",
            ),
        ] {
            let whole = workspace.read(&path);
            write_file(workspace.0.path(), &path, &forged);
            let done = workspace.check();
            dx_testing::assert_exit_code(&done, 1);
            let stderr = dx_testing::exit_codes::stderr(&done);
            assert!(stderr.contains(reason), "{stderr}");
            assert!(!checked.exists(), "{path}");
            write_file(workspace.0.path(), &path, &whole);
        }
        dx_testing::assert_success(&workspace.check());
        assert_eq!(workspace.read("checked"), sums);
    }

    #[test]
    fn files_that_differ_from_the_attested_list_reach_github_with_nothing() {
        let workspace = Workspace::new();
        workspace.plan();
        write_file(workspace.0.path(), "refused", "api");
        let attested = workspace.read("checked");
        let (first, rest) = attested.split_once('\n').expect("two files");
        let refused = || {
            let done = workspace.publish();
            dx_testing::assert_exit_code(&done, 1);
            let stderr = dx_testing::exit_codes::stderr(&done);
            assert!(
                stderr.contains("checked does not list the files as they are"),
                "{stderr}"
            );
            assert_eq!(workspace.read("calls"), "");
        };
        for list in [rest.to_owned(), format!("{attested}{first}-lost\n")] {
            write_file(workspace.0.path(), "checked", &list);
            refused();
        }
        write_file(workspace.0.path(), "checked", &attested);
        let (_, asset) = first.split_once("  ").expect("a digest and a name");
        for build in ["assets", "second"] {
            write_file(workspace.0.path(), &format!("{build}/{asset}"), "swapped");
        }
        dx_testing::assert_success(&workspace.try_plan());
        refused();
    }

    #[test]
    fn a_plan_that_hides_a_differing_second_build_reaches_neither_github_nor_the_branch() {
        let line = registry().lines().next().expect("an asset").to_owned();
        let [tool, platform, asset, _] = line.split(' ').collect::<Vec<_>>()[..] else {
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
    fn verify_of_a_release_without_a_platform_needs_no_build_on_that_host() {
        let workspace = Workspace::new();
        workspace.pin_here();
        let macos = "dx-deadnix-macos-arm64";
        for build in ["assets", "second"] {
            std::fs::remove_file(workspace.0.path().join(build).join(macos)).expect("remove");
        }
        let every = workspace.verify("every.txt");
        dx_testing::assert_exit_code(&every, 1);
        workspace.list_held();
        dx_testing::assert_success(&workspace.run(&[
            "verify",
            "--assets",
            "assets",
            "--second",
            "second",
            "--manifest",
            "sums.txt",
            "--platforms",
            r#"["linux_x86_64"]"#,
        ]));
        let sums = workspace.read("sums.txt");
        assert!(sums.contains("dx-deadnix-linux-x86_64"), "{sums}");
        assert!(!sums.contains(macos), "{sums}");
    }

    fn name(tool: &str) -> String {
        format!("prebuilt-{tool}-0123456789ab")
    }

    fn days_ago(days: u64) -> u64 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("a time")
            .as_secs()
            - days * 24 * 60 * 60
    }

    struct History(Workspace);

    impl History {
        fn new() -> Self {
            let history = Self(Workspace::new());
            let commit = |tool: &str| history.commit(tool);
            let git = |args: &[&str]| history.git(args);
            history.0.branch();
            commit("replaced");
            commit("current");
            git(&["push", "--quiet", "origin", "HEAD:refs/heads/main"]);
            git(&["checkout", "--quiet", "-b", "main"]);

            for tool in ["tagged", "branched", "merged", "pulled", "closed"] {
                git(&["checkout", "--quiet", "-b", tool, "main"]);
                commit(tool);
            }
            git(&["push", "--quiet", "origin", "tagged:refs/tags/v1"]);
            git(&["push", "--quiet", "origin", "branched"]);
            git(&["push", "--quiet", "origin", "pulled:refs/pull/7/head"]);
            git(&["push", "--quiet", "origin", "closed:refs/pull/8/head"]);
            git(&["checkout", "--quiet", "main"]);
            git(&["merge", "--quiet", "-s", "ours", "-m", "ours", "merged"]);
            git(&["push", "--quiet", "origin", "main"]);
            history.clone_origin(&[]);
            write_file(history.0.0.path(), "pulls", "7\n");
            write_file(history.0.0.path(), "runs", "");
            for (id, tool) in [
                "replaced", "current", "tagged", "branched", "merged", "pulled", "closed", "never",
            ]
            .into_iter()
            .enumerate()
            {
                history.hold(id, &name(tool), false, Some(days_ago(31)));
            }
            history.hold(20, &name("recent"), false, Some(days_ago(29)));
            history.hold(21, "v1.0.0", false, Some(days_ago(400)));
            history.hold(22, &name("draft"), true, None);
            history
        }

        fn git(&self, args: &[&str]) {
            let _done = self.0.git(&[&["-C", "branch"], args].concat());
        }

        fn commit(&self, tool: &str) {
            self.commit_at(PINS, tool);
        }

        fn commit_at(&self, path: &str, tool: &str) {
            let pins = serde_json::json!({
                "tools": {"tool": {"release": name(tool), "sha256": {}}},
                "urls": ["https://github.com/owner/repo/releases/download/{release}/{asset}"],
            });
            write_file(
                self.0.0.path(),
                &format!("branch/{path}"),
                &pins.to_string(),
            );
            self.git(&["commit", "--quiet", "-a", "-m", tool]);
        }

        fn clone_origin(&self, options: &[&str]) {
            let url = format!("file://{}", self.0.0.path().join("origin.git").display());
            let clone = [
                &["clone", "--quiet", "--branch", "main"],
                options,
                &[&url, "clone"],
            ];
            let _done = self.0.git(&clone.concat());
        }

        fn hold(&self, id: usize, tag: &str, draft: bool, published: Option<u64>) {
            let release = serde_json::json!({
                "assets": [], "draft": draft, "id": id, "published": published, "tag": tag,
            });
            write_file(
                self.0.0.path(),
                &format!("held/{id}"),
                &format!("{release}\n"),
            );
        }

        fn clean(&self, delete: &[&str]) -> Output {
            self.0.list_held();
            let clean = [
                "clean",
                "--repo",
                "owner/repo",
                "--source",
                "owner/source",
                "--dir",
                "clone",
                "--older-than-days",
                "30",
            ];
            self.0.run(&[&clean[..], delete].concat())
        }

        fn deletes(&self) -> Vec<String> {
            self.0
                .calls("api ")
                .into_iter()
                .filter(|call| call.contains(" DELETE "))
                .collect()
        }
    }

    #[test]
    fn clean_deletes_only_old_releases_that_nothing_ever_pinned_and_only_when_told() {
        let history = History::new();
        let doomed = [name("closed"), name("never")];
        let before = history.0.releases();
        for list_only in [&[][..], &["--delete", "false"]] {
            let listed = history.clean(list_only);
            dx_testing::assert_success(&listed);
            let stdout = String::from_utf8_lossy(&listed.stdout);
            let plan = stdout.lines().last().expect("a list");
            assert!(
                plan.starts_with("deleted nothing, would delete 2: "),
                "{plan}"
            );
            assert!(doomed.iter().all(|tag| plan.contains(tag)), "{plan}");
            assert_eq!(history.deletes(), Vec::<String>::new());
            assert_eq!(history.0.releases(), before);
        }

        dx_testing::assert_success(&history.clean(&["--delete", "true"]));
        let kept = before
            .into_iter()
            .filter(|(tag, _)| !doomed.contains(tag))
            .collect::<BTreeSet<_>>();
        assert_eq!(history.0.releases(), kept);
        assert_eq!(history.deletes().len(), 2 * doomed.len());
        for tag in &doomed {
            let gone = format!("api repos/owner/repo/git/refs/tags/{tag} ");
            assert_eq!(history.0.calls(&gone).len(), 1);
        }
    }

    #[test]
    fn a_failed_query_a_shallow_clone_or_lost_pins_delete_nothing() {
        let history = History::new();
        let refused = |reason: &str| {
            let done = history.clean(&["--delete", "true"]);
            dx_testing::assert_exit_code(&done, 1);
            let stderr = dx_testing::exit_codes::stderr(&done);
            assert!(stderr.contains(reason), "{stderr}");
            assert_eq!(history.deletes(), Vec::<String>::new());
        };
        write_file(history.0.0.path(), "refused", "pulls");
        refused("refused");
        write_file(history.0.0.path(), "refused", "nothing is refused");
        write_file(history.0.0.path(), "pulls", "9\n");
        refused("refs/pull/9/head");
        write_file(history.0.0.path(), "pulls", "7\n");

        let present = history.0.read(&format!("clone/{PINS}"));
        write_file(
            history.0.0.path(),
            &format!("clone/{PINS}"),
            &present.replace(&name("current"), &name("unknown")),
        );
        refused(&format!(
            "lacks the present pins of {PINS}: {}",
            name("unknown")
        ));

        std::fs::remove_dir_all(history.0.0.path().join("clone")).expect("remove");
        history.clone_origin(&["--depth", "1"]);
        refused("shallow clone");
    }

    #[test]
    fn a_pin_that_only_an_old_path_of_the_file_ever_held_is_kept() {
        let history = History::new();
        let git = |args: &[&str]| history.git(args);
        git(&["checkout", "--quiet", "-b", "old", "main"]);
        git(&["mv", PINS, "pins-of-old.json"]);
        history.commit_at("pins-of-old.json", "never");
        git(&["push", "--quiet", "origin", "old:refs/tags/v0"]);
        git(&["mv", "pins-of-old.json", PINS]);
        history.commit("current");
        git(&["push", "--quiet", "origin", "old:refs/heads/main"]);
        dx_testing::assert_success(&history.clean(&["--delete", "true"]));
        let left = history.0.releases();
        assert!(left.contains(&(name("never"), false)), "{left:?}");
        assert!(!left.contains(&(name("closed"), false)), "{left:?}");
    }

    #[test]
    fn a_pull_request_opened_during_the_deletion_keeps_what_it_pins() {
        let history = History::new();
        for (pull, tool) in [("9", "closed"), ("10", "never")] {
            history.git(&["checkout", "--quiet", "-b", pull, "main"]);
            history.commit(tool);
            history.git(&[
                "push",
                "--quiet",
                "origin",
                &format!("{pull}:refs/pull/{pull}/head"),
            ]);
        }
        write_file(
            history.0.0.path(),
            "meanwhile",
            "printf '7\\n9\\n10\\n' > pulls\n",
        );
        let done = history.clean(&["--delete", "true"]);
        dx_testing::assert_success(&done);
        let stdout = String::from_utf8_lossy(&done.stdout);
        assert!(
            stdout.contains("kept, pinned since the list 1: "),
            "{stdout}"
        );
        assert_eq!(history.deletes().len(), 2);
    }

    #[test]
    fn a_deletion_stops_while_a_run_may_publish() {
        const RUN: &str = "https://run/1";
        let history = History::new();
        let stopped = |deletes: usize| {
            let done = history.clean(&["--delete", "true"]);
            dx_testing::assert_exit_code(&done, 1);
            let stderr = dx_testing::exit_codes::stderr(&done);
            assert!(
                stderr.contains(&format!("has not finished: {RUN}")),
                "{stderr}"
            );
            assert_eq!(history.deletes().len(), deletes);
        };
        write_file(history.0.0.path(), "runs", RUN);
        dx_testing::assert_success(&history.clean(&[]));
        stopped(0);
        write_file(history.0.0.path(), "runs", "");
        write_file(
            history.0.0.path(),
            "meanwhile",
            &format!("echo {RUN} > runs\n"),
        );
        stopped(2);
    }

    #[test]
    fn a_deletion_that_github_tells_to_wait_fails_at_once() {
        let history = History::new();
        write_file(history.0.0.path(), "limited", "DELETE");
        let done = history.clean(&["--delete", "true"]);
        dx_testing::assert_exit_code(&done, 1);
        assert_eq!(history.deletes().len(), 1);
    }

    #[test]
    fn a_clean_that_fails_names_what_it_deleted() {
        let history = History::new();
        write_file(
            history.0.0.path(),
            "refused",
            &format!("tags/{}", name("closed")),
        );
        let done = history.clean(&["--delete", "true"]);
        dx_testing::assert_exit_code(&done, 1);
        let stderr = dx_testing::exit_codes::stderr(&done);
        assert!(
            stderr.contains(&format!("{} failed, deleted ", name("closed"))),
            "{stderr}"
        );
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
