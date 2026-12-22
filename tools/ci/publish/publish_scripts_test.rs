#[cfg(test)]
mod tests {
    use dx_test_scratch::TempDir;
    use dx_testing::CommandExt as _;
    use std::path::Path;
    use std::process::{Command, Output};

    const RECORD: &str = "for word in \"${0##*/}\" \"$@\"; do printf '%s ' \"$word\"; done >> \"$DX_CALLS\"\necho >> \"$DX_CALLS\"\n";
    const BUNDLE: &str = "dx-sha256sums.txt.sigstore.json";
    const SOURCE_BUNDLE: &str = "rules_dx-1.2.3.tar.gz.intoto.jsonl";
    const PUSH_PINS: &str = "git push origin HEAD:refs/heads/release/pins-v1.2.3";

    struct Harness {
        scratch: TempDir,
    }

    impl Harness {
        fn new(name: &str) -> Self {
            Self {
                scratch: dx_test_scratch::tempdir(name),
            }
        }

        fn with(self, tool: &str, answers: &str) -> Self {
            dx_testing::shell_script(
                &self.work().join("bin").join(tool),
                &format!("{RECORD}case \"$*\" in\n{answers}\nesac\n"),
            );
            self
        }

        fn file(self, path: &str, text: &str) -> Self {
            dx_test_scratch::write_file(self.work(), path, text);
            self
        }

        fn work(&self) -> &Path {
            self.scratch.path()
        }

        fn run(&self, script: &str, env: &[(&str, &str)]) -> Output {
            let work = self.work();
            Command::new("bash")
                .arg(dx_testing::env_file(script))
                .current_dir(work)
                .env_clear()
                .env(
                    "PATH",
                    format!("{}:/usr/bin:/bin", work.join("bin").display()),
                )
                .env("CANDIDATE_COMMIT", "abc")
                .env("DX_CALLS", work.join("calls"))
                .env("GITHUB_ENV", work.join("env"))
                .env("GITHUB_OUTPUT", work.join("output"))
                .env("GITHUB_REPOSITORY", "owner/repo")
                .env("GITHUB_STEP_SUMMARY", work.join("summary"))
                .env("GITHUB_WORKSPACE", work)
                .env("RELEASE_TAG", "v1.2.3")
                .env("RUNNER_TEMP", work)
                .envs(env.iter().copied())
                .run_output()
                .unwrap_or_else(|error| panic!("run {script}: {error}"))
        }

        fn read(&self, path: &str) -> String {
            dx_testing::read(&self.work().join(path))
        }

        fn calls(&self, start: &str) -> Vec<String> {
            self.read("calls")
                .lines()
                .map(str::trim_end)
                .filter(|call| call.starts_with(start))
                .map(str::to_owned)
                .collect()
        }
    }

    #[track_caller]
    fn assert_refused(done: &Output, reason: &str) {
        let log = format!(
            "{}{}",
            dx_testing::exit_codes::stdout(done),
            dx_testing::exit_codes::stderr(done)
        );
        assert_eq!(done.status.code(), Some(1i32), "{log}");
        assert!(log.contains(reason), "{log}");
    }

    fn versions(adopted: &str) -> Output {
        Harness::new("versions")
            .file("cli/prebuilt/pins.bzl", "DX_VERSION = \"1.2.3\"\n")
            .file(
                "MODULE.bazel",
                "module(\n    name = \"rules_dx\",\n    version = \"1.2.3\",\n)\n\nbazel_dep(\n    version = \"9\",\n)\n",
            )
            .file(
                "cli/adopt/src/version.rs",
                &format!(
                    "pub const DX_VERSION: &str = \"1.2.3\";\npub const MODULE_VERSION: &str = \"{adopted}\";\n"
                ),
            )
            .run("DX_CHECK_VERSIONS_SH", &[])
    }

    #[test]
    fn every_committed_version_equals_the_tag() {
        dx_testing::assert_success(&versions("1.2.3"));
        assert_refused(
            &versions("1.2.2"),
            "cli/adopt/src/version.rs MODULE_VERSION says 1.2.2 but the tag is v1.2.3",
        );
    }

    const RELEASED_DX: &str = "dx";
    const RELEASED_DX_SHA256: &str =
        "4aefa7ecdcdf90ce93a0bd2d69088f05fde22796806d2e224ca2fb84e3d7eda6";

