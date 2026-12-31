#[cfg(test)]
mod tests {
    use dx_test_scratch::TempDir;
    use dx_testing::CommandExt as _;
    use std::ffi::OsStr;
    use std::path::Path;
    use std::process::Output;

    const RECORD: &str = "for word in \"${0##*/}\" \"$@\"; do printf '%s ' \"$word\"; done >> \"$DX_CALLS\"\necho >> \"$DX_CALLS\"\n";
    const BUNDLE: &str = "dx-sha256sums.txt.sigstore.json";
    const SOURCE_BUNDLE: &str = "rules_dx-1.2.3.tar.gz.intoto.jsonl";

    struct Harness {
        scratch: TempDir,
    }

    impl Harness {
        fn new(name: &str) -> Self {
            let harness = Self {
                scratch: dx_test_scratch::tempdir(name),
            };
            dx_testing::shim_script(
                &harness.work().join("bin/jq"),
                &dx_testing::env_file("DX_JQ"),
                "-b",
            );
            harness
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
            self.run_path(dx_testing::env_file(script), env)
        }

        fn run_path(&self, script: impl AsRef<OsStr>, env: &[(&str, &str)]) -> Output {
            self.run_args(script, &[], env)
        }

        fn run_args(
            &self,
            script: impl AsRef<OsStr>,
            args: &[&str],
            env: &[(&str, &str)],
        ) -> Output {
            let work = self.work();
            let script = script.as_ref();
            dx_testing::script_command(&work.join("bin"))
                .arg(script)
                .args(args)
                .current_dir(work)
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
                .unwrap_or_else(|error| panic!("run {}: {error}", script.display()))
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

    fn versions([pins, module, dx, adopted]: [&str; 4]) -> Output {
        Harness::new("versions")
            .file(
                "cli/prebuilt/pins.bzl",
                &format!("DX_VERSION = \"{pins}\"\n"),
            )
            .file(
                "MODULE.bazel",
                &format!("module(\n    name = \"rules_dx\",\n    version = \"{module}\",\n)\n\nbazel_dep(\n    version = \"9\",\n)\n"),
            )
            .file(
                "cli/adopt/src/version.rs",
                &format!(
                    "pub const DX_VERSION: &str = \"{dx}\";\npub const MODULE_VERSION: &str = \"{adopted}\";\n"
                ),
            )
            .run("DX_CHECK_VERSIONS_SH", &[])
    }

    #[test]
    fn every_committed_version_equals_the_tag() {
        dx_testing::assert_success(&versions(["1.2.3"; 4]));
        for (stale, name) in [
            "cli/prebuilt/pins.bzl DX_VERSION",
            "MODULE.bazel module version",
            "cli/adopt/src/version.rs DX_VERSION",
            "cli/adopt/src/version.rs MODULE_VERSION",
        ]
        .into_iter()
        .enumerate()
        {
            let committed =
                std::array::from_fn(|file| if file == stale { "1.2.2" } else { "1.2.3" });
            assert_refused(
                &versions(committed),
                &format!("{name} says 1.2.2 but the tag is v1.2.3"),
            );
        }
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
                "'info execution_root') echo \"$PWD\" ;;\ncquery*:release_assets) echo assets.txt ;;",
            )
            .file(
                "assets.txt",
                &dx_testing::read(&dx_testing::env_file("DX_RELEASE_ASSETS")),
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
    fn a_complete_release_lists_every_asset_once() {
        let listing = dx_testing::read(&dx_testing::env_file("DX_RELEASE_ASSETS"));
        let entries: Vec<[&str; 3]> = listing
            .lines()
            .map(|line| {
                let words: Vec<&str> = line.split(' ').collect();
                [words[1], words[2], words[3]]
            })
            .collect();
        let (dx, others): (Vec<&[&str; 3]>, Vec<_>) =
            entries.iter().partition(|entry| entry[0] == "dx");
        let platforms: Vec<&str> = dx.iter().map(|entry| entry[1]).collect();
        let mut harness = release(&platforms);
        for [_, platform, asset] in dx {
            if platform.starts_with("windows_") {
                harness = with_archive(harness, &format!("{asset}.zip"));
                harness = with_archive(harness, &format!("{asset}-pdb.zip"));
            } else {
                harness = with_archive(harness, &format!("{asset}.tar.gz"));
            }
        }
        for [kind, _, asset] in others {
            let text = if *kind == "shim" {
                RELEASED_DX_SHA256
            } else {
                asset
            };
            harness = harness.file(&format!("out/{asset}"), text);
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
        for [kind, _, asset] in &entries {
            assert_eq!(
                listed.iter().filter(|file| *file == asset).count(),
                1,
                "{asset} in the checksum manifests"
            );
            assert_eq!(
                uploaded.lines().filter(|file| file == asset).count(),
                usize::from(*kind != "dx"),
                "{asset} in files.list"
            );
        }
        let registry = dx_testing::read(&dx_testing::env_file("DX_VERSION_REGISTRY"));
        for asset in registry.lines().filter_map(|line| line.split(' ').nth(2)) {
            assert!(listed.contains(&asset), "{asset} in the checksum manifests");
        }
    }

    #[test]
    fn a_release_asks_for_no_file_of_an_excluded_platform() {
        let mut harness = release(&["linux_x86_64"]);
        for line in dx_testing::read(&dx_testing::env_file("DX_RELEASE_ASSETS")).lines() {
            let words: Vec<&str> = line.split(' ').collect();
            let (kind, platform, asset) = (words[1], words[2], words[3]);
            if platform != "linux_x86_64" && platform != "any" {
                continue;
            }
            harness = match kind {
                "dx" => with_archive(harness, &format!("{asset}.tar.gz")),
                "shim" => harness.file(&format!("out/{asset}"), RELEASED_DX_SHA256),
                _ => harness.file(&format!("out/{asset}"), asset),
            };
        }

        dx_testing::assert_success(&collect(&harness, "abc"));
    }

    #[test]
    fn a_released_shim_must_hold_the_hash_of_its_dx() {
        let run = |shim: &str| {
            let mut harness = release(&["linux_x86_64"]).file("out/dx-shim-linux-x86_64", shim);
            for name in [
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
            "want a non-empty out/dx-buf-diff-linux-x86_64",
        );
        for other in ["\0", &RELEASED_DX_SHA256.replace('0', "1")] {
            assert_refused(
                &run(other),
                "out/dx-shim-linux-x86_64 does not hold the sha256 of out/dx-linux-x86_64",
            );
        }
    }

    const MANIFESTS: [&str; 5] = [
        "dx-sha256sums.txt",
        "dx-gazelle-sha256sums.txt",
        "dx-jar-sha256sums.txt",
        "dx-haskell-sha256sums.txt",
        "dx-tool-sha256sums.txt",
    ];

    fn hash_line(harness: &Harness, path: &str) -> String {
        let hash = dx_testing::must(dx_testing::sha256_file(&harness.work().join(path)), path);
        let name = path.rsplit('/').next().unwrap_or(path);
        format!("{hash}  {name}\n")
    }

    fn released(dir: &str) -> Harness {
        let mut harness = Harness::new("released");
        for name in [
            "rules_dx-1.2.3.tar.gz",
            "rules_dx-1.2.3.docs.tar.gz",
            "source.json",
            "files.list",
        ] {
            harness = harness.file(&format!("{dir}/{name}"), name);
        }
        let source_sum = hash_line(&harness, &format!("{dir}/rules_dx-1.2.3.tar.gz"));
        harness = harness
            .file(&format!("{dir}/rules_dx-1.2.3.tar.gz.sha256"), &source_sum)
            .file(&format!("{dir}/dx-prebuilt-sha256sums.txt"), "");
        for manifest in MANIFESTS {
            let asset = format!("{dir}/of-{manifest}");
            harness = harness.file(&asset, manifest);
            let line = hash_line(&harness, &asset);
            harness = harness.file(&format!("{dir}/{manifest}"), &line);
        }
        harness
    }

    #[test]
    fn only_a_complete_build_with_its_checksums_is_released() {
        dx_testing::assert_success(&released("out").run("DX_CHECK_INPUTS_SH", &[]));
        for (path, reason) in [
            (
                "out/of-dx-tool-sha256sums.txt",
                "of-dx-tool-sha256sums.txt: FAILED",
            ),
            (
                "out/rules_dx-1.2.3.tar.gz",
                "want a non-empty out/rules_dx-1.2.3.tar.gz",
            ),
            ("out/source.json", "want a non-empty out/source.json"),
        ] {
            let harness = released("out").file(path, "");
            assert_refused(&harness.run("DX_CHECK_INPUTS_SH", &[]), reason);
        }
        let without_prebuilts = released("out");
        std::fs::remove_file(
            without_prebuilts
                .work()
                .join("out/dx-prebuilt-sha256sums.txt"),
        )
        .expect("remove the manifest");
        assert_refused(
            &without_prebuilts.run("DX_CHECK_INPUTS_SH", &[]),
            "want out/dx-prebuilt-sha256sums.txt",
        );
    }

    #[test]
    fn a_published_file_that_differs_from_its_checksum_fails_the_release() {
        let downloaded = || {
            released("verify").with("gh", "").with(
                "tar",
                "*) printf '#!/bin/sh\\n' > verify/dx; chmod +x verify/dx ;;",
            )
        };
        let complete = downloaded();
        dx_testing::assert_success(&complete.run("DX_CHECK_PUBLISHED_SH", &[]));
        assert_eq!(
            complete.calls("gh release download v1.2.3 --repo"),
            ["gh release download v1.2.3 --repo owner/repo_prebuilts --pattern dx-* --dir verify"]
        );
        for changed in ["rules_dx-1.2.3.tar.gz", "of-dx-gazelle-sha256sums.txt"] {
            let harness = downloaded().file(&format!("verify/{changed}"), "changed");
            assert_refused(
                &harness.run("DX_CHECK_PUBLISHED_SH", &[]),
                &format!("{changed}: FAILED"),
            );
        }
    }

    #[test]
    fn a_published_dx_is_checked_out_of_its_archive() {
        let downloaded = |listed: &str| {
            let harness = released("verify")
                .with("gh", "")
                .with(
                    "tar",
                    &format!("*-xzOf*) echo {RELEASED_DX} ;;\n*) printf '#!/bin/sh\\n' > verify/dx; chmod +x verify/dx ;;"),
                )
                .with("unzip", &format!("*) echo {RELEASED_DX} ;;"));
            let sums = harness.read("verify/dx-sha256sums.txt");
            harness
                .file("verify/dx-linux-x86_64.tar.gz", "archive")
                .file("verify/dx-windows-x86_64.zip", "archive")
                .file(
                    "verify/dx-sha256sums.txt",
                    &format!(
                        "{sums}{listed}  dx-linux-x86_64\n{RELEASED_DX_SHA256}  dx-windows-x86_64\n"
                    ),
                )
                .run("DX_CHECK_PUBLISHED_SH", &[])
        };
        dx_testing::assert_success(&downloaded(RELEASED_DX_SHA256));
        assert_refused(&downloaded(&"0".repeat(64)), "dx-linux-x86_64: FAILED");
    }

    #[test]
    fn every_manifest_and_every_file_it_lists_is_attested() {
        let harness = released("out").file(
            "out/dx-prebuilt-sha256sums.txt",
            &format!("{}  of-prebuilt\n", "ab".repeat(32)),
        );
        dx_testing::assert_success(&harness.run("DX_ATTESTATION_SUBJECTS_SH", &[]));
        let mut subjects: Vec<String> = harness
            .read("subjects.txt")
            .lines()
            .map(|line| format!("{line}\n"))
            .collect();
        let mut wanted = Vec::new();
        for manifest in MANIFESTS.into_iter().chain(["dx-prebuilt-sha256sums.txt"]) {
            wanted.push(harness.read(&format!("out/{manifest}")));
            wanted.push(hash_line(&harness, &format!("out/{manifest}")));
        }
        subjects.sort();
        wanted.sort();
        assert_eq!(subjects, wanted);
    }

    #[test]
    fn each_bundle_is_kept_under_the_name_of_the_file_it_signs() {
        let harness = Harness::new("bundles")
            .file("sums", "sums")
            .file("source", "source")
            .file("docs", "docs")
            .file("out/keep", "");
        dx_testing::assert_success(&harness.run(
            "DX_KEEP_BUNDLES_SH",
            &[
                ("BUNDLE_PATH", "sums"),
                ("SOURCE_BUNDLE_PATH", "source"),
                ("DOCS_BUNDLE_PATH", "docs"),
            ],
        ));
        for (bundle, signs) in [
            (BUNDLE, "sums"),
            (SOURCE_BUNDLE, "source"),
            ("rules_dx-1.2.3.docs.tar.gz.intoto.jsonl", "docs"),
        ] {
            assert_eq!(harness.read(&format!("out/{bundle}")), signs, "{bundle}");
        }
    }

    const IDENTITY: &str = "--repo owner/repo --cert-identity https://github.com/owner/repo/.github/workflows/release.yml@refs/tags/v1.2.3 --cert-oidc-issuer https://token.actions.githubusercontent.com --source-ref refs/tags/v1.2.3 --deny-self-hosted-runners";

    #[test]
    fn every_archive_is_verified_against_the_release_workflow_of_its_tag() {
        let verify = |refused: &str| {
            let harness = Harness::new("attested")
                .with("jq", "*) printf '%s\\n' linux_arm64 windows_x86_64 ;;")
                .with("gh", &format!("*{refused}*) echo refused; exit 1 ;;"));
            let done = harness.run("DX_VERIFY_BUNDLE_SH", &[("PLATFORMS", "[]")]);
            (harness, done)
        };
        let (harness, done) = verify("none");
        dx_testing::assert_success(&done);
        let wanted: Vec<String> = MANIFESTS
            .into_iter()
            .chain([
                "dx-prebuilt-sha256sums.txt",
                "dx-linux-arm64.tar.gz",
                "dx-linux-arm64.tar.gz.spdx.json",
                "dx-windows-x86_64.zip",
                "dx-windows-x86_64.zip.spdx.json",
                "dx-windows-x86_64-pdb.zip",
                "dx-windows-x86_64-pdb.zip.spdx.json",
            ])
            .map(|file| {
                format!("gh attestation verify out/{file} --bundle out/{BUNDLE} {IDENTITY}")
            })
            .collect();
        assert_eq!(harness.calls("gh"), wanted);
        assert_refused(&verify("out/dx-linux-arm64.tar.gz").1, "refused");
    }

    #[test]
    fn a_consumer_verifies_its_archive_and_the_source_before_running_them() {
        let verify = |refused: &str| {
            let harness = Harness::new("consumer-verify")
                .with("gh", &format!("*{refused}*) echo refused; exit 1 ;;"))
                .file("consumer/keep", "");
            let done = harness.run(
                "DX_CONSUMER_VERIFY_SH",
                &[("ARCHIVE", "dx-linux-arm64.tar.gz"), ("TAG", "v1.2.3")],
            );
            (harness, done)
        };
        let (harness, done) = verify("none");
        dx_testing::assert_success(&done);
        assert_eq!(
            harness.calls("gh"),
            [
                format!("gh attestation verify dx-linux-arm64.tar.gz --bundle {BUNDLE} {IDENTITY}"),
                format!(
                    "gh attestation verify rules_dx-1.2.3.tar.gz --bundle {SOURCE_BUNDLE} {IDENTITY}"
                ),
            ]
        );
        for file in [
            "verify?dx-linux-arm64.tar.gz",
            "verify?rules_dx-1.2.3.tar.gz",
        ] {
            assert_refused(&verify(file).1, "refused");
        }
    }

    #[test]
    fn the_source_archive_ships_the_released_pins_and_the_assets_without_their_proofs() {
        const PINS: &str = "cli/prebuilt/pins.bzl";
        const SHIPPED: [&str; 4] = [
            "dx-linux-x86_64",
            "dx-linux-x86_64.sha256",
            "dx-mbake-linux-x86_64.tar.gz",
            "dx-sha256sums.txt",
        ];
        const LEFT_OUT: [&str; 7] = [
            BUNDLE,
            "dx-linux-x86_64.tar.gz",
            "dx-linux-x86_64.tar.gz.sha256",
            "dx-linux-x86_64.tar.gz.spdx.json",
            "dx-windows-arm64.zip",
            "dx-windows-arm64.zip.sha256",
            "dx-windows-arm64-pdb.zip",
        ];
        let mut harness = Harness::new("source")
            .with("bazel", "*fill_pins_bin*) echo filled > pins.bzl ;;")
            .file(PINS, "committed")
            .file("source/keep", "")
            .file(
                "out/files.list",
                &format!("{}\n", [&SHIPPED[..], &LEFT_OUT].concat().join("\n")),
            );
        for name in SHIPPED.into_iter().chain(LEFT_OUT) {
            harness = harness.file(&format!("out/{name}"), name);
        }
        let work = harness.work().display().to_string();
        let source = format!("{work}/source");
        dx_testing::assert_success(&harness.run(
            "DX_SOURCE_ARCHIVE_SH",
            &[
                ("PLATFORMS", r#"["linux_x86_64"]"#),
                ("SOURCE_DIR", &source),
            ],
        ));
        let mut shipped: Vec<String> = dx_testing::must(std::fs::read_dir(&source), &source)
            .map(|entry| {
                dx_testing::must(entry, &source)
                    .file_name()
                    .to_string_lossy()
                    .into_owned()
            })
            .collect();
        shipped.sort();
        let mut wanted = [&SHIPPED[..], &["files.list", "keep"]].concat();
        wanted.sort_unstable();
        assert_eq!(shipped, wanted);
        assert_eq!(harness.read(PINS), "committed");
        let manifests = MANIFESTS
            .map(|manifest| format!(" --manifest {work}/out/{manifest}"))
            .concat();
        assert_eq!(
            harness.calls("bazel"),
            [
                format!(
                    "bazel run //tools/ci/fill_pins:fill_pins_bin -- v1.2.3{manifests} --pins {work}/pins.bzl --repo owner/repo --platforms [\"linux_x86_64\"]"
                ),
                format!(
                    "bazel run //deploy/private/release:source_archive -- v1.2.3 abc {source} --pins {work}/pins.bzl"
                ),
            ]
        );
    }

    fn plan(assets: &str, git_ref: &str) -> (Harness, Output) {
        let harness =
            Harness::new("plan").with("gh", &format!("*--json*) printf '%s\\n' {assets} ;;"));
        let done = harness.run("DX_PLAN_ATTESTATION_SH", &[("GITHUB_REF", git_ref)]);
        (harness, done)
    }

    #[test]
    fn an_attested_release_reuses_its_bundles() {
        let (harness, done) = plan(SOURCE_BUNDLE, "refs/heads/main");
        dx_testing::assert_success(&done);
        assert_eq!(harness.read("output"), "attest=false\n");
        assert_eq!(
            harness.calls("gh release download"),
            [
                format!(
                    "gh release download v1.2.3 --repo owner/repo_prebuilts --pattern {BUNDLE} --dir out"
                ),
                format!("gh release download v1.2.3 --pattern {SOURCE_BUNDLE} --dir out"),
            ]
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

    fn unviewable(error: &str) -> Output {
        Harness::new("unviewable")
            .with("gh", &format!("*) echo '{error}' >&2; exit 1 ;;"))
            .run(
                "DX_PLAN_ATTESTATION_SH",
                &[("GITHUB_REF", "refs/tags/v1.2.3")],
            )
    }

    #[test]
    fn only_a_release_that_is_not_there_asks_for_a_draft() {
        let undrafted = unviewable("release not found");
        assert_refused(&undrafted, "No release for v1.2.3");
        let limited = unviewable("HTTP 403: API rate limit exceeded");
        assert_refused(&limited, "HTTP 403: API rate limit exceeded");
        let log = dx_testing::exit_codes::stderr(&limited);
        assert!(!log.contains("No release"), "{log}");
    }

    #[test]
    fn the_binaries_and_the_ruleset_files_are_listed_apart_and_only_a_dry_run_has_no_bundles() {
        const DOCS_BUNDLE: &str = "rules_dx-1.2.3.docs.tar.gz.intoto.jsonl";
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
        let out = format!("{}/out/", harness.work().display());
        let listed = |from: &Harness, list: &str| -> Vec<String> {
            from.read(list)
                .lines()
                .map(|path| path.strip_prefix(&out).unwrap_or(path).to_owned())
                .collect()
        };

        dx_testing::assert_success(&harness.run("DX_LIST_ASSETS_SH", &[("DRY_RUN", "true")]));
        assert_eq!(listed(&harness, "binaries.txt"), ["dx-a"]);
        assert_eq!(
            listed(&harness, "paths.txt"),
            [
                "rules_dx-1.2.3.tar.gz",
                "rules_dx-1.2.3.tar.gz.sha256",
                "rules_dx-1.2.3.docs.tar.gz",
                "source.json",
            ]
        );
        assert_refused(
            &harness.run("DX_LIST_ASSETS_SH", &[("DRY_RUN", "false")]),
            &format!("want a non-empty out/{BUNDLE}"),
        );
        for bundle in [BUNDLE, SOURCE_BUNDLE, DOCS_BUNDLE] {
            harness = harness.file(&format!("out/{bundle}"), "x");
        }
        dx_testing::assert_success(&harness.run("DX_LIST_ASSETS_SH", &[("DRY_RUN", "false")]));
        assert_eq!(listed(&harness, "binaries.txt"), ["dx-a", BUNDLE]);
        assert_eq!(
            listed(&harness, "paths.txt"),
            [
                "rules_dx-1.2.3.tar.gz",
                "rules_dx-1.2.3.tar.gz.sha256",
                SOURCE_BUNDLE,
                "rules_dx-1.2.3.docs.tar.gz",
                DOCS_BUNDLE,
                "source.json",
            ]
        );
    }

    #[test]
    fn only_a_draft_release_gets_new_binaries_in_the_prebuilts_repository() {
        const PREBUILTS: &str = "--repo owner/repo_prebuilts";
        let create = format!(
            "gh release create v1.2.3 --draft --latest=false --title rules_dx v1.2.3 --notes Prebuilt binaries of https://github.com/owner/repo/releases/tag/v1.2.3 /out/dx-a /out/dx-b {PREBUILTS}"
        );
        let publish = format!("gh release edit v1.2.3 --draft=false --latest=false {PREBUILTS}");
        let delete = format!("gh release delete v1.2.3 --yes {PREBUILTS}");
        let delete_with_tag = format!("gh release delete v1.2.3 --yes --cleanup-tag {PREBUILTS}");
        let absent = "echo 'release not found' >&2; exit 1";
        for (ruleset_draft, prebuilts, wanted) in [
            (true, absent, vec![&create, &publish]),
            (false, absent, vec![&create, &publish]),
            (true, "echo true", vec![&delete, &create, &publish]),
            (
                true,
                "echo false",
                vec![&delete_with_tag, &create, &publish],
            ),
            (false, "echo false", vec![]),
        ] {
            let harness = Harness::new("binaries")
                .with(
                    "gh",
                    &format!(
                        "*'{PREBUILTS}') [ \"$GH_TOKEN\" = prebuilts ] || exit 9\ncase \"$2\" in view) {prebuilts} ;; esac ;;\n'release view '*) echo {ruleset_draft} ;;"
                    ),
                )
                .file("binaries.txt", "/out/dx-a\n/out/dx-b\n");
            let done = harness.run(
                "DX_PUBLISH_BINARIES_SH",
                &[("GH_TOKEN", "ruleset"), ("PREBUILTS_TOKEN", "prebuilts")],
            );
            dx_testing::assert_success(&done);
            let changes: Vec<String> = harness
                .calls("gh release")
                .into_iter()
                .filter(|call| !call.starts_with("gh release view "))
                .collect();
            assert_eq!(
                changes.iter().collect::<Vec<_>>(),
                wanted,
                "ruleset draft {ruleset_draft}, prebuilts {prebuilts}"
            );
        }
    }

    #[test]
    fn a_prebuilts_release_that_could_not_be_read_is_not_taken_for_absent() {
        let harness = Harness::new("binaries-unread")
            .with(
                "gh",
                "*'_prebuilts') echo 'HTTP 403: API rate limit exceeded' >&2; exit 1 ;;\n*) echo true ;;",
            )
            .file("binaries.txt", "/out/dx-a\n");
        let done = harness.run(
            "DX_PUBLISH_BINARIES_SH",
            &[("PREBUILTS_TOKEN", "prebuilts")],
        );
        assert_refused(&done, "HTTP 403: API rate limit exceeded");
        assert_eq!(harness.calls("gh release create"), Vec::<String>::new());
    }

    #[test]
    fn a_failed_upload_still_writes_the_ledger() {
        let harness = Harness::new("upload")
            .with(
                "bazel",
                "*) echo \"ledger dry_run=$RELEASE_DRY_RUN approve=$RELEASE_APPROVE\"; exit 4 ;;",
            )
            .file("paths.txt", "/out/a\n/out/b\n");
        let done = harness.run("DX_UPLOAD_ASSETS_SH", &[]);
        assert_eq!(done.status.code(), Some(4i32));
        assert_eq!(
            harness.read("summary"),
            "```json\nledger dry_run=0 approve=1\n```\n"
        );
        assert_eq!(
            harness.calls("bazel"),
            ["bazel run //deploy/private/release:release_driver -- v1.2.3 abc /out/a /out/b"]
        );
    }

    fn published(gh_takes_tampered: bool, cosign_takes_tampered: bool) -> Output {
        let harness = Harness::new("published")
            .with(
                "bazel",
                "'cquery '*) echo cosign ;;\n'info '*) echo \"$PWD/bin\" ;;",
            )
            .with("gh", verifier(gh_takes_tampered))
            .with("cosign", verifier(cosign_takes_tampered))
            .file("verify/dx-linux-x86_64.tar.gz", "archive")
            .file("verify/rules_dx-1.2.3.tar.gz", "source");
        harness.run("DX_VERIFY_PUBLISHED_SH", &[])
    }

    fn verifier(takes_tampered: bool) -> &'static str {
        if takes_tampered {
            ""
        } else {
            "*' tampered/'*) exit 1 ;;"
        }
    }

    #[test]
    fn an_accepted_tampered_asset_fails_the_release() {
        dx_testing::assert_success(&published(false, false));
        assert_refused(
            &published(true, false),
            "gh accepted tampered/dx-linux-x86_64.tar.gz",
        );
        assert_refused(
            &published(false, true),
            "cosign accepted tampered/dx-linux-x86_64.tar.gz",
        );
    }

    fn resolve_registry(curl: &str) -> (Harness, Output) {
        let harness = Harness::new("resolve")
            .with("gh", "*) echo '{}' >source.json ;;")
            .with("jq", "-r*) ;;\n*) echo '{}' ;;")
            .with("tar", "*) echo 9.0.0 ;;")
            .with("curl", curl);
        let done = harness.run(
            "DX_CONSUMER_RESOLVE_SH",
            &[
                ("ARCHIVE", "dx-linux-arm64.tar.gz"),
                ("KEY", "linux_arm64"),
                ("TAG", "v1.2.3"),
            ],
        );
        (harness, done)
    }

    #[test]
    fn only_a_404_from_the_central_registry_means_unpublished() {
        for (status, local) in [("200", false), ("404", true)] {
            let (harness, done) = resolve_registry(&format!("*) printf {status} ;;"));
            dx_testing::assert_success(&done);
            assert_eq!(
                harness.read("env").starts_with("REGISTRY=file://"),
                local,
                "{status}"
            );
        }
        for (curl, code) in [
            ("*) printf 503 ;;", 1i32),
            ("*) echo 'answered nothing' >&2; exit 6 ;;", 6),
        ] {
            let (harness, done) = resolve_registry(curl);
            dx_testing::assert_exit_code(&done, code);
            let log = dx_testing::exit_codes::stderr(&done);
            assert!(log.contains("answered"), "{log}");
            assert!(!harness.work().join("env").exists(), "{curl}");
        }
    }

    fn released_labels(bazel: &str) -> (Harness, Output) {
        let steps = ci_workflow::steps(".github/workflows/reusable-release.yml", "release")
            .expect("the release job has steps");
        let script = steps
            .iter()
            .find(|step| step["name"] == "Publish")
            .and_then(|step| step["run"].as_str())
            .expect("the release job publishes");
        let harness = Harness::new("release-summary")
            .with("bazel", bazel)
            .file("publish.sh", script);
        let path = harness.work().join("publish.sh").display().to_string();
        let done = harness.run_path(
            &path,
            &[
                ("DX_LABELS", "//a:pypi //b:npm"),
                ("GITHUB_REF_NAME", "v1.2.3"),
                (
                    "GITHUB_WORKFLOW_REF",
                    "o/r/.github/workflows/release.yml@refs/tags/v1.2.3",
                ),
                ("RULES_DX_REPO", "rules_dx"),
            ],
        );
        (harness, done)
    }

    #[test]
    fn a_failed_deployment_may_have_been_partly_published() {
        for (bazel, code, published, failed) in [
            ("*//a:pypi) exit 1 ;;", 1i32, "", Some("//a:pypi")),
            (
                "*//b:npm) exit 1 ;;",
                1,
                "Published:\n- //a:pypi\n",
                Some("//b:npm"),
            ),
            ("", 0, "Published:\n- //a:pypi\n- //b:npm\n", None),
        ] {
            let (harness, done) = released_labels(bazel);
            dx_testing::assert_exit_code(&done, code);
            let summary = harness.read("summary");
            match failed {
                Some(label) => assert!(
                    summary.contains(&format!("{label} failed and may be partly published")),
                    "{summary}"
                ),
                None => assert!(!summary.contains("partly published"), "{summary}"),
            }
            assert_eq!(
                summary.contains("Published:"),
                !published.is_empty(),
                "{summary}"
            );
            assert!(summary.contains(published), "{summary}");
            assert!(!summary.contains("Nothing was published."), "{summary}");
        }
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
                    ("PLATFORMS", "[]"),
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
            assert_eq!(
                harness.calls("bazel run //cli/cli:github_draft"),
                [format!(
                    "bazel run //cli/cli:github_draft -- {}",
                    harness.work().join("publish-dry-run/draft").display()
                )],
                "a draft staged in the checkout would leave it dirty"
            );
        }
    }

    fn quickstart(platform: &str, dx: &str) -> (Harness, Output) {
        let harness = Harness::new("quickstart")
            .with(
                "gh",
                "'release download v1.2.3 '*) printf '#!/bin/sh\\nexec dx-stub \"$@\"\\n' >\"$9\" ;;",
            )
            .with("dx-stub", dx);
        let done = harness.run(
            "DX_CONSUMER_QUICKSTART_SH",
            &[("PLATFORM", platform), ("TAG", "v1.2.3")],
        );
        (harness, done)
    }

    #[test]
    fn the_quickstart_runs_the_released_shim_and_stops_at_a_failure() {
        for (platform, shim, init) in [
            (
                "linux_arm64",
                "dx-shim-linux-arm64 ",
                "dx-stub init --apply",
            ),
            (
                "windows_x86_64",
                "dx-shim-windows-x86_64.exe ",
                "dx-stub init --apply --accept-license visual-studio-build-tools",
            ),
        ] {
            let (harness, done) = quickstart(platform, "");
            dx_testing::assert_success(&done);
            assert!(harness.calls("gh release download")[0].contains(shim));
            assert_eq!(
                harness.calls("dx-stub"),
                [
                    init,
                    "dx-stub generate --apply",
                    "dx-stub build //...",
                    "dx-stub test //..."
                ],
            );
        }
        let (harness, done) = quickstart("linux_x86_64", "'build //...') exit 1 ;;");
        dx_testing::assert_exit_code(&done, 1i32);
        assert_eq!(harness.calls("dx-stub test"), Vec::<String>::new());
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

    fn platforms(name: &str) -> Harness {
        Harness::new(name)
            .file(
                "platforms/platforms.json",
                r#"{"platforms":{"linux_x86_64":{"host":true},"wasm32":{},"macos_arm64":{"host":true},"macos_x86_64":{"host":true,"unreleased":"off"},"windows_x86_64":{"host":true}}}"#,
            )
            .file("bin/keep", "")
    }

    #[test]
    fn the_release_platforms_are_the_hosts_less_the_excluded_ones() {
        for (excluded, output) in [
            (
                "",
                "platforms=[\"linux_x86_64\",\"macos_arm64\",\"windows_x86_64\"]\nglob={linux_x86_64,macos_arm64,windows_x86_64}\n",
            ),
            (
                " macos_arm64 ",
                "platforms=[\"linux_x86_64\",\"windows_x86_64\"]\nglob={linux_x86_64,windows_x86_64}\n",
            ),
            (
                "macos_x86_64",
                "platforms=[\"linux_x86_64\",\"macos_arm64\",\"windows_x86_64\"]\nglob={linux_x86_64,macos_arm64,windows_x86_64}\n",
            ),
            (
                "macos_arm64,windows_x86_64",
                "platforms=[\"linux_x86_64\"]\nglob=linux_x86_64\n",
            ),
        ] {
            let harness = platforms("platforms");
            dx_testing::assert_success(&harness.run(
                "DX_RELEASE_PLATFORMS_SH",
                &[("EXCLUDE_PLATFORMS", excluded)],
            ));
            assert_eq!(harness.read("output"), output, "{excluded:?}");
        }
        for (excluded, reason) in [
            (
                "macos",
                "exclude_platforms names no release platform: macos",
            ),
            (
                "wasm32",
                "exclude_platforms names no release platform: wasm32",
            ),
            (
                "linux_x86_64,macos_arm64,windows_x86_64",
                "no platform is left to release",
            ),
        ] {
            assert_refused(
                &platforms("platforms").run(
                    "DX_RELEASE_PLATFORMS_SH",
                    &[("EXCLUDE_PLATFORMS", excluded)],
                ),
                reason,
            );
        }
    }

    #[test]
    fn a_published_release_lists_the_platforms_it_ships_a_dx_archive_for() {
        let published = |sums: &str| {
            let harness = platforms("published").with(
                "gh",
                &format!(
                    "*) mkdir -p \"$RUNNER_TEMP/published\"; printf '{sums}' > \"$RUNNER_TEMP/published/dx-sha256sums.txt\" ;;"
                ),
            );
            let done = harness.run("DX_RELEASE_PLATFORMS_SH", &[("PUBLISHED_TAG", "v1.2.3")]);
            (harness, done)
        };
        let (harness, done) = published(
            "0  dx-linux-x86_64.tar.gz\\n0  dx-windows-x86_64.zip\\n0  dx-shim-macos-arm64\\n",
        );
        dx_testing::assert_success(&done);
        assert_eq!(
            harness.read("output"),
            "platforms=[\"linux_x86_64\",\"windows_x86_64\"]\nglob={linux_x86_64,windows_x86_64}\n"
        );
        assert_refused(&published("").1, "no platform is left to release");
    }

    #[test]
    fn the_release_matrix_keeps_only_the_cells_of_the_release_platforms() {
        let harness = platforms("matrix").file(
            "matrix.json",
            r#"{"cells":[{"name":"dx-linux-x86_64"},{"name":"dx-macos-arm64"}]}"#,
        );
        let done = harness.run_args(
            dx_testing::env_file("DX_RELEASE_CELLS_OF_SH"),
            &["matrix.json"],
            &[("PLATFORMS", r#"["linux_x86_64"]"#)],
        );
        dx_testing::assert_success(&done);
        assert_eq!(
            dx_testing::exit_codes::stdout(&done),
            "{\n  \"cells\": [\n    {\n      \"name\": \"dx-linux-x86_64\"\n    }\n  ]\n}\n"
        );
    }

    #[test]
    fn each_platform_names_its_release_cell() {
        for (platform, names) in [
            (
                "macos_arm64",
                "CELL=dx-macos-arm64\nARCHIVE=dx-macos-arm64.tar.gz\nKEY=macos_aarch64\n",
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
