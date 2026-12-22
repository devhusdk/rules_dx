#[cfg(test)]
mod tests {
    use dx_test_scratch::{TempDir, tempdir, write_file};
    use dx_testing::CommandExt as _;
    use serde_json::{Value, json};
    use std::process::{Command, Output};

    const DISTDIR: &str = "temp/dx-prebuilt-distdir";
    const GH: &str = r#"echo "$*" | tr '\n' ' ' >> calls
echo >> calls
case "$1 $2" in
  "api repos/owner/repo/releases?per_page=100")
    while [ "$1" != --jq ]; do shift; done
    jq -c "$2" releases
    ;;
  "release download")
    while [ "$#" -gt 0 ]; do
      case "$1" in
        --dir) dir="$2" ;;
        --pattern) echo "$2" > "$dir/$2" ;;
      esac
      shift
    done
    ;;
  *) exit 2 ;;
esac
"#;

    struct Workspace {
        dir: TempDir,
        temp: String,
    }

    impl Workspace {
        fn new(pins: &Value, releases: &Value) -> Self {
            let dir = tempdir("prebuilt-distdir");
            write_file(
                dir.path(),
                "cli/prebuilt/prebuilt.json",
                &format!("{pins}\n"),
            );
            write_file(dir.path(), "releases", &releases.to_string());
            write_file(dir.path(), "calls", "");
            write_file(dir.path(), "user.bazelrc", "common --color=yes\n");
            dx_testing::shell_script(&dir.path().join("bin/gh"), GH);
            let temp = dir.path().join("temp").display().to_string();
            Self { dir, temp }
        }

        fn run(&self) -> Output {
            Command::new("bash")
                .arg(dx_testing::env_file("DX_PREBUILT_DISTDIR_SH"))
                .current_dir(self.dir.path())
                .env_clear()
                .env(
                    "PATH",
                    dx_testing::path_with_system_tools(&self.dir.path().join("bin")),
                )
                .env("RUNNER_TEMP", &self.temp)
                .env("GITHUB_REPOSITORY", "owner/repo")
                .run_output()
                .expect("run distdir.sh")
        }

        fn read(&self, path: &str) -> String {
            dx_testing::read(&self.dir.path().join(path))
        }

        fn exists(&self, path: &str) -> bool {
            self.dir.path().join(path).exists()
        }

        fn downloads(&self) -> usize {
            self.read("calls")
                .lines()
                .filter(|call| call.starts_with("release download "))
                .count()
        }

        fn assert_rc(&self, dir: &str) {
            assert_eq!(
                self.read("user.bazelrc"),
                format!("common --color=yes\ncommon --distdir={dir}\n")
            );
        }
    }

    fn pins() -> Value {
        json!({
            "deadnix": {"release": "prebuilt-deadnix-1", "sha256": {"linux_x86_64": "s"}},
            "llvm_runtimes": {"key": "k", "release": "prebuilt-llvm_runtimes-1", "sha256": {"macos_aarch64": "s"}},
        })
    }

    fn release(tag: &str, draft: bool, binaries: &[&str]) -> Value {
        let assets: Vec<Value> = binaries
            .iter()
            .flat_map(|binary| {
                ["", ".SOURCE", ".source.tar.gz", ".licenses.tar.gz"]
                    .map(|suffix| json!({"name": format!("{binary}{suffix}")}))
            })
            .collect();
        json!({"tag_name": tag, "draft": draft, "body": "a\nb", "assets": assets})
    }

    const TOOL: [&str; 2] = ["dx-deadnix-linux-x86_64", "dx-deadnix-windows-x86_64"];
    const ARCHIVE: &str = "dx-llvm-runtimes-macos_aarch64.tar.zst";

    fn releases(tool_draft: bool, archive_draft: bool) -> Value {
        json!([
            release("prebuilt-deadnix-0", true, &["dx-deadnix-old"]),
            release("prebuilt-deadnix-1", tool_draft, &TOOL),
            release("prebuilt-llvm_runtimes-1", archive_draft, &[ARCHIVE]),
        ])
    }

    #[test]
    fn no_pins_ask_github_nothing() {
        let workspace = Workspace::new(&json!({}), &json!([]));
        dx_testing::assert_success(&workspace.run());
        assert_eq!(workspace.read("calls"), "");
        workspace.assert_rc(&format!("{}/dx-prebuilt-distdir", workspace.temp));
        assert!(workspace.exists(&format!("{DISTDIR}/drafts.txt")));
    }

    #[test]
    fn the_binaries_of_pinned_drafts_are_downloaded() {
        for (tool_draft, archive_draft) in
            [(true, true), (true, false), (false, true), (false, false)]
        {
            let workspace = Workspace::new(&pins(), &releases(tool_draft, archive_draft));
            dx_testing::assert_success(&workspace.run());
            for (names, draft) in [(&TOOL[..], tool_draft), (&[ARCHIVE][..], archive_draft)] {
                for name in names {
                    assert_eq!(workspace.exists(&format!("{DISTDIR}/{name}")), draft);
                    assert!(!workspace.exists(&format!("{DISTDIR}/{name}.SOURCE")));
                    assert!(!workspace.exists(&format!("{DISTDIR}/{name}.source.tar.gz")));
                }
            }
            assert!(!workspace.exists(&format!("{DISTDIR}/dx-deadnix-old")));
            assert_eq!(
                workspace.downloads(),
                usize::from(tool_draft) + usize::from(archive_draft)
            );
            workspace.assert_rc(&format!("{}/dx-prebuilt-distdir", workspace.temp));
        }
    }

    #[test]
    fn a_release_the_token_cannot_see_stops_the_setup() {
        let seen = json!([release("prebuilt-llvm_runtimes-1", true, &[ARCHIVE])]);
        let workspace = Workspace::new(&pins(), &seen);
        let done = workspace.run();
        assert!(!done.status.success(), "{done:?}");
        let stderr = dx_testing::exit_codes::stderr(&done);
        assert!(stderr.contains("prebuilt-deadnix-1"), "{stderr}");
        assert!(stderr.contains("contents: write"), "{stderr}");
        assert_eq!(workspace.downloads(), 0);
        assert_eq!(workspace.read("user.bazelrc"), "common --color=yes\n");
    }

    #[test]
    fn a_directory_of_the_drafts_job_is_used_without_github() {
        let workspace = Workspace::new(&pins(), &releases(true, true));
        dx_testing::assert_success(&workspace.run());
        write_file(workspace.dir.path(), "calls", "");
        write_file(workspace.dir.path(), "releases", "[]");
        write_file(workspace.dir.path(), "user.bazelrc", "common --color=yes\n");
        dx_testing::assert_success(&workspace.run());
        assert_eq!(workspace.read("calls"), "");
        workspace.assert_rc(&format!("{}/dx-prebuilt-distdir", workspace.temp));
    }

    #[test]
    fn a_windows_path_reaches_bazel_with_forward_slashes() {
        let mut workspace = Workspace::new(&pins(), &releases(true, false));
        r"D:\a\_temp".clone_into(&mut workspace.temp);
        dx_testing::assert_success(&workspace.run());
        assert_eq!(workspace.downloads(), 1);
        workspace.assert_rc("D:/a/_temp/dx-prebuilt-distdir");
    }
}