    fn release(platforms: &[&str]) -> Harness {
        Harness::new("checksums")
            .with("jq", &format!("*) printf '%s\\n' {} ;;", platforms.join(" ")))
            .with("tar", &format!("*) echo {RELEASED_DX} ;;"))
            .with("unzip", &format!("*) echo {RELEASED_DX} ;;"))
            .with(
                "bazel",
                "'info execution_root') echo \"$PWD\" ;;\ncquery*:python_bundle_assets) echo bundles.txt ;;",
            )
            .file(
                "bundles.txt",
                &dx_testing::read(&dx_testing::env_file("DX_PYTHON_BUNDLE_ASSETS")),
            )
    }

    fn collect(harness: &Harness, sha: &str) -> Output {
        harness.run(
            "DX_COLLECT_CHECKSUMS_SH",
            &[
                ("CELLS_SHA", sha),
                ("CELLS_VERSION", "1.2.3"),
                ("PLATFORMS", "[]"),
            ],
        )
    }

    fn starter_pin(bazel: &str) -> (Harness, Output) {
        let harness = Harness::new("starter-pin")
            .with("bazel", bazel)
            .with("git", "")
            .file(
                "cli/adopt/src/scaffold/workflow.rs",
                "pub const CONSUMER_WORKFLOW_PIN: &str = \"0123abcd\";\n",
            );
        let done = harness.run("DX_CHECK_STARTER_PIN_SH", &[]);
        (harness, done)
    }

    #[test]
    fn the_starter_pin_is_fetched_then_checked() {
        let (harness, done) = starter_pin("");
        dx_testing::assert_success(&done);
        assert_eq!(
            harness.calls(""),
            [
                "git fetch --depth=1 origin 0123abcd",
                "bazel run //deploy/private/release:bump_version -- --check",
            ]
        );
        let (_, refused) = starter_pin("*) echo pin differs; exit 1 ;;");
        assert_refused(&refused, "pin differs");
    }

    #[test]
    fn a_missing_release_file_stops_the_checksums() {
        let harness = release(&["linux_x86_64"]).file("out/dx-linux-x86_64.tar.gz", "");
        assert_refused(&collect(&harness, "other"), "want abc, got other");
        assert_refused(
            &collect(&harness, "abc"),
            "want a non-empty out/dx-linux-x86_64.tar.gz",
        );
    }

    fn with_archive(harness: Harness, archive: &str) -> Harness {
        let archived = harness
            .file(&format!("out/{archive}"), archive)
            .file(&format!("out/{archive}.spdx.json"), "{}");
        let hash = dx_testing::must(
            dx_testing::sha256_file(&archived.work().join("out").join(archive)),
            archive,
        );
        archived.file(
            &format!("out/{archive}.sha256"),
            &format!("{hash}  {archive}\n"),
        )
    }

    #[test]
    fn a_complete_release_lists_every_registry_asset_once() {
        let registry = dx_testing::read(&dx_testing::env_file("DX_VERSION_REGISTRY"));
        let entries: Vec<[&str; 3]> = registry
            .lines()
            .map(|line| {
                dx_testing::must(line.split(' ').collect::<Vec<_>>().try_into(), "registry")
            })
            .collect();
        let (dx, others): (Vec<&[&str; 3]>, Vec<_>) =
            entries.iter().partition(|entry| entry[0] == "dx");
        let platforms: Vec<&str> = dx.iter().map(|entry| entry[1]).collect();
        let mut harness = release(&platforms);
        for [_, platform, asset] in dx {
            let cell = platform.replacen('_', "-", 1);
            if platform.starts_with("windows_") {
                harness = with_archive(harness, &format!("{asset}.zip"));
                harness = with_archive(harness, &format!("{asset}-pdb.zip"));
                harness = harness.file(&format!("out/dx-shim-{cell}.exe"), RELEASED_DX_SHA256);
            } else {
                harness = with_archive(harness, &format!("{asset}.tar.gz"));
                harness = harness.file(&format!("out/dx-shim-{cell}"), RELEASED_DX_SHA256);
            }
        }
        for asset in others.iter().map(|entry| entry[2]).chain([
            "dx-haskell-gmp-LICENSE",
            "dx-haskell-gmp-ghc-source.tar.xz",
            "dx-haskell-gmp-source.patch",
            "dx-haskell-gmp-source.tar.xz",
            "dx-ldoc-main-LICENSE",
        ]) {
            harness = harness.file(&format!("out/{asset}"), asset);
        }

        dx_testing::assert_success(&collect(&harness, "abc"));

        let manifests: String = ["", "gazelle-", "jar-", "haskell-", "tool-"]
            .map(|kind| harness.read(&format!("out/dx-{kind}sha256sums.txt")))
            .concat();
        let listed: Vec<&str> = manifests
            .lines()
            .filter_map(|line| line.split_once("  "))
            .map(|(_, file)| file)
            .collect();
        let uploaded = harness.read("out/files.list");
        for [_, _, asset] in &entries {
            assert_eq!(
                listed.iter().filter(|file| *file == asset).count(),
                1,
                "{asset} in the checksum manifests"
            );
            assert!(
                uploaded.lines().any(|file| file == *asset),
                "{asset} in files.list"
            );
        }
    }

