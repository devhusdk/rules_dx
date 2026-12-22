#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::{Path, PathBuf};

    use dx_release_tools::candidate::{
        Candidate, CandidateError, GitError, PINS_PATH, build_source_archive, ls_remote_output,
        read_git_state, source_archive_error, stage_local_registry, write_release_source,
    };
    use dx_release_tools::{
        BcrError, RELEASE_REMOTE, TagError, bcr_candidate_error, bcr_integrity_of_digest,
        release_remote_error, release_run,
    };

    const VERSION: &str = "1.2.3-rc1";
    const TAG: &str = "v1.2.3-rc1";
    const TOOL_SH: &str = "#!/bin/sh\necho tool\n";

    const MODULE: &str = r#"module(
    name = "rules_dx",
    version = "1.2.3-rc1",
    compatibility_level = 1,
)

bazel_dep(name = "rules_cc", version = "0.1.1")
single_version_override(
    module_name = "rules_cc",
    patch_strip = 1,
    patches = ["//patches:x.patch"],
)

ext = use_extension("//lib:defs.bzl", "ext")
"#;

    const UNSHIPPED: [&str; 14] = [
        ".bcr/BUILD.bazel",
        ".dx/BUILD.bazel",
        ".github/workflows/ci.yml",
        "docs/guide.md",
        "examples/demo/BUILD.bazel",
        "MODULE.bazel.lock",
        "core/quality/testdata/BUILD.bazel",
        "core/quality/testdata/case.txt",
        "lib/load_test/BUILD.bazel",
        "lib/tests/BUILD.bazel",
        "lib/tests/cases/case.txt",
        "tools/docs/dart/flutter_fixture/BUILD.bazel",
        "tools/docs/fixture/BUILD",
        "tools/prebuilt/BUILD.bazel",
    ];

    const CONSUMER_MODULE: &str = "module(name = \"e2e_consumer\")\n\
bazel_dep(name = \"rules_dx\", dev_dependency = True)\n\
include(\"//third_party/rules_dx:rules_dx.MODULE.bazel\")\n\
local_path_override(\n    module_name = \"rules_dx\",\n    path = \"../..\",\n)\n";

    const COMMITTED_CONFIG: &str = "-Wcommitted\n";

    const FILLED_PINS: &[u8] = b"SHA256 = {\"dx\": \"abc\"}\n";

    const PACKAGE_TESTDATA: &str = "lib/testdata/case/BUILD.in";

    const TEST_CRATE_MANIFEST: &str = "lib/tests/Cargo.toml";

    const DEFS_PATH: &str = "lib/defs.bzl";

    const HEAD_FILE: &str = "head";

    const FILLED_DEFS: &[u8] = b"def hello():\n    return \"filled\"\n";

    struct Fixture {
        canonical: PathBuf,
        dir: dx_test_scratch::TempDir,
        foreign: PathBuf,
        head: String,
        repo: PathBuf,
    }

    fn build_base(root: &Path) {
        let repo = root.join("repo");
        fs::create_dir_all(&repo).expect("repo");
        dx_test_git::init_main(&repo, &repo);
        dx_testing::write(&repo.join("MODULE.bazel"), MODULE);
        dx_testing::write(
            &repo.join("patches/BUILD.bazel"),
            "exports_files([\"x.patch\"])\n",
        );
        dx_testing::write(
            &repo.join("patches/x.patch"),
            "--- a/x\n+++ b/x\n@@ -1 +1 @@\n-a\n+b\n",
        );
        dx_testing::write(&repo.join(".gitattributes"), "*.cmd text eol=crlf\n");
        dx_testing::write(&repo.join("a.cmd"), "@echo off\nrem candidate\n");
        dx_testing::write(&repo.join("b=c.txt"), "equals\n");
        dx_testing::write(&repo.join("tool.sh"), TOOL_SH);
        dx_os_sys_core::fs::set_executable(&repo.join("tool.sh")).expect("chmod");
        dx_testing::write(
            &repo.join("lib/BUILD.bazel"),
            "exports_files([\"defs.bzl\"], visibility = [\"//visibility:public\"])\n",
        );
        dx_testing::write(
            &repo.join("lib/defs.bzl"),
            "def hello():\n    return \"hello\"\n",
        );
        dx_testing::write(&repo.join(PACKAGE_TESTDATA), "lib globs this\n");
        dx_testing::write(&repo.join(TEST_CRATE_MANIFEST), "[package]\n");
        for unshipped in UNSHIPPED {
            dx_testing::write(&repo.join(unshipped), "consumers never load this\n");
        }
        dx_testing::write(&repo.join(PINS_PATH), "SHA256 = {\"dx\": \"\"}\n");
        drop(dx_test_git::git_ok(&repo, &repo, &["add", "-A"]));
        drop(dx_test_git::git_ok(
            &repo,
            &repo,
            &["update-index", "--chmod=+x", "tool.sh"],
        ));
        drop(dx_test_git::git_ok(
            &repo,
            &repo,
            &["commit", "-q", "-m", "candidate"],
        ));
        let head = dx_test_git::git_ok(&repo, &repo, &["rev-parse", "HEAD"]);
        dx_testing::write(&root.join(HEAD_FILE), &head);
        for remote in [root.join("canonical.git"), root.join("foreign.git")] {
            dx_test_git::init_bare(&remote, root);
        }
    }

    fn base() -> &'static Path {
        dx_testing::cached_tree("dx-candidate-base", build_base)
    }

    fn good_archive() -> PathBuf {
        let base = base();
        dx_testing::cached_tree("dx-candidate-good", |root| {
            let head = dx_testing::read(&base.join(HEAD_FILE));
            let _unused10 = build_source_archive(
                &base.join("repo"),
                &Candidate::new(VERSION, &head).expect("candidate"),
                &root.join("good.tar.gz"),
                &[],
            )
            .expect("good archive");
        })
        .join("good.tar.gz")
    }

    impl Fixture {
        fn advance(&self) -> String {
            dx_testing::write(&self.repo.join("later.txt"), "later\n");
            drop(dx_test_git::git_ok(
                &self.repo,
                &self.repo,
                &["add", "later.txt"],
            ));
            drop(dx_test_git::git_ok(
                &self.repo,
                &self.repo,
                &["commit", "-q", "-m", "later"],
            ));
            dx_test_git::git_ok(&self.repo, &self.repo, &["rev-parse", "HEAD"])
        }

        fn archive(&self, name: &str) -> PathBuf {
            let path = self.path(name);
            let _unused9 =
                build_source_archive(&self.repo, &self.candidate(), &path, &[]).expect("archive");
            path
        }

        fn candidate(&self) -> Candidate {
            Candidate::new(VERSION, &self.head).expect("candidate")
        }

        fn ls_remote(&self, remote: &Path) -> Result<String, GitError> {
            ls_remote_output(
                Some(&self.repo),
                remote.to_str().expect("utf8"),
                &self.candidate(),
            )
        }

        fn new() -> Self {
            let dir = dx_test_scratch::tempdir("dx-candidate-");
            dx_testing::copy_tree(base(), dir.path());
            let repo = dir.path().join("repo");
            let head = dx_testing::read(&dir.path().join(HEAD_FILE));
            Self {
                canonical: dir.path().join("canonical.git"),
                foreign: dir.path().join("foreign.git"),
                dir,
                head,
                repo,
            }
        }

        fn path(&self, name: &str) -> PathBuf {
            self.dir.path().join(name)
        }

        fn push_tag(&self, remote: &Path) {
            drop(dx_test_git::git_ok(
                &self.repo,
                &self.repo,
                &[
                    "push",
                    "-q",
                    remote.to_str().expect("utf8"),
                    &format!("refs/tags/{TAG}"),
                ],
            ));
        }

        fn refs(&self) -> [String; 2] {
            [&self.canonical, &self.foreign]
                .map(|remote| dx_test_git::git_ok(remote, self.dir.path(), &["for-each-ref"]))
        }
    }

    fn members(archive: &Path) -> Vec<(String, Vec<u8>, u32)> {
        dx_deploy_tools::archive_listing(archive)
            .expect("listing")
            .into_iter()
            .map(|(name, mode, _)| {
                let data = dx_deploy_tools::archive_read_member(archive, &name).expect("member");
                (name, data, mode)
            })
            .collect()
    }

    fn repack(members: &[(String, Vec<u8>, u32)], dst: &Path) {
        let refs: Vec<(&str, &[u8], u32)> = members
            .iter()
            .map(|(name, data, mode)| (name.as_str(), data.as_slice(), *mode))
            .collect();
        dx_deploy_tools::archive_tree(&refs, dst).expect("repack");
    }

    fn failed_detail(ledger: Result<String, TagError>) -> Result<String, String> {
        let text = ledger.map_err(|error| error.to_string())?;
        if !text.contains("\"state\": \"failed\"") {
            return Ok(text);
        }
        let value: serde_json::Value =
            serde_json::from_str(&text).map_err(|error| error.to_string())?;
        let detail = value["records"][0]["detail"]
            .as_str()
            .ok_or("ledger record has no detail")?;
        Err(detail.to_owned())
    }

    fn live_run(fixture: &Fixture, commit: &str) -> Result<String, String> {
        failed_detail(release_run(TAG, Some(commit), "1", false, || {
            read_git_state(Some(&fixture.repo), TAG)
        }))
    }

    fn commit_consumer(fixture: &mut Fixture, extra: &[(&str, &str)]) {
        let consumer = fixture.repo.join("e2e");
        dx_testing::write(&consumer.join("MODULE.bazel"), CONSUMER_MODULE);
        dx_testing::write(&consumer.join("BUILD.bazel"), "");
        dx_testing::write(&consumer.join("tool.py"), "print(1)\n");
        let configs = fixture.repo.join("core/quality/configs");
        for config in dx_generate::tools_gen::TOOL_CONFIGS {
            if !config.shipped.is_empty() {
                dx_testing::write(&configs.join(config.shipped), COMMITTED_CONFIG);
            }
        }
        for (path, data) in extra {
            dx_testing::write(&consumer.join(path), data);
        }
        drop(dx_test_git::git_ok(
            &fixture.repo,
            &fixture.repo,
            &["add", "-A"],
        ));
        drop(dx_test_git::git_ok(
            &fixture.repo,
            &fixture.repo,
            &["commit", "-q", "-m", "consumer"],
        ));
        fixture.head = dx_test_git::git_ok(&fixture.repo, &fixture.repo, &["rev-parse", "HEAD"])
            .trim()
            .to_owned();
    }

    #[test]
    fn the_consumer_rc_has_the_clippy_flags_of_the_commit() {
        let mut fixture = Fixture::new();
        commit_consumer(&mut fixture, &[("lib.rs", "")]);
        let archive = fixture.archive("flags.tar.gz");
        let rc = dx_deploy_tools::archive_read_member(
            &archive,
            &format!("rules_dx-{VERSION}/e2e/.dx/bazelrc"),
        )
        .expect("rc");
        let rc = String::from_utf8(rc).expect("utf8");
        let flags: Vec<&str> = rc
            .lines()
            .filter_map(|line| line.strip_prefix("common --@rules_dx//config:clippy_flag="))
            .collect();
        assert_eq!(flags, ["-Wcommitted", "-Dwarnings"]);
    }

    #[test]
    fn archive_ships_the_consumer_with_the_files_dx_generates() {
        let mut fixture = Fixture::new();
        commit_consumer(&mut fixture, &[]);
        let archive = fixture.archive("consumer.tar.gz");
        let listing = dx_deploy_tools::archive_listing(&archive).expect("listing");
        let names: Vec<&str> = listing.iter().map(|entry| entry.0.as_str()).collect();
        let member = |path: &str| format!("rules_dx-{VERSION}/e2e/{path}");
        for path in [
            "MODULE.bazel",
            ".dx/BUILD.bazel",
            ".dx/bazelrc",
            "third_party/rules_dx/BUILD.bazel",
            "third_party/rules_dx/rules_dx.MODULE.bazel",
        ] {
            assert!(
                names.contains(&member(path).as_str()),
                "{path} missing: {names:?}"
            );
        }
        let local = member(".dx/local/");
        assert!(
            !names.iter().any(|name| name.starts_with(&local)),
            "local state shipped: {names:?}"
        );
        let include = dx_deploy_tools::archive_read_member(
            &archive,
            &member("third_party/rules_dx/rules_dx.MODULE.bazel"),
        )
        .expect("include");
        let include = String::from_utf8(include).expect("utf8");
        let patch = include
            .split('"')
            .find_map(|part| part.strip_prefix("//third_party/rules_dx:"))
            .expect("the include names a patch");
        assert!(
            names.contains(&member(&format!("third_party/rules_dx/{patch}")).as_str()),
            "{patch} missing"
        );
        source_archive_error(&archive, &fixture.repo, &fixture.candidate(), &[]).expect("verifies");
    }

    #[test]
    fn a_committed_consumer_dx_file_is_refused() {
        for path in [".dx/bazelrc", "third_party/rules_dx/rules_dx.MODULE.bazel"] {
            let mut fixture = Fixture::new();
            commit_consumer(&mut fixture, &[(path, "0.0.2\n")]);
            let error = build_source_archive(
                &fixture.repo,
                &fixture.candidate(),
                &fixture.path("stale.tar.gz"),
                &[],
            )
            .expect_err(path);
            assert!(
                matches!(&error, CandidateError::CommittedGenerated { path: got } if *got == format!("e2e/{path}")),
                "{error}"
            );
        }
    }

    #[test]
    fn archive_builds_identical_bytes_and_digest() {
        let fixture = Fixture::new();
        let candidate = fixture.candidate();
        let first = fixture.path("first.tar.gz");
        let second = fixture.path("second.tar.gz");
        let one = build_source_archive(&fixture.repo, &candidate, &first, &[]).expect("first");
        let two = build_source_archive(&fixture.repo, &candidate, &second, &[]).expect("second");
        assert_eq!(one, two);
        assert_eq!(
            fs::read(&first).expect("first"),
            fs::read(&second).expect("second")
        );
        assert_eq!(
            one.digest,
            dx_digest::sha256_file_hex(&first).expect("digest")
        );
        assert_eq!(
            one.integrity,
            bcr_integrity_of_digest(&one.digest).expect("integrity")
        );
        source_archive_error(&first, &fixture.repo, &candidate, &[]).expect("verifies");
    }

    #[test]
    fn archive_members_equal_the_commit_tree() {
        let fixture = Fixture::new();
        fs::remove_file(fixture.repo.join(".gitattributes")).expect("attributes");
        let archive = fixture.archive("tree.tar.gz");
        let tree = dx_test_git::git_ok(
            &fixture.repo,
            &fixture.repo,
            &["ls-tree", "-r", "--name-only", &fixture.head],
        );
        let mut want: Vec<String> = tree
            .lines()
            .filter(|path| !UNSHIPPED.contains(path))
            .map(|path| format!("rules_dx-{VERSION}/{path}"))
            .collect();
        want.sort();
        let listing = dx_deploy_tools::archive_listing(&archive).expect("listing");
        let names: Vec<String> = listing.iter().map(|entry| entry.0.clone()).collect();
        assert_eq!(names, want);
        let mode_of = |name: &str| {
            listing
                .iter()
                .find(|entry| entry.0 == format!("rules_dx-{VERSION}/{name}"))
                .map(|entry| entry.1)
                .expect(name)
        };
        assert_eq!(mode_of("tool.sh"), 0o755);
        assert_eq!(mode_of("MODULE.bazel"), 0o644);
        assert_eq!(mode_of("b=c.txt"), 0o644);
        let cmd =
            dx_deploy_tools::archive_read_member(&archive, &format!("rules_dx-{VERSION}/a.cmd"))
                .expect("cmd");
        assert_eq!(cmd, b"@echo off\r\nrem candidate\r\n");
        let module = dx_deploy_tools::archive_read_member(
            &archive,
            &format!("rules_dx-{VERSION}/MODULE.bazel"),
        )
        .expect("module");
        assert_eq!(module, MODULE.as_bytes());
    }

    #[test]
    fn archive_leaves_out_what_consumers_never_load() {
        let fixture = Fixture::new();
        let archive = fixture.archive("slim.tar.gz");
        let listing = dx_deploy_tools::archive_listing(&archive).expect("listing");
        let names: Vec<&str> = listing.iter().map(|entry| entry.0.as_str()).collect();
        for path in UNSHIPPED {
            let member = format!("rules_dx-{VERSION}/{path}");
            assert!(!names.contains(&member.as_str()), "{member} shipped");
        }
        for path in [DEFS_PATH, PACKAGE_TESTDATA, TEST_CRATE_MANIFEST] {
            let member = format!("rules_dx-{VERSION}/{path}");
            assert!(names.contains(&member.as_str()), "{member} missing");
        }
        let mut swollen = members(&archive);
        swollen.push((
            format!("rules_dx-{VERSION}/examples/demo/BUILD.bazel"),
            b"x".to_vec(),
            0o644,
        ));
        let fat = fixture.path("fat.tar.gz");
        repack(&swollen, &fat);
        let error = source_archive_error(&fat, &fixture.repo, &fixture.candidate(), &[])
            .expect_err("extra member");
        assert_eq!(
            error.to_string(),
            "candidate: archive has extra member rules_dx-1.2.3-rc1/examples/demo/BUILD.bazel"
        );
    }

    #[test]
    fn archive_applies_checkout_attributes_only_where_they_change_bytes() {
        let fixture = Fixture::new();
        dx_testing::write(
            &fixture.repo.join(".gitattributes"),
            "* text=auto eol=lf\n*.cmd text eol=crlf\n*.id ident\n",
        );
        dx_testing::write(&fixture.repo.join("v.id"), "$Id$\n");
        drop(dx_test_git::git_ok(
            &fixture.repo,
            &fixture.repo,
            &["add", "-A"],
        ));
        drop(dx_test_git::git_ok(
            &fixture.repo,
            &fixture.repo,
            &["commit", "-q", "-m", "attrs"],
        ));
        let head = dx_test_git::git_ok(&fixture.repo, &fixture.repo, &["rev-parse", "HEAD"]);
        let candidate = Candidate::new(VERSION, &head).expect("candidate");
        let archive = fixture.path("attrs.tar.gz");
        let _unused14 =
            build_source_archive(&fixture.repo, &candidate, &archive, &[]).expect("archive");
        source_archive_error(&archive, &fixture.repo, &candidate, &[]).expect("verifies");
        let member = |name: &str| {
            dx_deploy_tools::archive_read_member(&archive, &format!("rules_dx-{VERSION}/{name}"))
                .expect(name)
        };
        let blob = dx_test_git::git_ok(&fixture.repo, &fixture.repo, &["rev-parse", "HEAD:v.id"]);
        assert_eq!(
            member("v.id"),
            format!("$Id: {} $\n", blob.trim()).into_bytes()
        );
        assert_eq!(member("a.cmd"), b"@echo off\r\nrem candidate\r\n");
        assert_eq!(member("MODULE.bazel"), MODULE.as_bytes());
    }

    #[test]
    fn archive_reads_attributes_from_the_commit_not_the_checkout() {
        let fixture = Fixture::new();
        dx_testing::write(&fixture.repo.join(".gitattributes"), "*.sh text eol=crlf\n");
        drop(dx_test_git::git_ok(
            &fixture.repo,
            &fixture.repo,
            &["add", ".gitattributes"],
        ));
        let archive = fixture.archive("committed.tar.gz");
        let member = |name: &str| {
            dx_deploy_tools::archive_read_member(&archive, &format!("rules_dx-{VERSION}/{name}"))
                .expect(name)
        };
        assert_eq!(member("a.cmd"), b"@echo off\r\nrem candidate\r\n");
        assert_eq!(member("tool.sh"), TOOL_SH.as_bytes());
        assert_eq!(member(".gitattributes"), b"*.cmd text eol=crlf\n");
    }

    #[test]
    fn archive_swaps_in_only_the_pins_file() {
        let fixture = Fixture::new();
        let candidate = fixture.candidate();
        let plain = good_archive();
        let filled = fixture.path("filled.tar.gz");
        let _unused16 = build_source_archive(
            &fixture.repo,
            &candidate,
            &filled,
            &[(PINS_PATH, FILLED_PINS)],
        )
        .expect("filled");
        let pins_name = format!("rules_dx-{VERSION}/{PINS_PATH}");
        let (plain, filled) = (members(&plain), members(&filled));
        assert_eq!(plain.len(), filled.len());
        for (one, two) in plain.iter().zip(&filled) {
            assert_eq!((&one.0, one.2), (&two.0, two.2));
            if one.0 == pins_name {
                assert_eq!(two.1, FILLED_PINS);
                assert_ne!(one.1, two.1);
            } else {
                assert_eq!(one.1, two.1, "{}", one.0);
            }
        }
    }

    #[test]
    fn archive_check_needs_the_same_pins() {
        let fixture = Fixture::new();
        let candidate = fixture.candidate();
        let filled = fixture.path("filled.tar.gz");
        let _unused17 = build_source_archive(
            &fixture.repo,
            &candidate,
            &filled,
            &[(PINS_PATH, FILLED_PINS)],
        )
        .expect("filled");
        source_archive_error(
            &filled,
            &fixture.repo,
            &candidate,
            &[(PINS_PATH, FILLED_PINS)],
        )
        .expect("same");
        let name = format!("rules_dx-{VERSION}/{PINS_PATH}");
        let differs = Err(format!(
            "candidate: archive member {name} differs from commit {}",
            fixture.head
        ));
        assert_eq!(
            source_archive_error(
                &filled,
                &fixture.repo,
                &candidate,
                &[(PINS_PATH, b"other\n")]
            )
            .map_err(|error| error.to_string()),
            differs
        );
        assert_eq!(
            source_archive_error(&filled, &fixture.repo, &candidate, &[])
                .map_err(|error| error.to_string()),
            differs
        );
        let plain = good_archive();
        assert_eq!(
            source_archive_error(
                &plain,
                &fixture.repo,
                &candidate,
                &[(PINS_PATH, FILLED_PINS)]
            )
            .map_err(|error| error.to_string()),
            differs
        );
    }

    #[test]
    fn archive_check_with_pins_still_rejects_other_changes() {
        let fixture = Fixture::new();
        let candidate = fixture.candidate();
        let filled = fixture.path("filled.tar.gz");
        let _unused18 = build_source_archive(
            &fixture.repo,
            &candidate,
            &filled,
            &[(PINS_PATH, FILLED_PINS)],
        )
        .expect("filled");
        let module = format!("rules_dx-{VERSION}/MODULE.bazel");
        let mut changed = members(&filled);
        for member in &mut changed {
            if member.0 == module {
                member.1.extend_from_slice(b"# extra\n");
            }
        }
        let bad = fixture.path("changed.tar.gz");
        repack(&changed, &bad);
        assert_eq!(
            source_archive_error(&bad, &fixture.repo, &candidate, &[(PINS_PATH, FILLED_PINS)])
                .map_err(|error| error.to_string()),
            Err(format!(
                "candidate: archive member {module} differs from commit {}",
                fixture.head
            ))
        );
    }

    #[test]
    fn pins_need_a_pins_file_in_the_commit() {
        let fixture = Fixture::new();
        drop(dx_test_git::git_ok(
            &fixture.repo,
            &fixture.repo,
            &["rm", "-q", PINS_PATH],
        ));
        drop(dx_test_git::git_ok(
            &fixture.repo,
            &fixture.repo,
            &["commit", "-q", "-m", "no pins"],
        ));
        let head = dx_test_git::git_ok(&fixture.repo, &fixture.repo, &["rev-parse", "HEAD"]);
        let candidate = Candidate::new(VERSION, &head).expect("candidate");
        let dst = fixture.path("none.tar.gz");
        let want = Err(format!("candidate: commit has no {PINS_PATH}"));
        assert_eq!(
            build_source_archive(&fixture.repo, &candidate, &dst, &[(PINS_PATH, FILLED_PINS)])
                .map(|_| ())
                .map_err(|error| error.to_string()),
            want
        );
        let plain = fixture.path("plain.tar.gz");
        let _unused21 =
            build_source_archive(&fixture.repo, &candidate, &plain, &[]).expect("plain");
        assert_eq!(
            source_archive_error(
                &plain,
                &fixture.repo,
                &candidate,
                &[(PINS_PATH, FILLED_PINS)]
            )
            .map_err(|error| error.to_string()),
            want
        );
    }

    #[test]
    fn release_source_with_overrides_verifies_and_carries_them() {
        let fixture = Fixture::new();
        let candidate = fixture.candidate();
        let out = fixture.path("out");
        let overrides: &[(&str, &[u8])] = &[(PINS_PATH, FILLED_PINS), (DEFS_PATH, FILLED_DEFS)];
        let _unused22 =
            write_release_source(&fixture.repo, &candidate, &out, overrides).expect("release");
        let archive = out.join(format!("rules_dx-{VERSION}.tar.gz"));
        source_archive_error(&archive, &fixture.repo, &candidate, overrides).expect("verifies");
        for (path, data) in overrides {
            let member = dx_deploy_tools::archive_read_member(
                &archive,
                &format!("rules_dx-{VERSION}/{path}"),
            )
            .expect(path);
            assert_eq!(&member, data);
        }
        assert_eq!(
            source_archive_error(
                &archive,
                &fixture.repo,
                &candidate,
                &[(PINS_PATH, FILLED_PINS)]
            )
            .map_err(|error| error.to_string()),
            Err(format!(
                "candidate: archive member rules_dx-{VERSION}/{DEFS_PATH} differs from commit {}",
                fixture.head
            ))
        );
    }

    #[test]
    fn archive_rejects_a_dropped_member() {
        let fixture = Fixture::new();
        let before = fixture.refs();
        let archive = good_archive();
        let mut kept = members(&archive);
        let dropped = format!("rules_dx-{VERSION}/patches/x.patch");
        kept.retain(|member| member.0 != dropped);
        let bad = fixture.path("dropped.tar.gz");
        repack(&kept, &bad);
        assert_eq!(
            source_archive_error(&bad, &fixture.repo, &fixture.candidate(), &[])
                .map_err(|error| error.to_string()),
            Err(format!("candidate: archive drops member {dropped}"))
        );
        assert_eq!(fixture.refs(), before);
    }

    #[test]
    fn archive_rejects_a_changed_blob_and_mode() {
        let fixture = Fixture::new();
        let archive = good_archive();
        let module = format!("rules_dx-{VERSION}/MODULE.bazel");
        let mut changed = members(&archive);
        for member in &mut changed {
            if member.0 == module {
                member
                    .1
                    .extend_from_slice(b"bazel_dep(name = \"evil\", version = \"1\")\n");
            }
        }
        let bad = fixture.path("changed.tar.gz");
        repack(&changed, &bad);
        assert_eq!(
            source_archive_error(&bad, &fixture.repo, &fixture.candidate(), &[])
                .map_err(|error| error.to_string()),
            Err(format!(
                "candidate: archive member {module} differs from commit {}",
                fixture.head
            ))
        );
        let tool = format!("rules_dx-{VERSION}/tool.sh");
        let mut moded = members(&archive);
        for member in &mut moded {
            if member.0 == tool {
                member.2 = 0o644;
            }
        }
        repack(&moded, &bad);
        assert_eq!(
            source_archive_error(&bad, &fixture.repo, &fixture.candidate(), &[])
                .map_err(|error| error.to_string()),
            Err(format!(
                "candidate: archive member {tool} has mode 644, want 755"
            ))
        );
        let mut extra = members(&archive);
        extra.push((
            format!("rules_dx-{VERSION}/extra.txt"),
            b"x".to_vec(),
            0o644,
        ));
        repack(&extra, &bad);
        assert_eq!(
            source_archive_error(&bad, &fixture.repo, &fixture.candidate(), &[])
                .map_err(|error| error.to_string()),
            Err(format!(
                "candidate: archive has extra member rules_dx-{VERSION}/extra.txt"
            ))
        );
    }

    #[test]
    fn archive_rejects_a_wrong_strip_prefix() {
        let fixture = Fixture::new();
        let archive = good_archive();
        let renamed: Vec<(String, Vec<u8>, u32)> = members(&archive)
            .into_iter()
            .map(|(name, data, mode)| {
                (
                    name.replacen(&format!("rules_dx-{VERSION}/"), "rules_dx-9.9.9/", 1),
                    data,
                    mode,
                )
            })
            .collect();
        let bad = fixture.path("prefix.tar.gz");
        repack(&renamed, &bad);
        let error = source_archive_error(&bad, &fixture.repo, &fixture.candidate(), &[])
            .expect_err("wrong prefix")
            .to_string();
        assert_eq!(
            error,
            "candidate: archive member rules_dx-9.9.9/.gitattributes is outside strip prefix rules_dx-1.2.3-rc1/"
        );
    }

    #[test]
    fn archive_rejects_a_foreign_sha() {
        let fixture = Fixture::new();
        let other = fixture.path("other");
        fs::create_dir_all(&other).expect("other");
        dx_test_git::init_main(&other, &other);
        dx_testing::write(&other.join("x.txt"), "x\n");
        drop(dx_test_git::git_ok(&other, &other, &["add", "-A"]));
        drop(dx_test_git::git_ok(
            &other,
            &other,
            &["commit", "-q", "-m", "foreign"],
        ));
        let foreign = dx_test_git::git_ok(&other, &other, &["rev-parse", "HEAD"]);
        let candidate = Candidate::new(VERSION, &foreign).expect("candidate");
        let dst = fixture.path("foreign.tar.gz");
        let error = build_source_archive(&fixture.repo, &candidate, &dst, &[])
            .expect_err("foreign sha")
            .to_string();
        assert!(!dst.exists());
        let missing = fixture.path("missing");
        let non_repo_error = build_source_archive(&missing, &fixture.candidate(), &dst, &[])
            .expect_err("non-repo")
            .to_string();
        let verify = |commit: &str| {
            format!(
                "git -c core.autocrlf=false -c core.eol=lf rev-parse --verify --quiet {commit}^{{commit}}"
            )
        };
        assert_eq!(
            [error, non_repo_error],
            [
                format!(
                    "candidate: commit {foreign} is not in {}: {} failed: exit status: 1",
                    fixture.repo.display(),
                    verify(&foreign)
                ),
                format!(
                    "candidate: commit {head} is not in {dir}: cannot run {}: working directory {dir} does not exist",
                    verify(&fixture.head),
                    head = fixture.head,
                    dir = missing.display()
                ),
            ]
        );
    }

    #[test]
    fn archive_rejects_symlinks() {
        let fixture = Fixture::new();
        let target = fixture.path("link-target");
        dx_testing::write(&target, "MODULE.bazel");
        let blob = dx_test_git::git_ok(
            &fixture.repo,
            &fixture.repo,
            &["hash-object", "-w", target.to_str().expect("utf8")],
        );
        drop(dx_test_git::git_ok(
            &fixture.repo,
            &fixture.repo,
            &[
                "update-index",
                "--add",
                "--cacheinfo",
                &format!("120000,{blob},link"),
            ],
        ));
        drop(dx_test_git::git_ok(
            &fixture.repo,
            &fixture.repo,
            &["commit", "-q", "-m", "link"],
        ));
        let head = dx_test_git::git_ok(&fixture.repo, &fixture.repo, &["rev-parse", "HEAD"]);
        let candidate = Candidate::new(VERSION, &head).expect("candidate");
        let error =
            build_source_archive(&fixture.repo, &candidate, &fixture.path("link.tar.gz"), &[])
                .expect_err("symlink")
                .to_string();
        assert_eq!(
            error,
            "candidate: link is a blob with mode 120000; only regular files are archived"
        );
    }

    #[test]
    fn registry_stage_passes_bcr_check_and_keeps_deps() {
        let fixture = Fixture::new();
        let before = fixture.refs();
        let candidate = fixture.candidate();
        let archive = fixture.archive("good.tar.gz");
        let digest = dx_digest::sha256_file_hex(&archive).expect("digest");
        let registry = fixture.path("registry");
        assert_eq!(
            stage_local_registry(&registry, &candidate, &archive).expect("registry"),
            registry
        );
        let version_dir = registry.join("modules/rules_dx").join(VERSION);
        let source = fs::read_to_string(version_dir.join("source.json")).expect("source");
        bcr_candidate_error(&source, "rules_dx", VERSION, &digest).expect("bcr check");
        let module = fs::read_to_string(version_dir.join("MODULE.bazel")).expect("module");
        assert_eq!(module, MODULE);
        let mirrored = registry.join(format!(
            "mirror/github.com/devhusdk/rules_dx/releases/download/{TAG}/rules_dx-{VERSION}.tar.gz"
        ));
        assert_eq!(
            fs::read(&mirrored).expect("mirror"),
            fs::read(&archive).expect("archive")
        );
        let config: serde_json::Value = serde_json::from_str(
            &fs::read_to_string(registry.join("bazel_registry.json")).expect("config"),
        )
        .expect("config json");
        let spelled = dx_path::posix(&registry);
        let base = if spelled.starts_with('/') {
            format!("file://{spelled}")
        } else {
            format!("file:///{spelled}")
        };
        assert_eq!(
            config,
            serde_json::json!({ "mirrors": [format!("{base}/mirror/")] })
        );
        let metadata: serde_json::Value = serde_json::from_str(
            &fs::read_to_string(registry.join("modules/rules_dx/metadata.json")).expect("meta"),
        )
        .expect("meta json");
        assert_eq!(metadata["versions"], serde_json::json!([VERSION]));
        assert_eq!(metadata["yanked_versions"], serde_json::json!({}));
        assert_eq!(fixture.refs(), before);
    }

    #[test]
    fn registry_source_rejects_wrong_version_prefix_and_integrity() {
        let fixture = Fixture::new();
        let candidate = fixture.candidate();
        let archive = good_archive();
        let digest = dx_digest::sha256_file_hex(&archive).expect("digest");
        let registry = fixture.path("registry");
        let _unused28 = stage_local_registry(&registry, &candidate, &archive).expect("registry");
        let source = fs::read_to_string(registry.join("modules/rules_dx/1.2.3-rc1/source.json"))
            .expect("source");
        let error =
            bcr_candidate_error(&source, "rules_dx", "1.2.4", &digest).expect_err("version");
        assert!(matches!(error, BcrError::StripPrefixMismatch { .. }));
        let prefix = source.replace("\"rules_dx-1.2.3-rc1\"", "\"rules_dx-1.2.3\"");
        let prefix_error =
            bcr_candidate_error(&prefix, "rules_dx", VERSION, &digest).expect_err("prefix");
        let integrity_error = bcr_candidate_error(&source, "rules_dx", VERSION, &"0".repeat(64))
            .expect_err("integrity");
        assert!(matches!(
            integrity_error,
            BcrError::IntegrityMismatch { .. }
        ));
        assert!(matches!(
            Candidate::new("0.0.0", &fixture.head),
            Err(CandidateError::Bcr(BcrError::UnpublishableVersion))
        ));
        let registry_error = stage_local_registry(Path::new("relative"), &candidate, &archive)
            .expect_err("relative registry")
            .to_string();
        assert_eq!(
            [
                error.to_string(),
                prefix_error.to_string(),
                integrity_error.to_string(),
                registry_error,
            ],
            [
                "bcr: candidate source.json strip_prefix mismatch: want \"rules_dx-1.2.4\", got \"rules_dx-1.2.3-rc1\"",
                "bcr: candidate source.json strip_prefix mismatch: want \"rules_dx-1.2.3-rc1\", got \"rules_dx-1.2.3\"",
                &format!(
                    "bcr: candidate source.json integrity mismatch: archive sha256 {} wants \"{}\", metadata carries \"{}\" (refusing to replace immutable version artifacts)",
                    "0".repeat(64),
                    bcr_integrity_of_digest(&"0".repeat(64)).expect("zero integrity"),
                    bcr_integrity_of_digest(&digest).expect("integrity"),
                ),
                "candidate: registry dir relative must be absolute",
            ]
            .map(str::to_owned)
        );
    }

    #[test]
    fn tag_lightweight_is_peeled_through_ls_remote() {
        let fixture = Fixture::new();
        drop(dx_test_git::git_ok(
            &fixture.repo,
            &fixture.repo,
            &["tag", TAG],
        ));
        fixture.push_tag(&fixture.canonical);
        let before = fixture.refs();
        let output = fixture.ls_remote(&fixture.canonical).expect("ls-remote");
        assert_eq!(output, format!("{}\trefs/tags/{TAG}\n", fixture.head));
        assert_eq!(
            release_remote_error(&fixture.candidate(), Ok(output)).expect("remote tag"),
            fixture.head
        );
        let state = read_git_state(Some(&fixture.repo), TAG).expect("state");
        assert!(!state.tree_dirty);
        assert_eq!(state.head, fixture.head);
        assert_eq!(state.tag_commit.as_deref(), Some(fixture.head.as_str()));
        let live = live_run(&fixture, &fixture.head).expect("live");
        assert!(live.contains("\"state\": \"validated\""), "{live}");
        assert_eq!(fixture.refs(), before);
    }

    #[test]
    fn tag_annotated_is_peeled_through_ls_remote() {
        let fixture = Fixture::new();
        drop(dx_test_git::git_ok(
            &fixture.repo,
            &fixture.repo,
            &["tag", "-a", "-m", "candidate", TAG],
        ));
        fixture.push_tag(&fixture.canonical);
        let before = fixture.refs();
        let object = dx_test_git::git_ok(&fixture.repo, &fixture.repo, &["rev-parse", TAG]);
        assert_ne!(object, fixture.head);
        let output = fixture.ls_remote(&fixture.canonical).expect("ls-remote");
        assert!(
            output.contains(&format!("{object}\trefs/tags/{TAG}\n")),
            "{output}"
        );
        assert!(
            output.contains(&format!("{}\trefs/tags/{TAG}^{{}}\n", fixture.head)),
            "{output}"
        );
        assert_eq!(
            release_remote_error(&fixture.candidate(), Ok(output)).expect("remote tag"),
            fixture.head
        );
        let state = read_git_state(Some(&fixture.repo), TAG).expect("state");
        assert_eq!(state.tag_commit.as_deref(), Some(fixture.head.as_str()));
        let _unused31 = live_run(&fixture, &fixture.head).expect("live");
        assert_eq!(fixture.refs(), before);
    }

    #[test]
    fn tag_moved_to_another_commit_points_elsewhere() {
        let fixture = Fixture::new();
        drop(dx_test_git::git_ok(
            &fixture.repo,
            &fixture.repo,
            &["tag", "-a", "-m", "old", TAG],
        ));
        fixture.push_tag(&fixture.canonical);
        let newer = fixture.advance();
        let before = fixture.refs();
        let candidate = Candidate::new(VERSION, &newer).expect("candidate");
        let output = fixture.ls_remote(&fixture.canonical).expect("ls-remote");
        let error = release_remote_error(&candidate, Ok(output)).expect_err("elsewhere");
        assert!(matches!(error, TagError::RemoteMismatch { .. }));
        assert_eq!(
            error.to_string(),
            format!(
                "release: remote tag {TAG} points at {}, candidate is {newer} (git ls-remote --tags {RELEASE_REMOTE})",
                fixture.head
            )
        );
        assert_eq!(
            live_run(&fixture, &newer),
            Err(format!(
                "release: local tag {TAG} points at {}, candidate is {newer}",
                fixture.head
            ))
        );
        assert_eq!(fixture.refs(), before);
    }

    #[test]
    fn tag_stale_sha_fails_when_head_moved_on() {
        let fixture = Fixture::new();
        drop(dx_test_git::git_ok(
            &fixture.repo,
            &fixture.repo,
            &["tag", TAG],
        ));
        let newer = fixture.advance();
        let before = fixture.refs();
        assert_eq!(
            live_run(&fixture, &fixture.head),
            Err(format!(
                "release: HEAD is {newer}, candidate is {}; check out the candidate commit",
                fixture.head
            ))
        );
        assert_eq!(fixture.refs(), before);
    }

    #[test]
    fn tag_missing_locally_fails() {
        let fixture = Fixture::new();
        let before = fixture.refs();
        assert_eq!(
            live_run(&fixture, &fixture.head),
            Err(format!(
                "release: local tag {TAG} missing; push it beforehand with owner approval (this program never creates tags)"
            ))
        );
        assert_eq!(fixture.refs(), before);
    }

    #[test]
    fn remote_tag_only_in_the_foreign_remote_fails() {
        let fixture = Fixture::new();
        drop(dx_test_git::git_ok(
            &fixture.repo,
            &fixture.repo,
            &["tag", TAG],
        ));
        fixture.push_tag(&fixture.foreign);
        let before = fixture.refs();
        assert!(before[1].contains(TAG));
        let output = fixture.ls_remote(&fixture.canonical).expect("ls-remote");
        assert_eq!(output, "");
        let error = release_remote_error(&fixture.candidate(), Ok(output)).expect_err("no tag");
        assert!(matches!(
            error,
            TagError::RemoteTag {
                source: CandidateError::NoRemoteTag { .. },
                ..
            }
        ));
        assert_eq!(
            error.to_string(),
            format!(
                "release: remote has no tag {TAG} (git ls-remote --tags {RELEASE_REMOTE}); push it beforehand with owner approval (this program never creates or pushes tags)"
            )
        );
        assert_eq!(fixture.refs(), before);
    }

    #[test]
    fn remote_nonexistent_path_surfaces_the_git_error() {
        let fixture = Fixture::new();
        let before = fixture.refs();
        let missing = fixture.path("nowhere.git");
        let failed = fixture.ls_remote(&missing).expect_err("missing remote");
        let failed_text = failed.to_string();
        let error =
            release_remote_error(&fixture.candidate(), Err(failed)).expect_err("failed git");
        assert!(matches!(
            error,
            TagError::RemoteUnreadable {
                source: GitError::Exit { .. },
                ..
            }
        ));
        let error = error.to_string();
        assert!(
        error.starts_with(&format!(
            "release: cannot verify remote tag {TAG} (git ls-remote --tags {RELEASE_REMOTE} failed: "
        )),
        "{error}"
    );
        assert!(
            !failed_text.is_empty() && error.contains(&failed_text),
            "{error}"
        );
        assert_eq!(fixture.refs(), before);
    }

    #[test]
    fn tag_dirty_tree_and_non_repo_fail_closed() {
        let fixture = Fixture::new();
        drop(dx_test_git::git_ok(
            &fixture.repo,
            &fixture.repo,
            &["tag", TAG],
        ));
        let before = fixture.refs();
        dx_testing::write(&fixture.repo.join("MODULE.bazel"), "module(name = \"x\")\n");
        assert_eq!(
            live_run(&fixture, &fixture.head),
            Err("release: tree is dirty; release requires a clean tree".to_owned())
        );
        let plain = fixture.path("plain");
        dx_testing::write(&plain.join(".git"), "gitdir: missing\n");
        let error = failed_detail(release_run(TAG, Some(&fixture.head), "1", false, || {
            read_git_state(Some(&plain), TAG)
        }))
        .expect_err("non-repo");
        assert!(
            error.starts_with("release: cannot read git state: git status --porcelain failed: "),
            "{error}"
        );
        assert_eq!(fixture.refs(), before);
    }

    #[test]
    fn release_source_writes_archive_sidecar_and_source_json() {
        let fixture = Fixture::new();
        let candidate = fixture.candidate();
        let out = fixture.path("release-source");
        let built =
            write_release_source(&fixture.repo, &candidate, &out, &[]).expect("release source");
        let name = format!("rules_dx-{VERSION}.tar.gz");
        let archive = out.join(&name);
        source_archive_error(&archive, &fixture.repo, &candidate, &[]).expect("verifies");
        assert_eq!(
            built.digest,
            dx_digest::sha256_file_hex(&archive).expect("digest")
        );
        assert_eq!(
            fs::read_to_string(out.join(format!("{name}.sha256"))).expect("sidecar"),
            format!("{}  {name}\n", built.digest)
        );
        let text = fs::read_to_string(out.join("source.json")).expect("source.json");
        bcr_candidate_error(&text, "rules_dx", VERSION, &built.digest).expect("source.json");
        let names: Vec<String> = fs::read_dir(&out)
            .expect("dir")
            .map(|entry| {
                entry
                    .expect("entry")
                    .file_name()
                    .to_string_lossy()
                    .into_owned()
            })
            .collect();
        for expected in [
            name.clone(),
            format!("{name}.sha256"),
            "source.json".to_owned(),
        ] {
            assert!(names.contains(&expected), "{expected} missing: {names:?}");
        }
    }

    #[test]
    fn release_source_is_idempotent_and_byte_identical() {
        let fixture = Fixture::new();
        let candidate = fixture.candidate();
        let one = fixture.path("one");
        let two = fixture.path("two");
        let _unused36 = write_release_source(&fixture.repo, &candidate, &one, &[]).expect("one");
        let _unused37 = write_release_source(&fixture.repo, &candidate, &two, &[]).expect("two");
        let _unused38 = write_release_source(&fixture.repo, &candidate, &one, &[]).expect("rerun");
        for file in [
            format!("rules_dx-{VERSION}.tar.gz"),
            format!("rules_dx-{VERSION}.tar.gz.sha256"),
            "source.json".to_owned(),
        ] {
            assert_eq!(
                fs::read(one.join(&file)).expect("one"),
                fs::read(two.join(&file)).expect("two"),
                "{file}"
            );
        }
    }

    #[test]
    fn release_source_rejects_unknown_commit() {
        let fixture = Fixture::new();
        let candidate = Candidate::new(VERSION, &"0".repeat(40)).expect("candidate");
        let out = fixture.path("unknown");
        let _unused = write_release_source(&fixture.repo, &candidate, &out, &[]).unwrap_err();
        assert!(!out.join("source.json").exists());
    }

    #[test]
    fn release_source_rejects_relative_and_conflicting_out_dir() {
        let fixture = Fixture::new();
        let candidate = fixture.candidate();
        let error = write_release_source(&fixture.repo, &candidate, Path::new("relative"), &[])
            .expect_err("relative")
            .to_string();
        let out = fixture.path("conflict");
        dx_testing::write(&out.join("source.json"), "{}\n");
        let conflict_error = write_release_source(&fixture.repo, &candidate, &out, &[])
            .expect_err("conflict")
            .to_string();
        assert_eq!(
            [error, conflict_error],
            [
                "candidate: output directory relative must be absolute".to_owned(),
                format!(
                    "candidate: {} already exists with different bytes (release assets are immutable)",
                    out.join("source.json").display()
                ),
            ]
        );
        assert!(!out.join(format!("rules_dx-{VERSION}.tar.gz")).exists());
    }
}
