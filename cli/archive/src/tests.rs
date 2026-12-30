use super::*;
use flate2::write::GzEncoder;
use std::path::PathBuf;
use zip::write::SimpleFileOptions;

const MEMBERS: &[(&str, &[u8], u32)] = &[
    ("dx", b"dx executable data", 0o755),
    ("NOTICE", b"notice", 0o644),
    ("lib/x.dll", b"dll", 0o644),
];

const ESCAPING_LINKS: &[(&str, &str)] = &[
    ("link", "/etc/passwd"),
    ("link", ".."),
    ("link", "../outside"),
    ("a/link", "../.."),
    ("a/b/link", "../../../outside"),
    ("link", "a/../.."),
    ("link", "a/../b"),
    ("link", "C:/Windows"),
    ("link", "..\\outside"),
    ("link", ""),
];

const PINNED: &[RawMember<'_>] = &[
    ("bin/tool", b"#!/bin/sh\necho hi\n", 0o755),
    ("README.md", b"hello\n", 0o644),
];

type RawMember<'raw> = (&'raw str, &'raw [u8], u32);
type BuildArchive = fn(&Path, &[RawMember<'_>]);

type TarEntry<'raw> = (&'raw str, tar::EntryType, &'raw str, &'raw [u8], u32);

enum ZipEntry<'raw> {
    Dir(&'raw str),
    File(&'raw str, &'raw [u8], u32),
    Link(&'raw str, &'raw str),
}

type Seen = (String, EntryKind, Option<String>, Vec<u8>);

fn tar_gz(path: &Path, members: &[(&str, &[u8], u32)]) {
    let mut builder = tar::Builder::new(Vec::new());
    for &(name, data, mode) in members {
        let mut header = tar::Header::new_ustar();
        header.as_mut_bytes()[..name.len()].copy_from_slice(name.as_bytes());
        header.set_size(u64::try_from(data.len()).expect("length"));
        header.set_mode(mode);
        header.set_entry_type(tar::EntryType::Regular);
        header.set_cksum();
        builder.append(&header, data).expect("append");
    }
    write_gz(path, &builder.into_inner().expect("tar"));
}

fn write_gz(path: &Path, tar: &[u8]) {
    let mut encoder = GzEncoder::new(Vec::new(), flate2::Compression::fast());
    encoder.write_all(tar).expect("gz");
    fs::write(path, encoder.finish().expect("gz")).expect("write");
}

fn zip_file(path: &Path, members: &[(&str, &[u8], u32)]) {
    let mut writer = zip::ZipWriter::new(io::Cursor::new(Vec::new()));
    for &(name, data, mode) in members {
        let options = SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated)
            .system(zip::System::Unix)
            .unix_permissions(mode);
        writer.start_file(name, options).expect("start");
        writer.write_all(data).expect("data");
    }
    let bytes = writer.finish().expect("zip").into_inner();
    fs::write(path, bytes).expect("write");
}

fn round_trip(format: Format, build: BuildArchive) {
    let dir = dx_test_scratch::tempdir("dx-archive-");
    let archive = dir.path().join(format!("dx{}", format.suffix()));
    build(&archive, MEMBERS);
    let dest = dir.path().join("out \u{3b3} dir");
    let members = extract(&archive, format, &dest, Limits::default()).expect("extract");
    check_members(&dest, &members);
    let bytes = fs::read(&archive).expect("read");
    let from_bytes = dir.path().join("nested/from bytes");
    let bytes_members =
        extract_bytes(&bytes, format, &from_bytes, Limits::default()).expect("bytes");
    check_members(&from_bytes, &bytes_members);
}

fn check_members(dest: &Path, members: &[Member]) {
    assert_eq!(
        members,
        [
            Member {
                executable: true,
                name: "dx".to_owned(),
                size: 18,
            },
            Member {
                executable: false,
                name: "NOTICE".to_owned(),
                size: 6,
            },
            Member {
                executable: false,
                name: "lib/x.dll".to_owned(),
                size: 3,
            },
        ]
    );
    assert_eq!(fs::read(dest.join("lib/x.dll")).expect("read"), b"dll");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let mode = |name: &str| {
            fs::metadata(dest.join(name))
                .expect("meta")
                .permissions()
                .mode()
                & 0o777
        };
        assert_eq!(mode("dx"), 0o755);
        assert_eq!(mode("NOTICE"), 0o644);
    }
}

#[test]
fn tar_gz_round_trip_keeps_modes() {
    round_trip(Format::TarGz, tar_gz);
}

#[test]
fn zip_round_trip_keeps_modes() {
    round_trip(Format::Zip, zip_file);
}

#[test]
fn format_comes_from_suffix() {
    assert_eq!(Format::from_name("dx-linux.tar.gz"), Some(Format::TarGz));
    assert_eq!(Format::from_name("dx-windows.zip"), Some(Format::Zip));
    assert_eq!(Format::from_name("dx.tgz"), None);
}

fn refused_name(name: &str, reason: &str) -> String {
    format!("archive member name {name:?} {reason}")
}

fn expect_refused(format: Format, archive: &Path) -> String {
    let dest = archive.with_extension("out");
    extract(archive, format, &dest, Limits::default())
        .expect_err("refused")
        .to_string()
}

#[test]
fn unsafe_names_are_refused() {
    for (name, reason) in [
        ("/etc/passwd", "must be relative"),
        ("a/../b", "must not contain '.' or '..'"),
        ("..", "must not contain '.' or '..'"),
        ("a\\b", "must use '/' separators"),
        ("a//b", "must not contain empty segments"),
        ("./a", "must not contain '.' or '..'"),
        ("C:x", "must not contain ':'"),
    ] {
        let dir = dx_test_scratch::tempdir("dx-archive-");
        let archive = dir.path().join("bad.zip");
        zip_file(&archive, &[(name, b"x", 0o644)]);
        assert_eq!(
            expect_refused(Format::Zip, &archive),
            refused_name(name, reason)
        );
    }
    let dir = dx_test_scratch::tempdir("dx-archive-");
    let archive = dir.path().join("bad.tar.gz");
    tar_gz(&archive, &[("../escape", b"x", 0o644)]);
    assert_eq!(
        expect_refused(Format::TarGz, &archive),
        refused_name("../escape", "must not contain '.' or '..'")
    );
    assert!(!dir.path().join("escape").exists());
}

#[test]
fn duplicates_are_refused_case_insensitively() {
    let dir = dx_test_scratch::tempdir("dx-archive-");
    let archive = dir.path().join("dup.tar.gz");
    tar_gz(&archive, &[("dx", b"1", 0o755), ("DX", b"2", 0o755)]);
    assert_eq!(
        expect_refused(Format::TarGz, &archive),
        "archive has duplicate member \"DX\""
    );
}

#[test]
fn absolute_names_are_refused_in_both_formats() {
    let dir = dx_test_scratch::tempdir("dx-archive-");
    let tar = dir.path().join("abs.tar.gz");
    tar_gz(&tar, &[("/dx-archive-abs", b"x", 0o644)]);
    assert_eq!(
        expect_refused(Format::TarGz, &tar),
        refused_name("/dx-archive-abs", "must be relative")
    );
    let zip = dir.path().join("abs.zip");
    zip_file(&zip, &[("/dx-archive-abs", b"x", 0o644)]);
    assert_eq!(
        expect_refused(Format::Zip, &zip),
        refused_name("/dx-archive-abs", "must be relative")
    );
}