    #[test]
    fn a_released_shim_must_hold_the_hash_of_its_dx() {
        let run = |shim: &str| {
            let mut harness = release(&["linux_x86_64"]).file("out/dx-shim-linux-x86_64", shim);
            for name in [
                "dx-gazelle-linux-x86_64",
                "dx-linux-x86_64.tar.gz",
                "dx-linux-x86_64.tar.gz.sha256",
                "dx-linux-x86_64.tar.gz.spdx.json",
            ] {
                harness = harness.file(&format!("out/{name}"), "x");
            }
            collect(&harness, "abc")
        };
        assert_refused(
            &run(&format!("\0{RELEASED_DX_SHA256}\0")),
            "want a non-empty out/dx-launcher-linux-x86_64",
        );
        for other in ["\0", &RELEASED_DX_SHA256.replace('0', "1")] {
            assert_refused(
                &run(other),
                "out/dx-shim-linux-x86_64 does not hold the sha256 of out/dx-linux-x86_64",
            );
        }
    }

    fn plan(assets: &str, git_ref: &str) -> (Harness, Output) {
        let harness =
            Harness::new("plan").with("gh", &format!("*--json*) printf '%s\\n' {assets} ;;"));
        let done = harness.run("DX_PLAN_ATTESTATION_SH", &[("GITHUB_REF", git_ref)]);
        (harness, done)
    }

    #[test]
    fn an_attested_release_reuses_its_bundles() {
        let (harness, done) = plan(&format!("{BUNDLE} {SOURCE_BUNDLE}"), "refs/heads/main");
        dx_testing::assert_success(&done);
        assert_eq!(harness.read("output"), "attest=false\n");
        assert_eq!(
            harness.calls("gh release download"),
            [BUNDLE, SOURCE_BUNDLE]
                .map(|file| format!("gh release download v1.2.3 --pattern {file} --dir out"))
        );
    }

    #[test]
    fn a_new_release_is_signed_only_from_its_tag() {
        let (harness, done) = plan("other", "refs/tags/v1.2.3");
        dx_testing::assert_success(&done);
        assert_eq!(harness.read("output"), "attest=true\n");
        let (_, refused) = plan("other", "refs/heads/main");
        assert_refused(&refused, "Refusing to sign from refs/heads/main");
    }

    #[test]
    fn a_dry_run_lists_every_asset_but_the_bundles() {
        let mut harness =
            Harness::new("assets").file("out/files.list", &format!("dx-a\n{BUNDLE}\n"));
        for name in [
            "dx-a",
            "source.json",
            "rules_dx-1.2.3.tar.gz",
            "rules_dx-1.2.3.tar.gz.sha256",
            "rules_dx-1.2.3.docs.tar.gz",
        ] {
            harness = harness.file(&format!("out/{name}"), "x");
        }
        dx_testing::assert_success(&harness.run("DX_LIST_ASSETS_SH", &[("DRY_RUN", "true")]));
        let paths = harness.read("paths.txt");
        let out = format!("{}/out/", harness.work().display());
        assert_eq!(
            paths
                .lines()
                .map(|path| path.strip_prefix(&out))
                .collect::<Vec<_>>(),
            [
                Some("dx-a"),
                Some("rules_dx-1.2.3.tar.gz"),
                Some("rules_dx-1.2.3.tar.gz.sha256"),
                Some("rules_dx-1.2.3.docs.tar.gz"),
                Some("source.json"),
            ]
        );
        assert_refused(
            &harness.run("DX_LIST_ASSETS_SH", &[("DRY_RUN", "false")]),
            &format!("want a non-empty out/{BUNDLE}"),
        );
    }

