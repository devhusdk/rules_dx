#[cfg(test)]
mod tests {
    use std::io::Write as _;
    use std::num::NonZeroU64;
    use std::path::Path;
    use std::{fs, io};

    use dx_lock::{Download, Error, Outcome, Spec};
    use dx_lock_testing::{FixtureFetch, NoFetch};
    use lzma_rust2::{CheckType, XzOptions, XzWriter};
    use ruzstd as _;
    use zig_lock::Zig;

    const MINI: &str = "https://example.com/mini-1.tar.gz";
    const BASE: &str = "https://example.com/base-1.zip";

    const MINI_HASH: &str = "mini-1.2.3-_sqtC3IBAADiTs9MALA82fKq47CF26N7vgDnae17VLv1";
    const BASE_HASH: &str = "N-V-__8AABEAAABK43EuqNajljpCou2oS9kt8jbU6Cw7KLwf";

    const MANIFEST: &str = "// root manifest
.{
    .name = .app,
    .version = \"0.0.0\",
    .dependencies = .{
        .mini = .{
            .url = \"https://example.com/mini-1.tar.gz\",
            .hash = \"mini-1.2.3-_sqtC3IBAADiTs9MALA82fKq47CF26N7vgDnae17VLv1\",
        },
        .base = .{
            .url = \"https://example.com/base-1.zip\",
            .hash = \"N-V-__8AABEAAABK43EuqNajljpCou2oS9kt8jbU6Cw7KLwf\",
        },
    },
}
";

    struct Archives(FixtureFetch);

    struct Crafted(Vec<u8>);