#[test]
fn dot_dot_names_are_refused_in_both_formats() {
    for name in ["../escape", "lib/../../escape"] {
        let dir = dx_test_scratch::tempdir("dx-archive-");
        let tar = dir.path().join("up.tar.gz");
        tar_gz(&tar, &[(name, b"x", 0o644)]);
        let dot_dot = refused_name(name, "must not contain '.' or '..'");
        assert_eq!(expect_refused(Format::TarGz, &tar), dot_dot);
        let zip = dir.path().join("up.zip");
        zip_file(&zip, &[(name, b"x", 0o644)]);
        assert_eq!(expect_refused(Format::Zip, &zip), dot_dot);
        assert!(!dir.path().join("escape").exists(), "{name}");
    }
}

fn tar_entries(path: &Path, entries: &[TarEntry<'_>]) {
    let mut builder = tar::Builder::new(Vec::new());
    for &(name, kind, link, data, mode) in entries {
        let mut header = tar::Header::new_gnu();
        header.set_entry_type(kind);
        header.set_size(u64::try_from(data.len()).expect("length"));
        header.set_mode(mode);
        if link.is_empty() {
            builder
                .append_data(&mut header, name, data)
                .expect("append");
        } else {
            header.set_link_name_literal(link).expect("link name");
            builder
                .append_data(&mut header, name, io::empty())
                .expect("append link");
        }
    }
    write_gz(path, &builder.into_inner().expect("tar"));
}

fn unix_options() -> SimpleFileOptions {
    SimpleFileOptions::default().system(zip::System::Unix)
}

fn zip_entries(path: &Path, entries: &[ZipEntry<'_>]) {
    let mut writer = zip::ZipWriter::new(io::Cursor::new(Vec::new()));
    for entry in entries {
        match *entry {
            ZipEntry::File(name, data, mode) => {
                let options = unix_options().unix_permissions(mode);
                writer.start_file(name, options).expect("start");
                writer.write_all(data).expect("data");
            }
            ZipEntry::Dir(name) => writer.add_directory(name, unix_options()).expect("dir"),
            ZipEntry::Link(name, target) => writer
                .add_symlink(name, target, unix_options())
                .expect("symlink"),
        }
    }
    fs::write(path, writer.finish().expect("zip").into_inner()).expect("write");
}

#[test]
fn hardlinks_and_devices_are_refused() {
    let dir = dx_test_scratch::tempdir("dx-archive-");
    for (kind, link) in [
        (tar::EntryType::Link, "/etc/passwd"),
        (tar::EntryType::Link, "other"),
        (tar::EntryType::Char, ""),
        (tar::EntryType::Fifo, ""),
    ] {
        let archive = dir.path().join(format!("{kind:?}.tar.gz"));
        tar_entries(&archive, &[("entry", kind, link, b"", 0o644)]);
        assert_eq!(
            expect_refused(Format::TarGz, &archive),
            "archive member \"entry\" is not a regular file, directory or symlink",
            "{kind:?}"
        );
    }
}

#[test]
fn directories_and_inner_symlinks_are_extracted_in_both_formats() {
    let dir = dx_test_scratch::tempdir("dx-archive-");
    let tar = dir.path().join("tree.tar.gz");
    tar_entries(
        &tar,
        &[
            ("pkg/", tar::EntryType::Directory, "", b"", 0o755),
            ("pkg/bin/", tar::EntryType::Directory, "", b"", 0o755),
            (
                "pkg/lib/tool",
                tar::EntryType::Regular,
                "",
                b"tool body\n",
                0o755,
            ),
            (
                "pkg/bin/tool",
                tar::EntryType::Symlink,
                "../lib/tool",
                b"",
                0o777,
            ),
            ("pkg/current", tar::EntryType::Symlink, ".", b"", 0o777),
            ("pkg/empty/", tar::EntryType::Directory, "", b"", 0o755),
        ],
    );
    let zip = dir.path().join("tree.zip");
    zip_entries(
        &zip,
        &[
            ZipEntry::Dir("pkg/"),
            ZipEntry::Dir("pkg/bin/"),
            ZipEntry::File("pkg/lib/tool", b"tool body\n", 0o755),
            ZipEntry::Link("pkg/bin/tool", "../lib/tool"),
            ZipEntry::Link("pkg/current", "."),
            ZipEntry::Dir("pkg/empty/"),
        ],
    );
    for (format, archive) in [(Format::TarGz, &tar), (Format::Zip, &zip)] {
        let dest = dir.path().join(format!("out{}", format.suffix()));
        let members = extract(archive, format, &dest, Limits::default()).expect("extract");
        assert_eq!(
            members,
            [Member {
                executable: true,
                name: "pkg/lib/tool".to_owned(),
                size: 10,
            }],
            "{format:?}"
        );
        assert!(dest.join("pkg/empty").is_dir(), "{format:?}");
        let link = dest.join("pkg/bin/tool");
        #[cfg(unix)]
        assert!(
            fs::symlink_metadata(&link)
                .expect("link")
                .file_type()
                .is_symlink(),
            "{format:?}"
        );
        assert_eq!(fs::read(&link).expect("read"), b"tool body\n");
        assert!(dest.join("pkg/current").is_dir(), "{format:?}");
        assert_eq!(
            fs::read(dest.join("pkg/current/lib/tool")).expect("read"),
            b"tool body\n"
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let mode = fs::metadata(&link).expect("meta").permissions().mode();
            assert_eq!(mode & 0o777, 0o755, "{format:?}");
        }
    }
}

#[test]
fn links_to_links_resolve_before_any_is_created() {
    let dir = dx_test_scratch::tempdir("dx-archive-");
    let tar = dir.path().join("chain.tar.gz");
    tar_entries(
        &tar,
        &[
            (
                "top",
                tar::EntryType::Symlink,
                "pkg/current/inc",
                b"",
                0o777,
            ),
            ("pkg/current", tar::EntryType::Symlink, ".", b"", 0o777),
            (
                "pkg/inc",
                tar::EntryType::Symlink,
                "../src/include",
                b"",
                0o777,
            ),
            ("src/include/a.h", tar::EntryType::Regular, "", b"a", 0o644),
            ("loop", tar::EntryType::Symlink, "loop", b"", 0o777),
        ],
    );
    let dest = dir.path().join("out");
    let keep = |_: &str| true;
    let mut run = Extraction::new(&dest, &keep, Limits::default());
    for (name, target) in [
        ("top", "pkg/current/inc"),
        ("pkg/current", "."),
        ("pkg/inc", "../src/include"),
        ("loop", "loop"),
    ] {
        run.add(
            name.to_owned(),
            Kind::Symlink {
                target: target.to_owned(),
            },
            &mut io::empty(),
        )
        .expect("add");
    }
    assert_eq!(
        run.resolve("top", "pkg/current/inc").as_deref(),
        Some("src/include")
    );
    assert_eq!(run.resolve("loop", "loop"), None);
    let out = dir.path().join("chain");
    drop(extract(&tar, Format::TarGz, &out, Limits::default()).expect("extract"));
    assert_eq!(fs::read(out.join("top/a.h")).expect("read"), b"a");
}

#[test]
fn pax_global_headers_are_skipped() {
    let dir = dx_test_scratch::tempdir("dx-archive-");
    let archive = dir.path().join("git.tar.gz");
    tar_entries(
        &archive,
        &[
            (
                "pax_global_header",
                tar::EntryType::XGlobalHeader,
                "",
                b"52 comment=0123456789abcdef0123456789abcdef01234567\n",
                0o666,
            ),
            ("repo/README", tar::EntryType::Regular, "", b"hi", 0o644),
        ],
    );
    let dest = dir.path().join("out");
    let members = extract(&archive, Format::TarGz, &dest, Limits::default()).expect("extract");
    assert_eq!(members.len(), 1);
    assert!(!dest.join("pax_global_header").exists());
}

#[test]
fn escaping_symlink_targets_are_named() {
    for &(name, target) in ESCAPING_LINKS {
        assert!(
            link_target_error(name, target).is_some(),
            "{name} -> {target} must be refused"
        );
    }
    for (name, target) in [
        ("link", "."),
        ("link", "./a/b"),
        ("a/link", ".."),
        ("a/b/link", "../../c/d"),
        ("a/link", "../a/./b/"),
    ] {
        assert!(
            link_target_error(name, target).is_none(),
            "{name} -> {target} must be accepted"
        );
    }
}

#[test]
fn escaping_symlinks_are_refused_in_both_formats() {
    for &(name, target) in ESCAPING_LINKS {
        let dir = dx_test_scratch::tempdir("dx-archive-");
        let tar = dir.path().join("link.tar.gz");
        tar_entries(&tar, &[(name, tar::EntryType::Symlink, target, b"", 0o777)]);
        let zip = dir.path().join("link.zip");
        zip_entries(&zip, &[ZipEntry::Link(name, target)]);
        for (format, archive) in [(Format::TarGz, &tar), (Format::Zip, &zip)] {
            assert_eq!(
                expect_refused(format, archive),
                format!(
                    "archive symlink {name:?} -> {target:?} points outside the extraction target"
                ),
                "{format:?}"
            );
            assert!(
                fs::symlink_metadata(archive.with_extension("out").join(name)).is_err(),
                "{format:?} {name} -> {target} was created"
            );
        }
    }
}

#[test]
fn members_below_a_symlink_are_refused_in_both_formats() {
    let dir = dx_test_scratch::tempdir("dx-archive-");
    let tar = dir.path().join("through.tar.gz");
    tar_entries(
        &tar,
        &[
            ("sub/", tar::EntryType::Directory, "", b"", 0o755),
            ("link", tar::EntryType::Symlink, "sub", b"", 0o777),
            ("link/file", tar::EntryType::Regular, "", b"x", 0o644),
        ],
    );
    let zip = dir.path().join("through.zip");
    zip_entries(
        &zip,
        &[
            ZipEntry::Dir("sub/"),
            ZipEntry::Link("link", "sub"),
            ZipEntry::File("link/file", b"x", 0o644),
        ],
    );
    for (format, archive) in [(Format::TarGz, &tar), (Format::Zip, &zip)] {
        assert_eq!(
            expect_refused(format, archive),
            "archive member \"link/file\" lies below an archive symlink",
            "{format:?}"
        );
        assert!(!archive.with_extension("out").join("sub/file").exists());
    }
}

#[test]
fn caps_are_enforced() {
    let dir = dx_test_scratch::tempdir("dx-archive-");
    let archive = dir.path().join("big.tar.gz");
    tar_gz(
        &archive,
        &[("a", &[0u8; 64], 0o644), ("b", &[0u8; 64], 0o644)],
    );
    let small = |limits: Limits, out: &str| {
        extract(&archive, Format::TarGz, &dir.path().join(out), limits)
            .expect_err("capped")
            .to_string()
    };
    let entry_cap = Limits {
        max_entry_bytes: 10,
        ..Limits::default()
    };
    assert_eq!(
        small(entry_cap, "o1"),
        "archive member \"a\" exceeds the extraction size cap"
    );
    let total_cap = Limits {
        max_total_bytes: 100,
        ..Limits::default()
    };
    assert_eq!(
        small(total_cap, "o2"),
        "archive member \"b\" exceeds the extraction size cap"
    );
    let count_cap = Limits {
        max_entries: 1,
        ..Limits::default()
    };
    assert_eq!(small(count_cap, "o3"), "archive has more than 1 entries");
}

#[test]
fn a_compressed_tar_is_capped_on_everything_it_unpacks_to() {
    let dir = dx_test_scratch::tempdir("dx-archive-");
    let limits = Limits {
        max_entries: 4,
        max_total_bytes: 1024,
        ..Limits::default()
    };
    let filler = vec![b'a'; 1 << 16];
    let small = plain_tar(&[("x", b"x", 0o644)]);
    let long_name = raw_tar(&[
        ("long", tar::EntryType::GNULongName, "", &filler),
        ("x", tar::EntryType::Regular, "", b"x"),
    ]);
    let skipped_member = plain_tar(&[("big", &filler, 0o644)]);
    let after_the_end = [small.as_slice(), &vec![0; 1 << 16]].concat();
    let read = |case: &str, tar: &[u8]| {
        let archive = dir.path().join(format!("{case}.tar.gz"));
        write_gz(&archive, tar);
        let file = File::open(&archive).expect("open");
        let visited = visit(file, Format::TarGz, limits, |_, _, _| Ok(()));
        let dest = dir.path().join(case);
        let extracted = extract_matching(&archive, Format::TarGz, &dest, limits, |_| false);
        [visited, extracted.map(drop)].map(|result| result.map_err(|error| error.to_string()))
    };
    assert_eq!(read("small", &small), [Ok(()), Ok(())]);
    for (case, tar) in [
        ("long_name", long_name),
        ("skipped_member", skipped_member),
        ("after_the_end", after_the_end),
    ] {
        let refused = || Err("archive unpacks to more than 5120 bytes".to_owned());
        assert_eq!(read(case, &tar), [refused(), refused()], "{case}");
    }
}

#[test]
fn magic_must_match_the_format() {
    let dir = dx_test_scratch::tempdir("dx-archive-");
    let archive = dir.path().join("dx.zip");
    tar_gz(&archive, MEMBERS);
    assert_eq!(
        expect_refused(Format::Zip, &archive),
        format!("{} does not look like a .zip archive", archive.display())
    );
    let empty = dir.path().join("empty.tar.gz");
    fs::write(&empty, b"").expect("write");
    assert_eq!(
        expect_refused(Format::TarGz, &empty),
        format!("{} does not look like a .tar.gz archive", empty.display())
    );
}

#[test]
fn destination_must_be_new_or_empty() {
    let dir = dx_test_scratch::tempdir("dx-archive-");
    let archive = dir.path().join("dx.tar.gz");
    tar_gz(&archive, MEMBERS);
    let dest: PathBuf = dir.path().join("dest");
    fs::create_dir_all(&dest).expect("dest");
    fs::write(dest.join("keep"), b"keep").expect("keep");
    let error = extract(&archive, Format::TarGz, &dest, Limits::default()).expect_err("busy");
    assert_eq!(
        error.to_string(),
        format!("extraction target {} is not empty", dest.display())
    );
    let file_dest = dir.path().join("file");
    fs::write(&file_dest, b"").expect("file");
    let file_error =
        extract(&archive, Format::TarGz, &file_dest, Limits::default()).expect_err("file");
    assert_eq!(
        file_error.to_string(),
        format!(
            "extraction target {} is not a directory",
            file_dest.display()
        )
    );
    let empty = dir.path().join("empty");
    fs::create_dir_all(&empty).expect("empty");
    drop(extract(&archive, Format::TarGz, &empty, Limits::default()).expect("empty dir works"));
}

#[test]
fn zip_names_lists_the_central_directory_in_order() {
    let dir = dx_test_scratch::tempdir("dx-archive-");
    let archive = dir.path().join("dx.zip");
    zip_entries(
        &archive,
        &[
            ZipEntry::Dir("pkg/"),
            ZipEntry::File("pkg/a.txt", b"a", 0o644),
            ZipEntry::Link("pkg/link", "a.txt"),
        ],
    );
    let names = zip_names(File::open(&archive).expect("open")).expect("names");
    assert_eq!(names, ["pkg/", "pkg/a.txt", "pkg/link"]);
    let error = zip_names(io::Cursor::new(b"not a zip")).expect_err("not a zip");
    assert!(error.to_string().starts_with("zip: "), "{error}");
}

fn written(format: Format, build: impl FnOnce(&mut dyn FnMut(&str, &[u8], u32))) -> Vec<u8> {
    match format {
        Format::Tar => {
            let mut writer = TarWriter::new();
            build(&mut |name, data, mode| writer.add_file(name, data, mode).expect("add"));
            writer.finish_tar().expect("finish")
        }
        Format::TarBz2 => {
            use std::io::Write as _;
            let mut encoder =
                bzip2::write::BzEncoder::new(Vec::new(), bzip2::Compression::default());
            encoder
                .write_all(&written(Format::Tar, build))
                .expect("compress");
            encoder.finish().expect("finish")
        }
        Format::TarGz => {
            let mut writer = TarWriter::new();
            build(&mut |name, data, mode| writer.add_file(name, data, mode).expect("add"));
            writer.finish().expect("finish")
        }
        Format::Zip => {
            let mut writer = ZipWriter::new();
            build(&mut |name, data, mode| writer.add_file(name, data, mode).expect("add"));
            writer.finish().expect("finish")
        }
    }
}

fn write_members(path: &Path, format: Format, members: &[RawMember<'_>]) {
    let bytes = written(format, |add| {
        for &(name, data, mode) in members {
            add(name, data, mode);
        }
    });
    fs::write(path, bytes).expect("write");
}

#[test]
fn tar_writer_round_trips() {
    round_trip(Format::TarGz, |path, members| {
        write_members(path, Format::TarGz, members);
    });
}

#[test]
fn a_bzip2_tar_unpacks() {
    round_trip(Format::TarBz2, |path, members| {
        write_members(path, Format::TarBz2, members);
    });
}

#[test]
fn a_compressed_archive_is_known_by_its_first_bytes() {
    for format in [Format::TarBz2, Format::TarGz, Format::Zip] {
        let bytes = written(format, |add| add("a", b"a", 0o644));
        assert_eq!(Format::from_magic(&bytes), Some(format));
        let mut names = Vec::new();
        visit(
            io::Cursor::new(&bytes),
            format,
            Limits::default(),
            |name, _, _| {
                names.push(name.to_owned());
                Ok(())
            },
        )
        .expect("visit");
        assert_eq!(names, ["a"]);
    }
    assert_eq!(Format::from_magic(b"Not found"), None);
}

#[test]
fn zip_writer_round_trips() {
    round_trip(Format::Zip, |path, members| {
        write_members(path, Format::Zip, members);
    });
}

fn pinned_long_name() -> String {
    format!("{}/{}", "p".repeat(120), "n".repeat(90))
}

#[test]
fn writers_keep_release_archive_contents() {
    let long = pinned_long_name();
    let members: Vec<RawMember<'_>> = PINNED
        .iter()
        .copied()
        .chain([(long.as_str(), b"deep\n".as_slice(), 0o600)])
        .collect();
    let write = |format| {
        written(format, |add| {
            for &(name, data, mode) in &members {
                add(name, data, mode);
            }
        })
    };

    let tar = write(Format::Tar);
    assert_eq!(
        dx_digest::sha256_hex(&tar),
        "2a72c4c1cef75dbb5fb4f4783865493b4b9d6061f7200a0276e3d917d9672ce8"
    );
    let tar_gz = write(Format::TarGz);
    assert_eq!(gunzip(tar_gz.as_slice(), 1 << 20).expect("gunzip"), tar);
    assert_eq!(write(Format::TarGz), tar_gz);

    let zipped = write(Format::Zip);
    assert_eq!(write(Format::Zip), zipped);
    let mut archive = zip::ZipArchive::new(io::Cursor::new(zipped)).expect("open zip");
    assert_eq!(archive.len(), members.len());
    for (index, &(name, data, mode)) in members.iter().enumerate() {
        let mut entry = archive.by_index(index).expect("entry");
        assert_eq!(entry.name().expect("name"), name);
        assert_eq!(entry.unix_mode(), Some(0o100_000 | mode), "{name}");
        let mut content = Vec::new();
        let _read = entry.read_to_end(&mut content).expect("read");
        assert_eq!(content, data, "{name}");
    }
}

#[test]
fn every_host_compresses_to_the_same_bytes() {
    let text: Vec<u8> = (0..50_000_u32)
        .flat_map(|line| {
            let modulus = if line < 20_000 { 4_093 } else { 65_521 };
            format!("{}\n", line.wrapping_mul(line) % modulus).into_bytes()
        })
        .collect();
    let digests = [Format::TarGz, Format::Zip].map(|format| {
        let bytes = written(format, |add| add("data.txt", &text, 0o644));
        dx_digest::sha256_hex(&bytes)
    });
    assert_eq!(
        digests,
        [
            "dc3fed164ccac23d5b415fdaea20b6b6e3b70d766e63df3634214b1fd7ede591",
            "f97540c519e12756783d4d408ed667d6c03469fa94e333fc2b9e31c6fd05aab0",
        ]
    );
}

#[test]
fn gzip_header_has_no_name_or_time() {
    let bytes = TarWriter::new().finish().expect("finish");
    let header = bytes.get(..10).expect("header");
    assert_eq!(header, [0x1f, 0x8b, 8, 0, 0, 0, 0, 0, 2, 255]);
    assert_eq!(gzip(b"x").expect("gzip").get(..10), Some(header));
}

#[test]
fn tar_writer_pads_to_a_whole_record() {
    let mut writer = TarWriter::new();
    writer.add_file("a", b"a", 0o644).expect("add");
    assert_eq!(writer.finish_tar().expect("tar").len(), 20 * 512);
}

#[test]
fn writers_refuse_unsafe_and_duplicate_names() {
    let mut tar = TarWriter::new();
    let mut zip = ZipWriter::new();
    for name in ["../x", "/x", "a\\b", "a//b", "c:x", "a/./b"] {
        assert!(tar.add_file(name, b"", 0o644).is_err(), "{name}");
        assert!(zip.add_file(name, b"", 0o644).is_err(), "{name}");
    }
    tar.add_file("a", b"", 0o644).expect("first");
    zip.add_file("a", b"", 0o644).expect("first");
    assert!(tar.add_dir("a", 0o755).is_err());
    assert!(zip.add_dir("a", 0o755).is_err());
    assert!(tar.add_symlink("l", "../../etc").is_err());
    assert!(zip.add_symlink("l", "/etc").is_err());
    let long = format!("{}/x", "p".repeat(200));
    assert!(tar.add_file(&long, b"", 0o644).is_err());
}

#[test]
fn zip_writer_deflates_unix_members_at_the_dos_epoch() {
    let mut writer = ZipWriter::new();
    writer
        .add_file("NOTICE", b"notice\n", 0o644)
        .expect("notice");
    writer.add_file("dx.exe", b"MZ app\n", 0o755).expect("exe");
    let bytes = writer.finish().expect("zip");
    let mut archive = zip::ZipArchive::new(io::Cursor::new(bytes)).expect("open zip");
    assert_eq!(archive.len(), 2);
    for index in 0..archive.len() {
        let entry = archive.by_index(index).expect("entry");
        assert_eq!(entry.compression(), zip::CompressionMethod::Deflated);
        assert_eq!(entry.system(), zip::System::Unix);
        let stamp = entry.last_modified().expect("time");
        assert_eq!((stamp.year(), stamp.month(), stamp.day()), (1980, 1, 1));
    }
}

#[test]
fn writers_add_dirs_and_inner_symlinks() {
    let dir = dx_test_scratch::tempdir("dx-archive-");
    let mut tar = TarWriter::new();
    let mut zip = ZipWriter::new();
    tar.add_dir("d", 0o755).expect("dir");
    zip.add_dir("d", 0o755).expect("dir");
    tar.add_file("d/f", b"f", 0o644).expect("file");
    zip.add_file("d/f", b"f", 0o644).expect("file");
    tar.add_symlink("l", "d/f").expect("link");
    zip.add_symlink("l", "d/f").expect("link");
    for (format, bytes) in [
        (Format::TarGz, tar.finish().expect("tar")),
        (Format::Zip, zip.finish().expect("zip")),
    ] {
        let dest = dir.path().join(format.suffix().trim_start_matches('.'));
        drop(extract_bytes(&bytes, format, &dest, Limits::default()).expect("extract"));
        assert!(dest.join("d").is_dir());
        assert_eq!(fs::read(dest.join("d/f")).expect("read"), b"f");
        assert_eq!(fs::read(dest.join("l")).expect("read link"), b"f");
    }
}

#[test]
fn tar_header_matches_python_ustar() {
    let mut writer = TarWriter::new();
    writer
        .add_file("hello", b"hello world\n", 0o755)
        .expect("add");
    let tar = writer.finish_tar().expect("tar");
    let bytes = tar.get(..512).expect("header");
    assert_eq!(bytes.get(0..6), Some(&b"hello\0"[..]));
    assert!(
        bytes
            .get(6..100)
            .expect("name")
            .iter()
            .all(|byte| *byte == 0)
    );
    assert_eq!(bytes.get(100..108), Some(&b"0000755\0"[..]));
    assert_eq!(bytes.get(108..116), Some(&b"0000000\0"[..]));
    assert_eq!(bytes.get(116..124), Some(&b"0000000\0"[..]));
    assert_eq!(bytes.get(124..136), Some(&b"00000000014\0"[..]));
    assert_eq!(bytes.get(136..148), Some(&b"00000000000\0"[..]));
    assert_eq!(bytes.get(148..156), Some(&b"006771\0 "[..]));
    assert_eq!(bytes.get(156), Some(&b'0'));
    assert!(
        bytes
            .get(157..257)
            .expect("link")
            .iter()
            .all(|byte| *byte == 0)
    );
    assert_eq!(bytes.get(257..265), Some(&b"ustar\x0000"[..]));
    assert!(
        bytes
            .get(265..512)
            .expect("rest")
            .iter()
            .all(|byte| *byte == 0)
    );
    assert_eq!(tar.get(512..524), Some(&b"hello world\n"[..]));
    let mut big = TarWriter::new();
    big.add_file("f", &[b'x'; 10240], 0o644).expect("add");
    assert_eq!(big.finish_tar().expect("tar").len(), 2 * 20 * 512);
}

#[test]
fn ustar_boundaries() {
    let tail = "n".repeat(100);
    let prefix = "p".repeat(155);
    assert!(fits_ustar(&"n".repeat(100)));
    assert!(!fits_ustar(&"n".repeat(101)));
    assert!(fits_ustar(&format!("{prefix}/{tail}")));
    assert!(!fits_ustar(&format!("{prefix}p/{tail}")));
    assert!(!fits_ustar(&format!("{prefix}/{tail}n")));
    assert!(!fits_ustar(&"n".repeat(300)));
    let wide = "\u{e9}".repeat(60);
    assert!(!fits_ustar(&wide));
    assert!(fits_ustar(&format!("{wide}/x")));
    let mut writer = TarWriter::new();
    for name in ["", "a\0b", &"n".repeat(101), &"n".repeat(300)] {
        assert!(writer.add_file(name, b"", 0o644).is_err(), "{name:?}");
    }
}

fn plain_tar(members: &[(&str, &[u8], u32)]) -> Vec<u8> {
    let mut builder = tar::Builder::new(Vec::new());
    for &(name, data, mode) in members {
        let mut header = tar::Header::new_ustar();
        header.as_mut_bytes()[..name.len()].copy_from_slice(name.as_bytes());
        header.set_size(u64::try_from(data.len()).expect("length"));
        header.set_mode(mode);
        header.set_entry_type(tar::EntryType::Regular);
        header.set_cksum();
        builder.append(&header, data).expect("append");
    }
    builder.into_inner().expect("tar")
}

fn visit_all(format: Format, bytes: &[u8], limits: Limits) -> io::Result<Vec<(String, Vec<u8>)>> {
    let mut seen = Vec::new();
    visit(
        io::Cursor::new(bytes),
        format,
        limits,
        |name, kind, body| {
            if kind != EntryKind::File {
                return Err(io::Error::other(format!("unexpected entry kind {kind:?}")));
            }
            let mut data = Vec::new();
            let _read = body.read_to_end(&mut data)?;
            seen.push((name.to_owned(), data));
            Ok(())
        },
    )?;
    Ok(seen)
}

#[test]
fn visit_reads_every_format_and_keeps_repeated_names() {
    let dir = dx_test_scratch::tempdir("dx-archive-");
    let members: &[RawMember<'_>] = &[("a/x", b"one", 0o644), ("a/x", b"two", 0o644)];
    let tar = plain_tar(members);
    let expected = vec![
        ("a/x".to_owned(), b"one".to_vec()),
        ("a/x".to_owned(), b"two".to_vec()),
    ];
    assert_eq!(
        visit_all(Format::Tar, &tar, Limits::default()).expect("tar"),
        expected
    );
    let mut streamed = Vec::new();
    visit_tar(tar.as_slice(), Limits::default(), |name, _, _| {
        streamed.push(name.to_owned());
        Ok(())
    })
    .expect("stream");
    assert_eq!(streamed, ["a/x", "a/x"]);
    let gz = dir.path().join("a.tar.gz");
    tar_gz(&gz, members);
    let gz_bytes = fs::read(&gz).expect("read");
    assert_eq!(
        visit_all(Format::TarGz, &gz_bytes, Limits::default()).expect("gz"),
        expected
    );
    let zip = dir.path().join("a.zip");
    zip_file(&zip, &[("a/x", b"one", 0o644)]);
    let zip_bytes = fs::read(&zip).expect("read");
    assert_eq!(
        visit_all(Format::Zip, &zip_bytes, Limits::default()).expect("zip"),
        [("a/x".to_owned(), b"one".to_vec())]
    );
    assert_eq!(Format::from_name("01-index.tar"), Some(Format::Tar));
}

#[test]
fn visit_refuses_unsafe_names_and_oversized_bodies() {
    let tar = plain_tar(&[("../x", b"x", 0o644)]);
    let error = visit_all(Format::Tar, &tar, Limits::default()).expect_err("dot dot");
    assert_eq!(
        error.to_string(),
        refused_name("../x", "must not contain '.' or '..'")
    );
    let big_tar = plain_tar(&[("x", b"12345", 0o644)]);
    let entry_limits = Limits {
        max_entry_bytes: 4,
        ..Limits::default()
    };
    let oversized_error = visit_all(Format::Tar, &big_tar, entry_limits).expect_err("oversized");
    assert_eq!(
        oversized_error.to_string(),
        "archive member \"x\" exceeds the read size cap"
    );
    let pair_tar = plain_tar(&[("x", b"12", 0o644), ("y", b"34", 0o644)]);
    let total_limits = Limits {
        max_total_bytes: 3,
        ..Limits::default()
    };
    drop(visit_all(Format::Tar, &pair_tar, total_limits).expect_err("total cap"));
    let count_limits = Limits {
        max_entries: 1,
        ..Limits::default()
    };
    drop(visit_all(Format::Tar, &pair_tar, count_limits).expect_err("entry cap"));
}

#[test]
fn gunzip_caps_the_output() {
    let mut encoder = GzEncoder::new(Vec::new(), flate2::Compression::fast());
    encoder.write_all(b"12345").expect("gz");
    let gz = encoder.finish().expect("gz");
    assert_eq!(gunzip(gz.as_slice(), 5).expect("fits"), b"12345");
    drop(gunzip(gz.as_slice(), 4).expect_err("over the cap"));
}

fn visit_modes(format: Format, bytes: &[u8]) -> io::Result<Vec<(String, EntryKind, Option<u32>)>> {
    let mut seen = Vec::new();
    visit_entries(
        io::Cursor::new(bytes),
        format,
        Limits::default(),
        |entry, _| {
            seen.push((entry.name.to_owned(), entry.kind, entry.mode));
            Ok(())
        },
    )?;
    Ok(seen)
}

#[test]
fn visit_entries_reports_modes() {
    for format in [Format::Tar, Format::TarGz, Format::Zip] {
        let bytes = written(format, |add| {
            add("bin/run", b"#!", 0o755);
            add("doc.txt", b"text", 0o644);
        });
        assert_eq!(
            visit_modes(format, &bytes).expect("visit"),
            [
                ("bin/run".to_owned(), EntryKind::File, Some(0o755)),
                ("doc.txt".to_owned(), EntryKind::File, Some(0o644)),
            ],
            "{format:?}"
        );
    }
    let mut writer = zip::ZipWriter::new(io::Cursor::new(Vec::new()));
    writer
        .start_file("x", SimpleFileOptions::default().system(zip::System::Dos))
        .expect("start");
    let dos = writer.finish().expect("finish").into_inner();
    assert_eq!(
        visit_modes(Format::Zip, &dos).expect("visit"),
        [("x".to_owned(), EntryKind::File, None)]
    );
}

#[test]
fn tar_stream_matches_tar_writer() {
    let long = pinned_long_name();
    let block = vec![7u8; 512];
    let large = vec![9u8; 3 * 20 * 512 + 1];
    let members: Vec<RawMember<'_>> = vec![
        ("bin/tool", b"tool body\n", 0o755),
        ("empty", b"", 0o644),
        ("block", &block, 0o600),
        ("large", &large, 0o644),
        (&long, b"x", 0o644),
    ];
    let mut writer = TarWriter::new();
    let mut stream = TarStream::new(Vec::new());
    for &(name, data, mode) in &members {
        writer.add_file(name, data, mode).expect("add");
        stream
            .add_file_from(
                name,
                u64::try_from(data.len()).expect("length"),
                &mut io::Cursor::new(data),
                mode,
            )
            .expect("stream");
    }
    let streamed = stream.finish().expect("finish");
    assert_eq!(streamed, writer.finish_tar().expect("finish_tar"));
    assert_eq!(
        TarStream::new(Vec::new()).finish().expect("empty"),
        TarWriter::new().finish_tar().expect("empty")
    );
}

#[test]
fn visit_entries_refuses_a_cut_gzip_trailer() {
    let whole = written(Format::TarGz, |add| add("x", &[7u8; 4096], 0o644));
    drop(visit_modes(Format::TarGz, &whole).expect("whole"));
    let cut = whole.get(..whole.len() - 4).expect("cut");
    drop(visit_modes(Format::TarGz, cut).expect_err("cut"));
}

#[test]
fn a_cut_archive_never_gives_a_short_member() {
    const SPACED: &[RawMember<'_>] = &[
        ("dir a/\u{3b3}.txt", &[b'x'; 700], 0o644),
        ("tool", b"tool data", 0o755),
    ];
    let whole: Vec<(String, Vec<u8>)> = SPACED
        .iter()
        .map(|&(name, data, _)| (name.to_owned(), data.to_vec()))
        .collect();
    for format in [Format::Tar, Format::TarGz, Format::Zip] {
        let bytes = written(format, |add| {
            for &(name, data, mode) in SPACED {
                add(name, data, mode);
            }
        });
        assert_eq!(
            visit_all(format, &bytes, Limits::default()).expect("whole"),
            whole,
            "{format:?}"
        );
        for end in 0..bytes.len() {
            let Ok(seen) = visit_all(format, &bytes[..end], Limits::default()) else {
                continue;
            };
            assert_eq!(format, Format::Tar, "accepted {end} of {}", bytes.len());
            assert!(whole.starts_with(&seen), "{end} of {}", bytes.len());
        }
    }
}

#[test]
fn tar_stream_refuses_a_reader_of_the_wrong_size() {
    for (size, data) in [(5u64, &b"abc"[..]), (2, &b"abc"[..])] {
        let mut stream = TarStream::new(Vec::new());
        let error = stream
            .add_file_from("a.txt", size, &mut io::Cursor::new(data), 0o644)
            .expect_err("wrong size");
        assert_eq!(error.kind(), io::ErrorKind::InvalidInput);
        assert_eq!(
            error.to_string(),
            format!("tar member \"a.txt\" did not yield exactly {size} bytes")
        );
    }
}

#[test]
fn tar_stream_checks_member_names() {
    let mut stream = TarStream::new(Vec::new());
    stream
        .add_file_from("a.txt", 0, &mut io::empty(), 0o644)
        .expect("first");
    for name in ["a.txt", "../evil", "/abs", &"n".repeat(101)] {
        let error = stream
            .add_file_from(name, 0, &mut io::empty(), 0o644)
            .expect_err(name);
        assert_eq!(error.kind(), io::ErrorKind::InvalidInput, "{name}");
    }
}

fn raw_tar(entries: &[(&str, tar::EntryType, &str, &[u8])]) -> Vec<u8> {
    let mut builder = tar::Builder::new(Vec::new());
    for &(name, kind, link, data) in entries {
        let mut header = tar::Header::new_ustar();
        header.as_mut_bytes()[..name.len()].copy_from_slice(name.as_bytes());
        header.set_entry_type(kind);
        header.set_size(u64::try_from(data.len()).expect("length"));
        header.set_mode(0o644);
        header.as_mut_bytes()[157..157usize.saturating_add(link.len())]
            .copy_from_slice(link.as_bytes());
        header.set_cksum();
        builder.append(&header, data).expect("append");
    }
    builder.into_inner().expect("tar")
}

fn visit_tar_all(bytes: &[u8]) -> io::Result<Vec<Seen>> {
    let mut seen = Vec::new();
    visit_tar_entries(bytes, Limits::default(), |entry, body| {
        let mut data = Vec::new();
        let _read = body.read_to_end(&mut data)?;
        seen.push((
            entry.name.to_owned(),
            entry.kind,
            entry.link_target.map(str::to_owned),
            data,
        ));
        Ok(())
    })?;
    Ok(seen)
}

#[test]
fn a_decoded_layer_may_hold_names_that_only_linux_allows() {
    let name = "./var/lib/dpkg/info/libc6:amd64.list";
    let tar = raw_tar(&[(name, tar::EntryType::Regular, "", b"x")]);
    let _error = visit_tar_all(&tar).expect_err("not portable");
    let mut seen = Vec::new();
    visit_decoded_layer(tar.as_slice(), Limits::default(), |entry, _body| {
        seen.push(entry.name.to_owned());
        Ok(())
    })
    .expect("layer");
    assert_eq!(seen, ["var/lib/dpkg/info/libc6:amd64.list"]);
}

#[test]
fn visit_strips_dot_slash_and_skips_the_root_dir() {
    let tar = raw_tar(&[
        ("./", tar::EntryType::Directory, "", b""),
        (".", tar::EntryType::Directory, "", b""),
        ("./blobs/", tar::EntryType::Directory, "", b""),
        ("./index.json", tar::EntryType::Regular, "", b"{}"),
    ]);
    assert_eq!(
        visit_tar_all(&tar).expect("visit"),
        [
            ("blobs".to_owned(), EntryKind::Dir, None, Vec::new()),
            (
                "index.json".to_owned(),
                EntryKind::File,
                None,
                b"{}".to_vec()
            ),
        ]
    );
    let dir = dx_test_scratch::tempdir("dx-archive-");
    let gz = dir.path().join("a.tar.gz");
    write_gz(&gz, &tar);
    let gz_bytes = fs::read(&gz).expect("read");
    let mut names = Vec::new();
    visit(
        io::Cursor::new(gz_bytes),
        Format::TarGz,
        Limits::default(),
        |name, _, _| {
            names.push(name.to_owned());
            Ok(())
        },
    )
    .expect("gz");
    assert_eq!(names, ["blobs", "index.json"]);
    let escaping = raw_tar(&[("./../x", tar::EntryType::Regular, "", b"x")]);
    let error = visit_tar_all(&escaping).expect_err("escaping name");
    assert_eq!(
        error.to_string(),
        refused_name("../x", "must not contain '.' or '..'")
    );
}

#[test]
fn visit_reports_link_targets() {
    let tar = raw_tar(&[
        ("a/file", tar::EntryType::Regular, "", b"x"),
        ("a/soft", tar::EntryType::Symlink, "../b/c", b""),
        ("./hard", tar::EntryType::Link, "./a/file", b""),
    ]);
    assert_eq!(
        visit_tar_all(&tar).expect("visit"),
        [
            ("a/file".to_owned(), EntryKind::File, None, b"x".to_vec()),
            (
                "a/soft".to_owned(),
                EntryKind::Symlink,
                Some("../b/c".to_owned()),
                Vec::new()
            ),
            (
                "hard".to_owned(),
                EntryKind::HardLink,
                Some("./a/file".to_owned()),
                Vec::new()
            ),
        ]
    );
}

#[test]
fn extract_matching_writes_only_the_kept_members() {
    let dir = dx_test_scratch::tempdir("dx-archive-");
    let archive = dir.path().join("fat.zip");
    zip_file(
        &archive,
        &[
            ("META-INF/LICENSE", b"l", 0o644),
            ("META-INF/license/x.txt", b"x", 0o644),
            ("META-INF/semanticdb/a/A.scala.semanticdb", b"a", 0o644),
        ],
    );
    let dest = dir.path().join("out");
    let keep = |name: &str| name.starts_with("META-INF/semanticdb/");
    let members =
        extract_matching(&archive, Format::Zip, &dest, Limits::default(), keep).expect("extract");
    let names: Vec<&str> = members.iter().map(|member| member.name.as_str()).collect();
    assert_eq!(names, ["META-INF/semanticdb/a/A.scala.semanticdb"]);
    assert!(!dest.join("META-INF/LICENSE").exists());
    let count_cap = Limits {
        max_entries: 1,
        ..Limits::default()
    };
    drop(
        extract_matching(
            &archive,
            Format::Zip,
            &dir.path().join("o2"),
            count_cap,
            keep,
        )
        .expect("caps count kept members only"),
    );
}

#[test]
fn extract_matching_refuses_a_kept_dot_dot_member() {
    let dir = dx_test_scratch::tempdir("dx-archive-");
    let archive = dir.path().join("up.zip");
    zip_file(&archive, &[("keep/../../escape", b"x", 0o644)]);
    let error = extract_matching(
        &archive,
        Format::Zip,
        &dir.path().join("out"),
        Limits::default(),
        |name| name.starts_with("keep/"),
    )
    .expect_err("refused");
    assert_eq!(
        error.to_string(),
        refused_name("keep/../../escape", "must not contain '.' or '..'")
    );
    assert!(!dir.path().join("escape").exists());
}

#[test]
fn check_zip_reads_every_member_under_the_caps() {
    let dir = dx_test_scratch::tempdir("dx-archive-");
    let archive = dir.path().join("ok.zip");
    zip_entries(
        &archive,
        &[
            ZipEntry::Dir("pkg/"),
            ZipEntry::File("pkg/a.txt", &[7u8; 64], 0o644),
        ],
    );
    let open = || File::open(&archive).expect("open");
    check_zip(open(), Limits::default()).expect("intact");
    let entry_cap = Limits {
        max_entry_bytes: 10,
        ..Limits::default()
    };
    let error = check_zip(open(), entry_cap).expect_err("capped");
    assert_eq!(
        error.to_string(),
        "archive member \"pkg/a.txt\" exceeds the read size cap"
    );
    let count_cap = Limits {
        max_entries: 1,
        ..Limits::default()
    };
    let capped_error = check_zip(open(), count_cap).expect_err("capped");
    assert_eq!(capped_error.to_string(), "archive has more than 1 entries");
}

#[test]
fn check_zip_fails_on_a_crc_mismatch() {
    let mut writer = zip::ZipWriter::new(io::Cursor::new(Vec::new()));
    let stored = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    writer.start_file("a.txt", stored).expect("start");
    writer.write_all(b"payload bytes").expect("write");
    let mut bytes = writer.finish().expect("finish").into_inner();
    let at = bytes
        .windows(7)
        .position(|window| window == b"payload")
        .expect("payload");
    bytes[at] ^= 0xff;
    drop(check_zip(io::Cursor::new(bytes), Limits::default()).expect_err("corrupt"));
}

#[test]
fn check_zip_refuses_a_dot_dot_member() {
    let dir = dx_test_scratch::tempdir("dx-archive-");
    let archive = dir.path().join("up.zip");
    zip_file(&archive, &[("../escape", b"x", 0o644)]);
    let error =
        check_zip(File::open(&archive).expect("open"), Limits::default()).expect_err("refused");
    assert_eq!(
        error.to_string(),
        refused_name("../escape", "must not contain '.' or '..'")
    );
}

#[test]
fn format_names_ignore_case_and_accept_bare_suffixes() {
    for (name, format) in [
        ("A.TAR.GZ", Format::TarGz),
        ("a.Tar", Format::Tar),
        (".zip", Format::Zip),
        ("A.ZIP", Format::Zip),
        (".tar", Format::Tar),
    ] {
        assert_eq!(Format::from_name(name), Some(format), "{name}");
    }
    assert_eq!(Format::from_name("zip"), None);
}

#[test]
fn unlimited_caps_do_not_overflow() {
    let dir = dx_test_scratch::tempdir("dx-archive-");
    let archive = dir.path().join("a.tar.gz");
    tar_gz(&archive, &[("a", b"data", 0o644)]);
    let unlimited = Limits {
        max_entries: usize::MAX,
        max_entry_bytes: u64::MAX,
        max_total_bytes: u64::MAX,
    };
    let members =
        extract(&archive, Format::TarGz, &dir.path().join("out"), unlimited).expect("extract");
    assert_eq!(members.len(), 1);
    let zip = dir.path().join("a.zip");
    zip_file(&zip, &[("a", b"data", 0o644)]);
    let bytes = read_zip_member(&zip, "a", u64::MAX).expect("read");
    assert_eq!(bytes.as_deref(), Some(&b"data"[..]));
}

#[test]
fn extract_refuses_a_corrupt_gzip_trailer() {
    let dir = dx_test_scratch::tempdir("dx-archive-");
    let mut whole = written(Format::TarGz, |add| add("x", &[7u8; 4096], 0o644));
    let crc = whole.len() - 8;
    *whole.get_mut(crc).expect("crc byte") ^= 0xff;
    let error = extract_bytes(
        &whole,
        Format::TarGz,
        &dir.path().join("out"),
        Limits::default(),
    )
    .expect_err("corrupt trailer");
    assert_eq!(
        error.to_string(),
        "corrupt gzip stream does not have a matching checksum"
    );
}

#[test]
fn ustar_writers_refuse_sizes_the_header_cannot_hold() {
    let mut sink = Vec::new();
    let mut stream = TarStream::new(&mut sink);
    let error = stream
        .add_file_from("big", 1 << 33, &mut io::empty(), 0o644)
        .expect_err("too big");
    assert_eq!(error.kind(), io::ErrorKind::InvalidInput);
    assert_eq!(
        error.to_string(),
        "tar member \"big\" is 8589934592 bytes; a ustar header holds at most 8589934591"
    );
    drop(stream);
    assert_eq!(sink, Vec::<u8>::new());
}

#[test]
fn tar_writer_names_a_directory_that_does_not_fit() {
    let mut writer = TarWriter::new();
    let error = writer
        .add_dir(&"d".repeat(100), 0o755)
        .expect_err("too long with the slash");
    assert_eq!(error.kind(), io::ErrorKind::InvalidInput);
    assert_eq!(
        error.to_string(),
        format!(
            "tar member name {:?} must be at most 100 bytes, or split at a '/' into a prefix of at most 155 bytes and a name of at most 100 bytes",
            "d".repeat(100)
        )
    );
}

#[test]
fn extract_errors_name_the_member_and_archive() {
    let dir = dx_test_scratch::tempdir("dx-archive-");
    let archive = dir.path().join("clash.zip");
    zip_entries(
        &archive,
        &[
            ZipEntry::File("a", b"x", 0o644),
            ZipEntry::File("a/b", b"y", 0o644),
        ],
    );
    let below_file_error = extract(
        &archive,
        Format::Zip,
        &dir.path().join("out"),
        Limits::default(),
    )
    .expect_err("file below a file");
    assert_eq!(
        below_file_error
            .to_string()
            .split_once(": ")
            .map(|(what, _)| what),
        Some("write \"a/b\""),
        "{below_file_error}"
    );
    let missing = dir.path().join("missing.zip");
    let missing_error = extract(
        &missing,
        Format::Zip,
        &dir.path().join("o2"),
        Limits::default(),
    )
    .expect_err("missing");
    assert_eq!(missing_error.kind(), io::ErrorKind::NotFound);
    let not_found = File::open(&missing).expect_err("missing");
    let named = format!("{}: {not_found}", missing.display());
    assert_eq!(missing_error.to_string(), named);
    let member_error = read_zip_member(&missing, "a", 10).expect_err("missing");
    assert_eq!(member_error.to_string(), named);
}

#[test]
fn link_kind_avoids_symlinks_on_windows() {
    assert_eq!(link_kind(false, true), LinkKind::Symlink { dir: true });
    assert_eq!(link_kind(false, false), LinkKind::Symlink { dir: false });
    assert_eq!(link_kind(true, true), LinkKind::Junction);
    assert_eq!(link_kind(true, false), LinkKind::Copy);
}

#[test]
fn windows_links_become_junctions_and_copies_after_regular_entries() {
    let dir = dx_test_scratch::tempdir("dx-archive-");
    let dest = dir.path().join("out");
    let keep = |_: &str| true;
    let mut run = Extraction::new(&dest, &keep, Limits::default());
    run.windows = true;
    prepare_dest(&dest).expect("dest");
    let link = |target: &str| Kind::Symlink {
        target: target.to_owned(),
    };
    run.add("a/file".to_owned(), link("../b/real"), &mut io::empty())
        .expect("file link");
    run.add("a/dirlink".to_owned(), link("../b"), &mut io::empty())
        .expect("dir link");
    run.add(
        "a/dangling".to_owned(),
        link("../missing"),
        &mut io::empty(),
    )
    .expect("dangling link");
    run.add("b/".to_owned(), Kind::Dir, &mut io::empty())
        .expect("dir");
    run.add(
        "b/real".to_owned(),
        Kind::File { mode: None },
        &mut &b"body"[..],
    )
    .expect("file");
    run.create_links().expect("links");
    assert_eq!(fs::read(dest.join("a/file")).expect("read"), b"body");
    assert_eq!(
        fs::read(dest.join("a/dirlink/real")).expect("read"),
        b"body"
    );
    drop(fs::symlink_metadata(dest.join("a/dangling")).expect_err("dangling link is skipped"));
    assert_eq!(
        fs::read_link(dest.join("a/dirlink")).expect("target"),
        std::path::absolute(dest.join("b")).expect("absolute")
    );
    assert!(
        !fs::symlink_metadata(dest.join("a/file"))
            .expect("meta")
            .file_type()
            .is_symlink()
    );
}

#[test]
fn top_dir_is_the_only_directory_every_member_is_below() {
    let top = |names: &[&str]| {
        let owned: Vec<String> = names.iter().map(|name| (*name).to_owned()).collect();
        top_dir(&owned).map(str::to_owned)
    };
    assert_eq!(top(&["pkg/", "pkg/a", "pkg/b/c"]).as_deref(), Some("pkg"));
    assert_eq!(top(&["pkg/a", "other/b"]), None);
    assert_eq!(top(&["pkg/a", "README"]), None);
    assert_eq!(top(&["pkg", "pkg/a"]), None);
    assert_eq!(top(&[]), None);
}

fn gnu_tar(files: &[(&str, u32, &[u8])]) -> Vec<u8> {
    let mut tar = tar::Builder::new(Vec::new());
    for &(name, mode, data) in files {
        let mut header = tar::Header::new_gnu();
        header.set_size(u64::try_from(data.len()).expect("size"));
        header.set_mode(mode);
        header.set_uid(0);
        header.set_gid(0);
        tar.append_data(&mut header, name, data).expect("file");
    }
    let mut dir = tar::Header::new_gnu();
    dir.set_entry_type(tar::EntryType::Directory);
    dir.set_size(0);
    dir.set_mode(0o755);
    tar.append_data(&mut dir, "app/", io::empty()).expect("dir");
    let mut link = tar::Header::new_gnu();
    link.set_entry_type(tar::EntryType::Symlink);
    link.set_size(0);
    tar.append_link(&mut link, "app/alias", "lib.so")
        .expect("symlink");
    tar.into_inner().expect("tar")
}

#[test]
fn hardlink_duplicates_stores_one_copy_of_equal_files() {
    let long = format!("app/{}/libcopy.so", "deep".repeat(40));
    let original = format!("app/{}/lib.so.1", "deep".repeat(40));
    let tar = gnu_tar(&[
        (&original, 0o755, b"code"),
        (&long, 0o755, b"code"),
        ("app/lib.so", 0o755, b"code"),
        ("app/plain", 0o644, b"code"),
        ("app/empty", 0o755, b""),
        ("app/empty2", 0o755, b""),
    ]);
    let mut out = Vec::new();
    hardlink_duplicates(tar.as_slice(), &mut out).expect("dedupe");
    let file = |name: &str, body: &[u8]| (name.to_owned(), EntryKind::File, None, body.to_vec());
    let link = |name: &str| {
        let target = Some(original.clone());
        (name.to_owned(), EntryKind::HardLink, target, Vec::new())
    };
    assert_eq!(
        visit_tar_all(&out).expect("visit"),
        [
            file(&original, b"code"),
            link(&long),
            link("app/lib.so"),
            file("app/plain", b"code"),
            file("app/empty", b""),
            file("app/empty2", b""),
            ("app".to_owned(), EntryKind::Dir, None, Vec::new()),
            (
                "app/alias".to_owned(),
                EntryKind::Symlink,
                Some("lib.so".to_owned()),
                Vec::new()
            ),
        ]
    );
}

#[test]
fn hardlink_duplicates_refuses_a_repeated_name() {
    let tar = gnu_tar(&[("a", 0o644, b"x"), ("a", 0o644, b"y")]);
    let error = hardlink_duplicates(tar.as_slice(), Vec::new()).expect_err("repeated");
    assert_eq!(error.to_string(), "tar holds a twice");
}
