#[cfg(test)]
mod tests {
    use dx_test_scratch::{TempDir, tempdir, write_file};
    use dx_testing::CommandExt as _;
    use serde_json::{Value, json};
    use std::fs;
    use std::process::{Command, Output};

    const DISTDIR: &str = "temp/dx-prebuilt-distdir";
    const GH: &str = r#"echo "$*" | tr '\n' ' ' >> calls
echo >> calls
case "$1 $2" in
  "api repos/owner/repo/releases?per_page=100")
    if [ -f limited ]; then
      echo '{"message":"API rate limit exceeded"}'
      echo "gh: API rate limit exceeded (HTTP 403)" >&2
      exit 1
    fi
    while [ "$1" != --jq ]; do shift; done
    jq -c "$2" releases
    ;;
  "api repos/owner/repo/releases/assets/"*)
    [ "$3 $4" = "--header Accept: application/octet-stream" ] || exit 2
    id="${2##*/}"
    if [ -f broken ]; then
      echo "gh: Server Error (HTTP 502)" >&2
      exit 1
    fi
    jq -er --argjson id "$id" '.[].assets[] | select(.id == $id) | "bytes of " + .name' releases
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

        fn fails(&self) -> String {
            let done = self.run();
            assert!(!done.status.success(), "{done:?}");
            assert!(!self.exists(&format!("{DISTDIR}/drafts.txt")));
            assert_eq!(self.read("user.bazelrc"), "common --color=yes\n");
            dx_testing::exit_codes::stderr(&done)
        }

        fn exists(&self, path: &str) -> bool {
            self.dir.path().join(path).exists()
        }

        fn downloaded(&self) -> Vec<String> {
            let mut names: Vec<String> = fs::read_dir(self.dir.path().join(DISTDIR))
                .expect("read the directory")
                .map(|entry| {
                    let name = entry.expect("an entry").file_name();
                    name.to_string_lossy().into_owned()
                })
                .collect();
            names.sort();
            names
        }

        fn downloads(&self) -> usize {
            self.read("calls")
                .lines()
                .filter(|call| call.contains("/releases/assets/"))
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
            "deadnix": {
                "release": "prebuilt-deadnix-1",
                "sha256": {"linux_x86_64": "s", "windows_x86_64": "s"},
            },
            "llvm_runtimes": {
                "key": "k",
                "release": "prebuilt-llvm_runtimes-1",
                "sha256": {
                    "linux_x86_64_gnu.2.28": "s",
                    "windows_x86_64_msvc": "s",
                    "windows_x86_64_msvc_static_crt": "s",
                },
            },
            "maven_resolver": {"release": "prebuilt-maven_resolver-1", "sha256": {"any": "s"}},
        })
    }

    const TOOL: &[&str] = &["dx-deadnix-linux-x86_64", "dx-deadnix-windows-x86_64"];
    const ARCHIVES: &[&str] = &[
        "dx-llvm-runtimes-windows_x86_64_msvc_static_crt.tar.zst",
        "dx-llvm-runtimes-windows_x86_64_msvc.tar.zst",
        "dx-llvm-runtimes-linux_x86_64_gnu.2.28.tar.zst",
    ];
    const JAR: &[&str] = &["dx-maven-resolver-any.jar"];

    fn release(first_id: usize, tag: &str, draft: bool, binaries: &[&str]) -> Value {
        let assets: Vec<Value> = binaries
            .iter()
            .flat_map(|binary| {
                [".SOURCE", ".licenses.tar.gz", ".source.tar.gz", ""]
                    .map(|suffix| format!("{binary}{suffix}"))
            })
            .enumerate()
            .map(|(at, name)| json!({"id": first_id + at, "name": name, "state": "uploaded"}))
            .collect();
        json!({"tag_name": tag, "draft": draft, "body": "a\nb", "assets": assets})
    }

    fn releases(tool_draft: bool, archive_draft: bool) -> Value {
        json!([
            release(
                100,
                "prebuilt-deadnix-0",
                true,
                &["dx-deadnix-linux-x86_64"]
            ),
            release(200, "prebuilt-deadnix-1", tool_draft, TOOL),
            release(300, "prebuilt-llvm_runtimes-1", archive_draft, ARCHIVES),
            release(400, "prebuilt-maven_resolver-1", archive_draft, JAR),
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
            let mut expected = Vec::new();
            for (names, draft) in [
                (TOOL, tool_draft),
                (ARCHIVES, archive_draft),
                (JAR, archive_draft),
            ] {
                if draft {
                    expected.extend(names.iter().map(|&name| name.to_owned()));
                }
            }
            for name in &expected {
                assert_eq!(
                    workspace.read(&format!("{DISTDIR}/{name}")),
                    format!("bytes of {name}\n")
                );
            }
            assert_eq!(workspace.downloads(), expected.len());
            expected.push("drafts.txt".to_owned());
            expected.sort();
            assert_eq!(workspace.downloaded(), expected);
            workspace.assert_rc(&format!("{}/dx-prebuilt-distdir", workspace.temp));
        }
    }

    #[test]
    fn a_release_the_token_cannot_see_stops_the_setup() {
        let mut seen = releases(true, true);
        seen.as_array_mut().expect("a list").truncate(1);
        let workspace = Workspace::new(&pins(), &seen);
        let stderr = workspace.fails();
        assert!(stderr.contains("prebuilt-deadnix-1"), "{stderr}");
        assert!(stderr.contains("contents: write"), "{stderr}");
        assert_eq!(workspace.downloads(), 0);
    }

    #[test]
    fn a_draft_that_lacks_a_pinned_binary_stops_the_setup() {
        let mut missing = releases(true, true);
        let binary = missing
            .pointer_mut("/2/assets/7/name")
            .expect("the msvc archive");
        assert_eq!(*binary, ARCHIVES[1]);
        *binary = json!("other");
        let mut unfinished = releases(true, true);
        *unfinished
            .pointer_mut("/2/assets/7/state")
            .expect("the state of the msvc archive") = json!("starter");
        for listed in [missing, unfinished] {
            let workspace = Workspace::new(&pins(), &listed);
            let stderr = workspace.fails();
            assert!(stderr.contains("prebuilt-llvm_runtimes-1"), "{stderr}");
            assert!(stderr.contains("windows_x86_64_msvc asset"), "{stderr}");
            assert_eq!(workspace.downloads(), 0);
        }
    }

    #[test]
    fn a_failing_list_reports_the_answer_of_github() {
        let workspace = Workspace::new(&pins(), &releases(true, true));
        write_file(workspace.dir.path(), "limited", "");
        let stderr = workspace.fails();
        assert_eq!(stderr, "gh: API rate limit exceeded (HTTP 403)\n");
    }

    #[test]
    fn a_failing_download_names_the_asset_and_the_answer_of_github() {
        let workspace = Workspace::new(&pins(), &releases(true, true));
        write_file(workspace.dir.path(), "broken", "");
        let stderr = workspace.fails();
        assert!(stderr.contains("HTTP 502"), "{stderr}");
        assert!(stderr.contains(TOOL[0]), "{stderr}");
        assert_eq!(workspace.downloads(), 1);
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
        assert_eq!(workspace.downloads(), TOOL.len());
        workspace.assert_rc("D:/a/_temp/dx-prebuilt-distdir");
    }
}