    #[test]
    fn a_failed_upload_still_writes_the_ledger() {
        let harness = Harness::new("upload")
            .with("bazel", "*) echo ledger; exit 4 ;;")
            .file("paths.txt", "/out/a\n/out/b\n");
        let done = harness.run("DX_UPLOAD_ASSETS_SH", &[]);
        assert_eq!(done.status.code(), Some(4i32));
        assert_eq!(harness.read("summary"), "```json\nledger\n```\n");
        assert_eq!(
            harness.calls("bazel"),
            ["bazel run //deploy/private/release:release_driver -- v1.2.3 abc /out/a /out/b"]
        );
    }

    fn published(accepts: &str) -> Output {
        let harness = Harness::new("published")
            .with("bazel", "")
            .file("verify/dx-linux-x86_64.tar.gz", "archive")
            .file("verify/rules_dx-1.2.3.tar.gz", "source");
        dx_testing::shell_script(
            &harness.work().join("verify/dx"),
            &format!("case \"$3\" in\n  {accepts}) exit 0 ;;\n  *) exit 1 ;;\nesac\n"),
        );
        harness.run("DX_VERIFY_PUBLISHED_SH", &[])
    }

    #[test]
    fn an_accepted_tampered_asset_fails_the_release() {
        dx_testing::assert_success(&published("verify/*"));
        assert_refused(&published("*"), "accepted tampered/dx-linux-x86_64.tar.gz");
    }

    fn pins(version: &str, app: &str) -> (Harness, String) {
        let harness = Harness::new("pins")
            .with("bazel", "")
            .with("git", "'diff --quiet '* | 'ls-remote '*) exit 1 ;;")
            .with("gh", "")
            .file(
                "cli/prebuilt/pins.bzl",
                &format!("DX_VERSION = \"{version}\"\n"),
            );
        let done = harness.run(
            "DX_PIN_MAIN_SH",
            &[("DEFAULT_BRANCH", "main"), ("HAS_APP", app)],
        );
        dx_testing::assert_success(&done);
        (harness, dx_testing::exit_codes::stdout(&done))
    }

    #[test]
    fn main_is_pinned_to_the_release_it_is_at() {
        let (harness, _) = pins("1.2.3", "true");
        assert_eq!(harness.calls("git push"), [PUSH_PINS]);
        assert_eq!(harness.calls("gh pr create").len(), 1);
        let (without_app, log) = pins("1.2.3", "false");
        assert_eq!(without_app.calls("git push"), [PUSH_PINS]);
        assert_eq!(without_app.calls("gh pr create"), Vec::<String>::new());
        assert!(log.contains("Open it with: gh pr create"), "{log}");
    }

    #[test]
    fn a_main_that_moved_on_keeps_its_pins() {
        let (harness, log) = pins("1.3.0", "true");
        assert!(log.contains("main is at 1.3.0, not 1.2.3"), "{log}");
        assert!(!harness.work().join("calls").exists());
    }

    #[test]
    fn a_failed_dry_run_step_fails_the_job_after_the_report() {
        for (bad, code, failed) in [
            ("none", 0i32, "`none`"),
            ("*:signing_demo", 1i32, "`signing_demo`"),
            ("*:publish_dry_run_check*", 5i32, "`none`"),
        ] {
            let harness = Harness::new("dry-run")
                .with("jq", "")
                .with(
                    "bazel",
                    &format!("{bad}) exit 5 ;;\ncquery*) echo built ;;\n*deadbeef) exit 1 ;;"),
                )
                .file("built", "");
            let done = harness.run(
                "DX_DRY_RUN_SH",
                &[
                    ("CELLS_SHA", ""),
                    ("CELLS_VERSION", ""),
                    ("WORKFLOW_REF", ""),
                ],
            );
            assert_eq!(done.status.code(), Some(code), "{bad}");
            assert!(
                harness
                    .read("summary")
                    .contains(&format!("- failed steps: {failed}\n")),
                "{bad}"
            );
        }
    }

    const DOWNLOADED_DRIVER: &str = "x/dx_prebuilt/linux_aarch64/gopackagesdriver";