    struct Replaced(Vec<(&'static str, Vec<u8>)>);

    struct UnsafeArchive;

    impl Archives {
        fn new() -> Self {
            Self(FixtureFetch::new(&[
                (MINI, "MINI"),
                ("https://example.com/mini-1.tar.xz", "MINI_XZ"),
                ("https://example.com/mini-1.tar.zst", "MINI_ZST"),
                (BASE, "BASE"),
            ]))
        }
    }

    impl Download for Archives {
        fn bytes(&self, url: &str) -> Result<Vec<u8>, Error> {
            self.0.bytes(url)
        }
    }

    impl Download for Crafted {
        fn bytes(&self, url: &str) -> Result<Vec<u8>, Error> {
            if url == BASE {
                return Archives::new().bytes(url);
            }
            Ok(self.0.clone())
        }
    }

    impl Download for Replaced {
        fn bytes(&self, url: &str) -> Result<Vec<u8>, Error> {
            match self.0.iter().find(|(replaced, _)| *replaced == url) {
                Some((_, archive)) => Ok(archive.clone()),
                None => Archives::new().bytes(url),
            }
        }
    }

    impl Download for UnsafeArchive {
        fn bytes(&self, url: &str) -> Result<Vec<u8>, Error> {
            if url != BASE {
                return Archives::new().bytes(url);
            }
            let failed = |error: io::Error| Error::new(error.to_string());
            let mut writer = dx_archive_testing::RawZip::new();
            writer
                .add_file("../build.zig.zon", b".{}")
                .map_err(failed)?;
            writer.finish().map_err(failed)
        }
    }

    fn zip(files: &[(&str, &str)]) -> Vec<u8> {
        let mut writer = dx_archive_testing::RawZip::new();
        for (name, text) in files {
            writer.add_file(name, text.as_bytes()).expect("member");
        }
        writer.finish().expect("archive")
    }

    fn set(manifest: &str) -> dx_lock_testing::TempDir {
        let hub = dx_families::hub("zig").expect("zig is registered");
        dx_lock_testing::dir_with(&[(&hub.manifest, manifest)])
    }

    fn lock(dir: &Path, archives: &Archives) -> Result<Outcome, Error> {
        let hub = dx_families::hub("zig").expect("zig is registered");
        let spec = Spec::from(hub);
        dx_lock_testing::lock(&spec, dir, &Zig::new(&spec, archives), &NoFetch)
    }

    #[test]
    fn pinned_archives_write_the_golden_lock() {
        let dir = set(MANIFEST);
        let archives = Archives::new();
        assert_eq!(lock(dir.path(), &archives), Ok(Outcome::Written));
        assert_eq!(archives.0.asked(), [BASE, MINI]);
        let hub = dx_families::hub("zig").expect("zig is registered");
        let actual = dir.path().join(hub.lock.as_deref().expect("lock"));
        dx_lock_testing::assert_golden(
            "GOLDEN",
            &actual,
            "zig/private/tools/lock/testdata/golden.lock.json",
        );
    }

    #[test]
    fn entries_are_read_whatever_their_spacing() {
        let changes = [
            (".mini = .{", ".mini=.{"),
            (".mini = .{", ".mini\n=\n.{"),
            (".mini = .{", ".@\"mini\" =.{"),
            (
                ".name = .app",
                ".about = \".dependencies = .{}\", .name = .app",
            ),
        ];
        let found = changes.map(|(from, to)| {
            let dir = set(&MANIFEST.replace(from, to));
            let archives = Archives::new();
            (to, lock(dir.path(), &archives), archives.0.asked())
        });
        assert_eq!(
            found,
            changes.map(|(_, to)| {
                let asked = vec![BASE.to_owned(), MINI.to_owned()];
                (to, Ok(Outcome::Written), asked)
            })
        );
    }

    fn other_format_lock(extension: &str, sha256: &str, inputs: &str) {
        let dir = set(&MANIFEST.replace("mini-1.tar.gz", &format!("mini-1.{extension}")));
        assert_eq!(
            lock(dir.path(), &Archives::new()),
            Ok(Outcome::Written),
            "the lock is written"
        );
        let hub = dx_families::hub("zig").expect("zig is registered");
        let actual =
            fs::read_to_string(dir.path().join(hub.lock.as_deref().expect("lock"))).expect("lock");
        let golden = fs::read_to_string(dx_testing::env_file("GOLDEN"))
            .expect("golden")
            .replace("mini-1.tar.gz", &format!("mini-1.{extension}"))
            .replace(
                "3468553d499f94735ef0f91b935bcca1cf46c57fa415aba489c528d7683b468d",
                sha256,
            )
            .replace(
                "3d639ddca6b98b1daf0c884456deefde5639de6f96d946d1852b8035afcf46e2",
                inputs,
            );
        assert_eq!(
            actual, golden,
            "the lock matches the golden for the archive format"
        );
    }

    #[test]
    fn a_tar_xz_archive_writes_the_same_lock() {
        other_format_lock(
            "tar.xz",
            "b6757021382a20f4c0a106a7421a6a64a754167920db6cc48191ec7c65f67da5",
            "440577ce6059dd001de1d0ff01e8d39812189a5a248be3bfcff74519e8beb0df",
        );
    }

    #[test]
    fn a_tar_zst_archive_writes_the_same_lock() {
        other_format_lock(
            "tar.zst",
            "6292198998809fa98a8532181dc1491486fd06e7fa87555001c4c8d0599ae31e",
            "9159e3682ac94c9c9895d3e305e74a0d089d9bda534640d4dd40197847282acf",
        );
    }

    #[test]
    fn unchanged_packages_are_kept_without_a_download() {
        let dir = set(MANIFEST);
        assert_eq!(lock(dir.path(), &Archives::new()), Ok(Outcome::Written));
        let hub = dx_families::hub("zig").expect("zig is registered");
        fs::write(dir.path().join(&hub.manifest), format!("{MANIFEST}\n")).expect("manifest");
        let archives = Archives::new();
        assert_eq!(lock(dir.path(), &archives), Ok(Outcome::Written));
        assert_eq!(archives.0.asked(), Vec::<String>::new());
    }

    #[test]
    fn an_unsupported_archive_fails_with_its_url() {
        let dir = set(&MANIFEST.replace("mini-1.tar.gz", "mini-1.tar.bz2"));
        let error = lock(dir.path(), &Archives::new()).expect_err("refused");
        assert!(
            error
                .to_string()
                .contains("https://example.com/mini-1.tar.bz2 is not supported"),
            "{error}"
        );
    }

    fn without_base() -> String {
        MANIFEST.replace(
            &format!(
                "        .base = .{{\n            .url = \"{BASE}\",\n            .hash = \"{BASE_HASH}\",\n        }},\n"
            ),
            "",
        )
    }

    fn locked(dir: &Path) -> Vec<(String, Vec<String>, Vec<String>)> {
        let hub = dx_families::hub("zig").expect("zig is registered");
        let text = fs::read_to_string(dir.join(hub.lock.as_deref().expect("lock"))).expect("lock");
        let lock = dx_lock::Lock::from_json(&text).expect("lock");
        lock.packages
            .into_iter()
            .map(|package| {
                let urls = package.archives.into_iter().flat_map(|found| found.urls);
                (package.name, package.deps, urls.collect())
            })
            .collect()
    }

    #[test]
    fn a_dependency_of_a_dependency_is_locked_and_kept() {
        let dir = set(&without_base());
        let expected = [
            ("base".to_owned(), vec![], vec![BASE.to_owned()]),
            (
                "mini".to_owned(),
                vec!["base".to_owned()],
                vec![MINI.to_owned()],
            ),
        ];
        assert_eq!(lock(dir.path(), &Archives::new()), Ok(Outcome::Written));
        assert_eq!(locked(dir.path()), expected);
        let hub = dx_families::hub("zig").expect("zig is registered");
        fs::write(
            dir.path().join(&hub.manifest),
            format!("{}\n", without_base()),
        )
        .expect("manifest");
        let archives = Archives::new();
        assert_eq!(lock(dir.path(), &archives), Ok(Outcome::Written));
        assert_eq!(archives.0.asked(), Vec::<String>::new());
        assert_eq!(locked(dir.path()), expected);
    }

    #[test]
    fn two_versions_of_one_name_are_locked_and_kept() {
        let other = "https://example.com/base-2.zip";
        let other_hash = "N-V-__8AABEAAAAGrjpObEpE-8zNxL_ahEZCuL_FjLzDZlfm";
        let archives = Replaced(vec![(
            other,
            zip(&[("base-2/root.zig", "pub const y = 3;\n")]),
        )]);
        let manifest = MANIFEST.replace(BASE, other).replace(BASE_HASH, other_hash);
        let older = "base_f5e5d8f1";
        let expected = [
            ("base".to_owned(), vec![], vec![other.to_owned()]),
            (older.to_owned(), vec![], vec![BASE.to_owned()]),
            (
                "mini".to_owned(),
                vec![older.to_owned()],
                vec![MINI.to_owned()],
            ),
        ];
        let hub = dx_families::hub("zig").expect("zig is registered");
        let spec = Spec::from(hub);
        let relock = |dir: &Path, download: &dyn Download| {
            dx_lock_testing::lock(&spec, dir, &Zig::new(&spec, download), &NoFetch)
        };
        let lock_text = |dir: &Path| {
            fs::read_to_string(dir.join(hub.lock.as_deref().expect("lock"))).expect("lock")
        };
        let dir = set(&manifest);
        assert_eq!(relock(dir.path(), &archives), Ok(Outcome::Written));
        assert_eq!(locked(dir.path()), expected);
        let first = dx_lock::Lock::from_json(&lock_text(dir.path())).expect("lock");
        let names: Vec<_> = first
            .packages
            .iter()
            .map(|package| (package.provides.as_slice(), package.extra.get("zig_import")))
            .collect();
        assert_eq!(
            names,
            [
                (["base".to_owned()].as_slice(), None),
                ([].as_slice(), Some(&serde_json::json!("base"))),
                (["mini".to_owned()].as_slice(), None),
            ]
        );

        fs::write(dir.path().join(&hub.manifest), format!("{manifest}\n")).expect("manifest");
        assert_eq!(relock(dir.path(), &NoFetch), Ok(Outcome::Written));
        let second = dx_lock::Lock::from_json(&lock_text(dir.path())).expect("lock");
        assert_eq!(second.packages, first.packages);

        fs::write(dir.path().join(&hub.manifest), without_base()).expect("manifest");
        assert_eq!(relock(dir.path(), &NoFetch), Ok(Outcome::Written));
        let alone = set(&without_base());
        assert_eq!(relock(alone.path(), &archives), Ok(Outcome::Written));
        assert_eq!(lock_text(dir.path()), lock_text(alone.path()));
    }

    #[test]
    fn a_nested_package_without_a_root_module_is_left_out() {
        let hollow_hash = "N-V-__8AAAAAAABuVxVVGDIKomGZWQ7u2WEHYIma_VlIdXsr";
        let wrapper = "https://example.com/mini-1.zip";
        let wrapper_manifest = format!(
            ".{{ .name = .mini, .version = \"1.0.0\", .fingerprint = 0x601e9fb80badcafe, .paths = .{{\"\"}}, .dependencies = .{{ .base = .{{ .url = \"{BASE}\", .hash = \"{hollow_hash}\" }} }} }}"
        );
        let archives = Replaced(vec![
            (BASE, zip(&[("base/readme.txt", "")])),
            (
                wrapper,
                zip(&[("build.zig.zon", &wrapper_manifest), ("mini.zig", "")]),
            ),
        ]);
        let changed = |manifest: &str| {
            manifest
                .replace(MINI, wrapper)
                .replace(
                    MINI_HASH,
                    "mini-1.0.0-_sqtC-AAAADvBnFlQHEfNLJ3C-C98FhW4-TWm2-6GJRu",
                )
                .replace(BASE_HASH, hollow_hash)
        };
        let dir = set(&changed(&without_base()));
        let hub = dx_families::hub("zig").expect("zig is registered");
        let spec = Spec::from(hub);
        let outcome =
            dx_lock_testing::lock(&spec, dir.path(), &Zig::new(&spec, &archives), &NoFetch);
        assert_eq!(outcome, Ok(Outcome::Written));
        assert_eq!(
            locked(dir.path()),
            [("mini".to_owned(), vec![], vec![wrapper.to_owned()])]
        );
        let error = lock_with(&changed(MANIFEST), &archives).expect_err("refused");
        assert!(
            error
                .to_string()
                .contains("dependency base: no root source file"),
            "{error}"
        );
    }

    #[test]
    fn a_root_module_may_be_named_with_dashes() {
        let url = "https://example.com/two-words-1.zip";
        let hash = "N-V-__8AAAAAAADdfyCZ_J84h7FW6FXJPqCKNlnbnx8cLeEd";
        let archives = Replaced(vec![(url, zip(&[("top/two-words.zig", "")]))]);
        let manifest = format!(
            ".{{ .name = .app, .version = \"1.0.0\", .fingerprint = 0x601e9fb80badcafe, .paths = .{{\"\"}}, .dependencies = .{{ .two_words = .{{ .url = \"{url}\", .hash = \"{hash}\" }} }} }}"
        );
        let dir = set(&manifest);
        let hub = dx_families::hub("zig").expect("zig is registered");
        let spec = Spec::from(hub);
        let outcome =
            dx_lock_testing::lock(&spec, dir.path(), &Zig::new(&spec, &archives), &NoFetch);
        assert_eq!(outcome, Ok(Outcome::Written));
        let lock = fs::read_to_string(dir.path().join("zig.lock.json")).expect("lock");
        assert!(lock.contains("\"zig_main\": \"two-words.zig\""), "{lock}");
    }

    #[test]
    fn a_build_script_gives_the_package_its_options() {
        let url = "https://example.com/socket-1.zip";
        let hash = "N-V-__8AAPsAAABP3s9weIYZ50vezqemcdwPMW2cPsjjp9DL";
        let script = "pub fn build(b: *std.Build) void {
    const socket = b.addModule(\"socket\", .{ .root_source_file = b.path(\"socket.zig\") });
    const options = b.addOptions();
    options.addOption(bool, \"blocking\", false);
    socket.addOptions(\"build\", options);
}
";
        let archives = Replaced(vec![(
            url,
            zip(&[("top/socket.zig", ""), ("top/build.zig", script)]),
        )]);
        let manifest = format!(
            ".{{ .name = .app, .version = \"1.0.0\", .fingerprint = 0x601e9fb80badcafe, .paths = .{{\"\"}}, .dependencies = .{{ .socket = .{{ .url = \"{url}\", .hash = \"{hash}\" }} }} }}"
        );
        let dir = set(&manifest);
        let hub = dx_families::hub("zig").expect("zig is registered");
        let spec = Spec::from(hub);
        let outcome =
            dx_lock_testing::lock(&spec, dir.path(), &Zig::new(&spec, &archives), &NoFetch);
        assert_eq!(outcome, Ok(Outcome::Written));
        let lock = fs::read_to_string(dir.path().join("zig.lock.json")).expect("lock");
        let lock: serde_json::Value = serde_json::from_str(&lock).expect("json");
        assert_eq!(
            lock["packages"][0]["extra"]["zig_build_options"],
            serde_json::json!({"build": ["blocking: bool = false"]})
        );
    }

    fn lock_with(manifest: &str, archives: &dyn Download) -> Result<Outcome, Error> {
        let dir = set(manifest);
        let hub = dx_families::hub("zig").expect("zig is registered");
        let spec = Spec::from(hub);
        dx_lock_testing::lock(&spec, dir.path(), &Zig::new(&spec, archives), &NoFetch)
    }

    fn lock_mini(url: &str, hash: &str, archive: &[u8]) -> Result<Outcome, Error> {
        let manifest = without_base().replace(MINI, url).replace(MINI_HASH, hash);
        lock_with(&manifest, &Crafted(archive.to_vec()))
    }

    fn assert_refused(result: Result<Outcome, Error>, reason: &str) {
        let error = result.expect_err("refused").to_string();
        assert!(error.contains(reason), "{error}");
    }

    fn tar_xz(change: impl FnOnce(&mut dx_archive_testing::RawTar) -> io::Result<()>) -> Vec<u8> {
        let mut tar = dx_archive_testing::RawTar::new();
        change(&mut tar).expect("members");
        let mut writer = XzWriter::new(Vec::new(), XzOptions::with_preset(0)).expect("options");
        writer
            .write_all(&tar.finish().expect("archive"))
            .expect("tar");
        writer.finish().expect("stream")
    }

    #[test]
    fn a_hash_must_match_the_content() {
        let mini = b"pub const x = 1;\n";
        let escaped = "// .version = \"9\"\n.{ .fingerprint = 6926148889761139454, .@\"name\" = .mini, .version = \"0.1.0-\\x61\\u{62}\", .paths = .{\"m\\x69ni.zig\"}, .x = .{ .version = \"8\" } }\n";
        for (extension, archive, hash) in [
            (
                "tar.gz",
                Archives::new().bytes(MINI).expect("mini"),
                MINI_HASH,
            ),
            (
                "tar.xz",
                tar_xz(|tar| {
                    tar.add_file("mini.zig", mini)?;
                    tar.add_file("src/a.zig", b"")
                }),
                "N-V-__8AABEAAADL_4E7hXHzE_8FlBgrRDZ0cm1Bt4cyhl_n",
            ),
            (
                "tar.xz",
                tar_xz(|tar| {
                    tar.add_file("mini-1/mini.zig", mini)?;
                    tar.add_symlink("mini-1/alias.zig", "mini.zig")
                }),
                "N-V-__8AABEAAABu7WI7PZqUR50ByIrk8rOQ0ap9vDUs6g8f",
            ),
            (
                "zip",
                {
                    let mut writer = dx_archive_testing::RawZip::new();
                    writer.add_file("mini-1/mini.zig", mini).expect("member");
                    writer
                        .add_symlink("mini-1/link.zig", "mini.zig")
                        .expect("member");
                    writer.finish().expect("archive")
                },
                "N-V-__8AABkAAADwp9iC8G1fSbhoj9xYILlRGmStnUuMNKkK",
            ),
            (
                "tar.xz",
                tar_xz(|tar| {
                    tar.add_file("mini-1/build.zig.zon", escaped.as_bytes())?;
                    tar.add_file("mini-1/mini.zig", mini)
                }),
                "mini-0.1.0-ab-_sqtCxEAAAACfxLlTzdlgQ82MhBrKFBrGdSx6WS6M8Vy",
            ),
        ] {
            let url = format!("https://example.com/crafted.{extension}");
            assert_eq!(lock_mini(&url, hash, &archive), Ok(Outcome::Written));
            assert_refused(
                lock_mini(&url, "mini-1", &archive),
                &format!(
                    "hash mismatch: build.zig.zon declares mini-1 but the fetched package has {hash}"
                ),
            );
            assert_refused(
                lock_mini(&url, "", &archive),
                &format!("no .hash; expected .hash = \"{hash}\","),
            );
        }
    }

    #[test]
    fn a_tar_that_starts_at_the_current_directory_keeps_its_top_directory() {
        let archive = tar_xz(|tar| {
            tar.add_dir("./")?;
            tar.add_dir("./mini-1/")?;
            tar.add_file("./mini-1/mini.zig", b"pub const x = 1;\n")
        });
        assert_eq!(
            lock_mini(
                "https://example.com/crafted.tar.xz",
                "N-V-__8AABEAAAACfxLlTzdlgQ82MhBrKFBrGdSx6WS6M8Vy",
                &archive,
            ),
            Ok(Outcome::Written)
        );
    }

    #[test]
    fn a_git_archive_may_differ_from_the_checkout_but_not_in_its_package() {
        let url = "git+https://github.com/owner/mini#e47028deaefc2fb396d3d9e9f7bd776ae0b2a43a";
        let archive = Archives::new().bytes(MINI).expect("mini");
        let same_package = "mini-1.2.3-_sqtCxEAAAACfxLlTzdlgQ82MhBrKFBrGdSx6WS6M8Vy";
        for hash in [MINI_HASH, same_package] {
            assert_eq!(lock_mini(url, hash, &archive), Ok(Outcome::Written));
        }
        for hash in [
            "mini-1.2.4-_sqtC3IBAADiTs9MALA82fKq47CF26N7vgDnae17VLv1",
            "mini-1.2.3-AsqtC3IBAADiTs9MALA82fKq47CF26N7vgDnae17VLv1",
        ] {
            assert_refused(lock_mini(url, hash, &archive), "hash mismatch");
        }
        assert_refused(lock_mini(MINI, same_package, &archive), "hash mismatch");
        assert_refused(
            lock_mini(url, "", &archive),
            &format!("expected .hash = \"{MINI_HASH}\","),
        );
    }

    #[test]
    fn a_package_manifest_that_zig_refuses_fails() {
        let valid = ".{ .name = .mini, .version = \"1.0.0\", .fingerprint = 0x601e9fb80badcafe }";
        for (from, to, reason) in [
            (".name = .mini, ", "", "missing top-level 'name' field"),
            (
                ".version = \"1.0.0\", ",
                "",
                "missing top-level 'version' field",
            ),
            (
                ", .fingerprint = 0x601e9fb80badcafe",
                "",
                "missing top-level 'fingerprint' field",
            ),
            (".mini", "\"mini\"", "expected .name to be an enum literal"),
            ("0x601e9fb80badcafe", "\"a\"", "expected .fingerprint"),
            ("\"1.0.0\"", ".one", "expected a string"),
        ] {
            let zon = valid.replace(from, to);
            assert_refused(
                lock_mini(
                    "https://example.com/crafted.zip",
                    MINI_HASH,
                    &zip(&[("build.zig.zon", &zon), ("mini.zig", "")]),
                ),
                reason,
            );
        }
    }

    #[test]
    fn a_git_url_with_a_commit_is_fetched_as_an_archive() {
        let commit = "e47028deaefc2fb396d3d9e9f7bd776ae0b2a43a";
        for (repository, archive) in [
            (
                "github.com/owner/mini",
                "https://github.com/owner/mini/archive/",
            ),
            (
                "github.com/owner/mini.git?ref=v1",
                "https://github.com/owner/mini/archive/",
            ),
            (
                "gitlab.com/group/sub/mini",
                "https://gitlab.com/group/sub/mini/-/archive/",
            ),
            (
                "codeberg.org/owner/mini/",
                "https://codeberg.org/owner/mini/archive/",
            ),
            (
                "git.sr.ht/~owner/mini",
                "https://git.sr.ht/~owner/mini/archive/",
            ),
        ] {
            let found = zig_lock::parse_dependencies(
                &MANIFEST.replace(MINI, &format!("git+https://{repository}#{commit}")),
            )
            .expect("dependencies");
            assert_eq!(
                found.get("mini").map(|dependency| dependency.url.clone()),
                Some(format!("{archive}{commit}.tar.gz"))
            );
        }
    }

    #[test]
    fn a_git_url_that_names_no_archive_fails() {
        for url in [
            "git+https://github.com/owner/mini",
            "git+https://github.com/owner/mini#main",
            "git+https://example.com/owner/mini#e47028deaefc2fb396d3d9e9f7bd776ae0b2a43a",
            "git+ssh://github.com/owner/mini#e47028deaefc2fb396d3d9e9f7bd776ae0b2a43a",
        ] {
            let error =
                zig_lock::parse_dependencies(&MANIFEST.replace(MINI, url)).expect_err("refused");
            assert!(error.to_string().contains(url), "{error}");
        }
    }

    #[test]
    fn a_plain_http_url_fails() {
        let dir = set(&MANIFEST.replace("https://example.com/mini", "http://example.com/mini"));
        let error = lock(dir.path(), &Archives::new()).expect_err("refused");
        assert!(
            error
                .to_string()
                .contains("only https archive URLs and git+https URLs"),
            "{error}"
        );
    }

    #[test]
    fn an_archive_with_an_unsafe_member_is_refused() {
        let dir = set(MANIFEST);
        let hub = dx_families::hub("zig").expect("zig is registered");
        let spec = Spec::from(hub);
        let error = dx_lock_testing::lock(
            &spec,
            dir.path(),
            &Zig::new(&spec, &UnsafeArchive),
            &NoFetch,
        )
        .expect_err("dot dot");
        assert!(error.to_string().contains("'..'"), "{error}");
    }

    fn crafted_error(extension: &str, archive: Vec<u8>) -> String {
        let dir = set(&MANIFEST.replace("mini-1.tar.gz", &format!("crafted-1.{extension}")));
        let hub = dx_families::hub("zig").expect("zig is registered");
        let spec = Spec::from(hub);
        let crafted = Crafted(archive);
        dx_lock_testing::lock(&spec, dir.path(), &Zig::new(&spec, &crafted), &NoFetch)
            .expect_err("refused")
            .to_string()
    }

    fn xz_of_two_zero_blocks() -> Vec<u8> {
        let mut options = XzOptions::with_preset(0);
        options.set_check_sum_type(CheckType::None);
        options.set_block_size(NonZeroU64::new(1 << 20u32));
        let mut writer = XzWriter::new(Vec::new(), options).expect("options");
        writer.write_all(&vec![0; 2 << 20u32]).expect("zeros");
        writer.finish().expect("stream")
    }

    fn crc32(bytes: &[u8]) -> u32 {
        !bytes.iter().fold(u32::MAX, |crc, byte| {
            (0..8u32).fold(crc ^ u32::from(*byte), |bits, _| {
                (bits >> 1u32) ^ (0xEDB8_8320 * (bits & 1))
            })
        })
    }

    fn xz_with_block_header(change: impl FnOnce(&mut [u8])) -> Vec<u8> {
        let mut stream = xz_of_two_zero_blocks();
        let header = stream.get_mut(12..20).expect("block header");
        change(header);
        let crc = crc32(header).to_le_bytes();
        stream
            .get_mut(20..24)
            .expect("header checksum")
            .copy_from_slice(&crc);
        stream
    }

    #[test]
    fn an_xz_bomb_split_over_streams_and_blocks_is_refused() {
        let mut stream = xz_of_two_zero_blocks();
        stream.extend([0; 4]);
        let error = crafted_error("tar.xz", stream.repeat(65));
        assert!(
            error.contains("archive unpacks to more than 134217728 bytes"),
            "{error}"
        );
    }

    #[test]
    fn an_xz_chunk_that_hides_data_behind_its_packed_size_is_refused() {
        let mut stream = xz_of_two_zero_blocks();
        let packed_size = stream
            .get_mut(27..)
            .and_then(|rest| rest.first_chunk_mut::<2>())
            .expect("packed size");
        let hiding = u16::from_be_bytes(*packed_size) + 64;
        *packed_size = hiding.to_be_bytes();
        let error = crafted_error("tar.xz", stream);
        assert!(error.contains("rc not finished"), "{error}");
    }

    #[test]
    fn an_xz_block_that_unpacks_twice_is_refused() {
        let archive = xz_with_block_header(|header| {
            header[1] = 1;
            header.copy_within(2..5, 5);
        });
        let error = crafted_error("tar.xz", archive);
        assert!(
            error.contains("LZMA2 must be the last XZ block filter"),
            "{error}"
        );
    }

    #[test]
    fn an_xz_dictionary_over_the_memory_limit_is_refused() {
        let archive = xz_with_block_header(|header| header[4] = 40);
        let error = crafted_error("tar.xz", archive);
        assert!(error.contains("needed memory too big"), "{error}");
    }

    #[test]
    fn a_zst_bomb_is_refused() {
        let block_size = 128 << 10u32;
        let blocks = 1025;
        let mut frame = vec![0x28, 0xB5, 0x2F, 0xFD, 0, 7 << 3u32];
        for block in 1..=blocks {
            let header = u32::from(block == blocks) | (1 << 1u32) | (block_size << 3u32);
            frame.extend(header.to_le_bytes().iter().take(3));
            frame.push(0);
        }
        let error = crafted_error("tar.zst", frame);
        assert!(
            error.contains("archive unpacks to more than 134217728 bytes"),
            "{error}"
        );
    }
}
