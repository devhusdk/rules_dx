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
case "$1 $2 $*" in
  *"$(cat refused)"*) echo refused >&2; exit 1 ;;
  "release create "*) echo "{\"tag\":\"$3\",\"draft\":true,\"body\":\"\",\"assets\":[]}" >> releases ;;
  "api repos/owner/repo/releases "*) cat releases ;;
  "pr list "*) echo 7 ;;
  "api graphql "*) cat open ;;
esac
"#;

    struct Workspace(TempDir);

    impl Workspace {
        fn new(releases: &str) -> Self {
            let dir = tempdir("prebuilt-release");
            for (path, text) in [
                (PINS, NO_PINS),
                ("releases", releases),
                ("open", "{}"),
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
                .args(["--repo", "owner/repo"])
                .current_dir(self.0.path())
                .env_remove("BUILD_WORKSPACE_DIRECTORY")
                .env(
                    "PATH",
                    dx_testing::path_prepended([self.0.path().join("bin").as_path()]),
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

        fn pins(&self) -> serde_json::Value {
            serde_json::from_str(&self.read(PINS)).expect("pins are JSON")
        }

        fn pinned(&self) -> BTreeSet<String> {
            self.pins()["tools"]
                .as_object()
                .expect("tools are an object")
                .values()
                .map(|pin| pin["release"].as_str().expect("release").to_owned())
                .collect()
        }
    }

    fn registry() -> String {
        dx_testing::read(&dx_testing::env_file("DX_PREBUILT_REGISTRY"))
    }

    fn tag(call: &str) -> String {
        call.split(' ').nth(2).unwrap_or_default().to_owned()
    }

    const UPLOAD: [&str; 5] = ["upload", "--assets", "assets", "--built-for", "main"];

    #[test]
    fn an_upload_makes_drafts_and_publishes_them_only_when_asked() {
        let workspace = Workspace::new("");
        dx_testing::assert_success(&workspace.run(&UPLOAD));
        let created = workspace.calls("release create ");
        let pinned = workspace.pinned();
        assert_eq!(
            created
                .iter()
                .map(|call| tag(call))
                .collect::<BTreeSet<_>>(),
            pinned
        );
        assert_eq!(
            workspace.pins()["urls"],
            serde_json::json!(["https://prebuilts/{release}/{asset}"])
        );
        for call in &created {
            assert!(
                call.contains(" --draft ") && call.contains(" --repo owner/repo "),
                "{call}"
            );
        }
        assert_eq!(workspace.calls("release edit "), Vec::<String>::new());

        dx_testing::assert_success(&workspace.run(&[&UPLOAD[..], &["--publish", "abc"]].concat()));
        assert_eq!(workspace.calls("release create ").len(), created.len());
        let published = workspace.calls("release edit ");
        assert_eq!(
            published
                .iter()
                .map(|call| tag(call))
                .collect::<BTreeSet<_>>(),
            pinned
        );
        for call in &published {
            assert!(
                call.contains(" --draft=false --latest=false --target abc --repo owner/repo "),
                "{call}"
            );
        }
    }

    #[test]
    fn a_failed_upload_pins_and_publishes_nothing() {
        let workspace = Workspace::new("");
        write_file(workspace.0.path(), "refused", "release create ");
        let done = workspace.run(&[&UPLOAD[..], &["--publish", "abc"]].concat());
        dx_testing::assert_exit_code(&done, 1);
        let stderr = dx_testing::exit_codes::stderr(&done);
        assert!(stderr.contains("refused"), "{stderr}");
        assert_eq!(workspace.pinned(), BTreeSet::new());
        assert_eq!(workspace.calls("release edit "), Vec::<String>::new());
    }

    #[test]
    fn prune_deletes_only_unpinned_drafts_of_the_branch() {
        let body =
            "Prebuilt tool binaries with their sources and licence texts, first built for topic.";
        let releases = [
            ("prebuilt-a-1", true, body),
            ("prebuilt-a-2", true, body),
            ("prebuilt-a-3", false, body),
            ("prebuilt-a-4", true, "by hand"),
        ]
        .map(|(tag, draft, text)| {
            let release =
                serde_json::json!({"tag": tag, "draft": draft, "body": text, "assets": []});
            format!("{release}\n")
        })
        .concat();
        let workspace = Workspace::new(&releases);
        let pins = r#"{"tools": {"a": {"release": "prebuilt-a-2", "sha256": {}}}, "urls": []}"#;
        let open = serde_json::json!({"pins0": {"text": pins}, "pins1": null});
        write_file(workspace.0.path(), "open", &open.to_string());
        dx_testing::assert_success(&workspace.run(&["prune", "--built-for", "topic"]));
        assert_eq!(
            workspace.calls("release delete "),
            ["release delete prebuilt-a-1 --yes --repo owner/repo "]
        );
        let query = workspace.calls("api graphql ").concat();
        for reference in ["HEAD:", "refs/pull/7/head:"] {
            assert!(query.contains(&format!("{reference}{PINS}")), "{query}");
        }
    }

    #[test]
    fn verify_names_the_attested_assets_only_when_the_rebuild_matches_the_pins() {
        let workspace = Workspace::new("");
        dx_testing::assert_success(&workspace.run(&UPLOAD));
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
