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
    use serde_json as _;
    use zig_lock::Zig;

    const MINI: &str = "https://example.com/mini-1.tar.gz";
    const BASE: &str = "https://example.com/base-1.zip";

    const MANIFEST: &str = "// root manifest
.{
    .name = .app,
    .version = \"0.0.0\",
    .dependencies = .{
        .mini = .{
            .url = \"https://example.com/mini-1.tar.gz\",
            .hash = \"mini-1\",
        },
        .base = .{
            .url = \"https://example.com/base-1.zip\",
            .hash = \"base-1\",
        },
    },
}
";

    struct Archives(FixtureFetch);

    struct Crafted(Vec<u8>);

    struct Replaced(&'static str, Vec<u8>);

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
            if url == self.0 {
                return Ok(self.1.clone());
            }
            Archives::new().bytes(url)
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
                "39e7449a41c316a9ec6bbd0c6fd652862c4bbc66b0467bc53b74442650349efc",
                sha256,
            )
            .replace(
                "a8b9b2fb7140e173cfe77e77025f50bc5a70a4ef8c87c9a7815acdde5e88505b",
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
            "00cda170c7fdaddaa2668dcf0340e70f804ffe37535723fedf3b20b7d4d9f654",
            "54ad6fdce2fcb9e1d4372a880942535a50bec04f25216e50211a291f51cb42ba",
        );
    }

    #[test]
    fn a_tar_zst_archive_writes_the_same_lock() {
        other_format_lock(
            "tar.zst",
            "581896a1f9d840367da9331c41a9a076d6552eb7621a3db037ad8dddbe101b67",
            "a6636650c80bf09aa7a7c4b5bbfa1c77135bb5714d8b8c32d1b886da43feebc2",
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
            "        .base = .{\n            .url = \"https://example.com/base-1.zip\",\n            .hash = \"base-1\",\n        },\n",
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
    fn two_hashes_for_one_name_fail() {
        let dir = set(&MANIFEST.replace("\"base-1\"", "\"base-2\""));
        let error = lock(dir.path(), &Archives::new()).expect_err("refused");
        assert!(
            error.to_string().contains(
                "dependency mini needs base with hash \"base-1\", but the root build.zig.zon has \"base-2\""
            ),
            "{error}"
        );
    }

    #[test]
    fn a_nested_package_without_a_root_module_is_left_out() {
        let empty = zip(&[("base/readme.txt", "")]);
        let dir = set(&without_base());
        let hub = dx_families::hub("zig").expect("zig is registered");
        let spec = Spec::from(hub);
        let archives = Replaced(BASE, empty);
        let outcome =
            dx_lock_testing::lock(&spec, dir.path(), &Zig::new(&spec, &archives), &NoFetch);
        assert_eq!(outcome, Ok(Outcome::Written));
        assert_eq!(
            locked(dir.path()),
            [("mini".to_owned(), vec![], vec![MINI.to_owned()])]
        );
        let listed = set(MANIFEST);
        let error =
            dx_lock_testing::lock(&spec, listed.path(), &Zig::new(&spec, &archives), &NoFetch)
                .expect_err("refused");
        assert!(
            error
                .to_string()
                .contains("dependency base: no root source file"),
            "{error}"
        );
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