    fn consumer(golint: &str, driver: &str, answer: &str) -> (Harness, Output) {
        let harness = Harness::new("consumer")
            .with(
                "bazel",
                &format!(
                    "*' -- --version') echo dx 1.2.3 ;;\n'info execution_root' | 'info workspace') echo \"$PWD\" ;;\n*:tool_modfmt) echo modfmt ;;\n*:dx) echo x/dx_prebuilt/linux_aarch64/dx ;;\n*:topiary_tool) echo x/dx_prebuilt/linux_aarch64/topiary ;;\n*:progenitor_tool) echo x/dx_prebuilt/linux_aarch64/progenitor ;;\n*:tool_golint) echo {golint} ;;\n*:gopackagesdriver) echo {driver} ;;\n*:kcov_or_none) echo x/dx_prebuilt/linux_aarch64/kcov ;;\n*:to_lcov_or_none) echo x/dx_prebuilt/linux_aarch64/runtime ;;"
                ),
            )
            .file("consumer/MODULE.bazel", "");
        dx_testing::shell_script(&harness.work().join("consumer/modfmt"), "");
        dx_testing::shell_script(
            &harness.work().join("consumer").join(DOWNLOADED_DRIVER),
            &format!(
                "read -r request\ncase \"$request $BUILD_WORKSPACE_DIRECTORY $*\" in\n\"{{}} $PWD file=$PWD/greet.go\") {answer} ;;\nesac\n"
            ),
        );
        let done = harness.run(
            "DX_CONSUMER_RUN_SH",
            &[
                ("CELL", "dx-linux-arm64"),
                ("KEY", "linux_aarch64"),
                ("REGISTRY", "bcr"),
                ("TAG", "v1.2.3"),
            ],
        );
        (harness, done)
    }

    #[test]
    fn a_consumer_must_run_the_published_downloads() {
        const GOLINT: &str = "x/dx_prebuilt/linux_aarch64/dx_golint";
        const PACKAGES: &str =
            r#"echo '{"Packages":[{"PkgPath":"example.com/greet"},{"PkgPath":"fmt"}]}'"#;
        let (harness, done) = consumer(GOLINT, DOWNLOADED_DRIVER, PACKAGES);
        dx_testing::assert_success(&done);
        let summary = harness.read("summary");
        for (name, file) in [
            ("dx", "dx"),
            ("topiary", "topiary"),
            ("progenitor", "progenitor"),
            ("dx_golint", "dx_golint"),
            ("gopackagesdriver", "gopackagesdriver"),
            ("kcov", "kcov"),
            ("to_lcov", "runtime"),
        ] {
            assert!(
                summary.contains(&format!("- {name}: x/dx_prebuilt/linux_aarch64/{file}\n")),
                "{name}: {summary}"
            );
        }
        for (golint, driver, answer, reason) in [
            (
                "bazel-out/bin/dx_golint",
                DOWNLOADED_DRIVER,
                PACKAGES,
                "@rules_dx//config:tool_golint is not the dx_prebuilt/linux_aarch64/dx_golint download",
            ),
            (
                GOLINT,
                "bazel-out/bin/gopackagesdriver",
                PACKAGES,
                "@rules_dx//go/private/ide:gopackagesdriver is not the dx_prebuilt/linux_aarch64/gopackagesdriver download",
            ),
            (
                GOLINT,
                DOWNLOADED_DRIVER,
                "echo 'error: unable to load JSON files' >&2",
                "does not list example.com/greet",
            ),
            (
                GOLINT,
                DOWNLOADED_DRIVER,
                r#"echo '{"Packages":[]}'"#,
                "does not list example.com/greet",
            ),
            (
                GOLINT,
                DOWNLOADED_DRIVER,
                r#"echo '{"Packages":[{"PkgPath":"example.com/greet"}]}'"#,
                "does not list fmt",
            ),
            (
                GOLINT,
                DOWNLOADED_DRIVER,
                "echo 'the driver crashed' >&2; exit 1",
                "the driver crashed",
            ),
        ] {
            assert_refused(&consumer(golint, driver, answer).1, reason);
        }
    }

    #[test]
    fn each_platform_names_its_release_cell() {
        for (platform, names) in [
            (
                "macos_x86_64",
                "CELL=dx-macos-x86_64\nARCHIVE=dx-macos-x86_64.tar.gz\nKEY=macos_x86_64\n",
            ),
            (
                "windows_arm64",
                "CELL=dx-windows-arm64\nARCHIVE=dx-windows-arm64.zip\nKEY=windows_aarch64\n",
            ),
        ] {
            let harness = Harness::new("names");
            dx_testing::assert_success(
                &harness.run("DX_CONSUMER_NAMES_SH", &[("PLATFORM", platform)]),
            );
            assert_eq!(harness.read("env"), names);
        }
    }
}
