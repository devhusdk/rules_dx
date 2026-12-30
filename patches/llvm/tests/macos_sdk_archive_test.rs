#[cfg(test)]
mod tests {
    use dx_nested_core::Case;
    use flate2::Compression;
    use flate2::write::ZlibEncoder;
    use lzma_rust2::{XzOptions, XzWriter};
    use std::collections::BTreeSet;
    use std::fs;
    use std::io::Write as _;
    #[cfg(unix)]
    use std::os::unix::fs::symlink as symlink_file;
    #[cfg(windows)]
    use std::os::windows::fs::symlink_file;
    use std::path::{Path, PathBuf};

    const PATCH: &str = "macos_sdk_resolve_symlinks.patch";

    // Why: the version that llvm asks for runs `uname`, and a nested Bazel has no host tools on its PATH.
    const BAZEL_LIB: &str = "bazel_dep(name = \"bazel_lib\", version = \"3.9.0\")";

    const DIRECTORY: u32 = 0o040_755;
    const READ_ONLY_DIRECTORY: u32 = 0o040_555;
    const FILE: u32 = 0o100_644;
    const SYMLINK: u32 = 0o120_777;

    type Entry<'text> = (&'text str, u32, &'text str);

    fn cpio(entries: &[Entry<'_>], links: usize) -> Vec<u8> {
        let mut out = Vec::new();
        for (index, (name, mode, data)) in
            entries.iter().chain(&[("TRAILER!!!", 0, "")]).enumerate()
        {
            let (inode, count) = if links > 1 && *mode == FILE {
                (0, links)
            } else {
                (index + 1, 1)
            };
            write!(
                out,
                "070707000001{inode:06o}{mode:06o}000000000000{count:06o}000000{:011o}{:06o}{:011o}{name}\0{data}",
                0,
                name.len() + 1,
                data.len(),
            )
            .expect("write to a vector");
        }
        out
    }

    fn pbzx(blocks: &[&[u8]]) -> Vec<u8> {
        let mut out = b"pbzx".to_vec();
        out.extend((1_u64 << 24_u32).to_be_bytes());
        for block in blocks {
            out.extend((1_u64 << 24_u32).to_be_bytes());
            out.extend((block.len() as u64).to_be_bytes());
            out.extend(*block);
        }
        out
    }

    fn xz(data: &[u8]) -> Vec<u8> {
        let mut writer = XzWriter::new(Vec::new(), XzOptions::with_preset(0)).expect("options");
        writer.write_all(data).expect("compress a block");
        writer.finish().expect("finish a block")
    }

    fn xar(member: &str, heap: &[u8]) -> Vec<u8> {
        let toc =
            format!("<xar><toc><file id=\"1\"><name>Payload</name>{member}</file></toc></xar>");
        let mut encoder = ZlibEncoder::new(Vec::new(), Compression::default());
        encoder
            .write_all(toc.as_bytes())
            .expect("compress the contents");
        let packed = encoder.finish().expect("finish the contents");
        let mut out = b"xar!\x00\x1c\x00\x01".to_vec();
        out.extend((packed.len() as u64).to_be_bytes());
        out.extend((toc.len() as u64).to_be_bytes());
        out.extend([0; 4]);
        out.extend(packed);
        out.extend(heap);
        out
    }

    fn package(payload: &[u8]) -> Vec<u8> {
        let size = payload.len();
        xar(
            &format!(
                "<type>file</type><data><length>{size}</length><size>{size}</size><offset>0</offset><encoding style=\"application/octet-stream\"/></data>"
            ),
            payload,
        )
    }

    fn sdk(entries: &[Entry<'_>]) -> Vec<u8> {
        package(&pbzx(&[&xz(&cpio(entries, 1))]))
    }

    fn fetch(
        case: &Case,
        name: &str,
        strip_prefix: &str,
        archive: &[u8],
    ) -> Result<PathBuf, String> {
        let path = case.root().join(format!("{name}.pkg"));
        fs::write(&path, archive).expect("write the package");
        let sha256 = dx_testing::must(dx_testing::sha256_file(&path), "hash the package");
        let url = path.to_string_lossy().replace('\\', "/");
        let version = dx_testing::env_text("DX_LLVM_VERSION");
        case.write(
            "MODULE.bazel",
            &format!(
                r#"{BAZEL_LIB}
bazel_dep(name = "llvm", version = "{version}")
single_version_override(
    module_name = "llvm",
    patch_strip = 1,
    patches = ["//:{PATCH}"],
    version = "{version}",
)

http_pkg_archive = use_repo_rule("@llvm//:http_pkg_archive.bzl", "http_pkg_archive")

http_pkg_archive(
    name = "{name}",
    dst = "sys root",
    excludes = ["excluded.h"],
    files = {{"BUILD.bazel": "//:BUILD.bazel"}},
    sha256 = "{sha256}",
    strip_prefix = "{strip_prefix}",
    urls = ["file:///{}"],
)
"#,
                url.trim_start_matches('/'),
            ),
        );
        let repo = format!("--repo=@{name}");
        let run = case.bazel(&["fetch", "--color=no", "--curses=no", &repo]);
        if !run.status.success() {
            return Err(run.combined());
        }
        let info = case.bazel(&["info", "output_base"]);
        assert!(info.status.success(), "{}", info.combined());
        Ok(Path::new(info.stdout.trim())
            .join("external")
            .join(format!("+http_pkg_archive+{name}"))
            .join("sys root"))
    }

    fn consumer() -> Case {
        let case = dx_nested_core::case("macos_sdk_archive");
        let patch = dx_testing::env_file("DX_SDK_PATCH");
        let text = fs::read_to_string(&patch)
            .unwrap_or_else(|error| panic!("{}: {error}", patch.display()));
        case.write(PATCH, &text);
        case.write("BUILD.bazel", "");
        case
    }

    fn contents(root: &Path, directory: &Path, into: &mut BTreeSet<String>) {
        let entries = fs::read_dir(directory)
            .unwrap_or_else(|error| panic!("{}: {error}", directory.display()));
        for entry in entries {
            let path = entry.expect("read a directory entry").path();
            if path.is_dir() {
                contents(root, &path, into);
                continue;
            }
            let text = fs::read_to_string(&path)
                .unwrap_or_else(|error| panic!("{}: {error}", path.display()));
            let name = path.strip_prefix(root).expect("a path in the sysroot");
            let _new: bool = into.insert(format!(
                "{}={text}",
                name.to_string_lossy().replace('\\', "/")
            ));
        }
    }

    #[test]
    fn each_package_form_becomes_a_sysroot_of_regular_files() {
        let split = cpio(
            &[
                ("./sdk", DIRECTORY, ""),
                ("./sdk/a.h", FILE, "a"),
                ("./sdk/link.h", SYMLINK, "a.h"),
            ],
            1,
        );
        let (first, second) = split.split_at(100);
        let (odd, after_odd) = split.split_at(77);
        let uuencoded = "begin 644 a\n#86)C\n`\nend\n";
        let with_text = cpio(
            &[("./sdk/a.h", FILE, "a"), ("./sdk/text.h", FILE, uuencoded)],
            1,
        );
        let text_start = with_text
            .windows(uuencoded.len())
            .position(|window| window == uuencoded.as_bytes())
            .expect("the text in the archive");
        let (before_text, text) = with_text.split_at(text_start);
        let hard_links = cpio(
            &[
                ("./sdk", DIRECTORY, ""),
                ("./sdk/a.h", FILE, "a"),
                ("./sdk/b.h", FILE, "a"),
                ("./sdk/link.h", SYMLINK, "b.h"),
            ],
            2,
        );
        let case = consumer();
        case.write("outside/s", "outside");
        let outside = case.root().join("outside");
        let target = outside.to_string_lossy();
        let cases: [(&str, Vec<u8>, &[&str]); 13] = [
            (
                "framework",
                sdk(&[
                    ("./sdk/F.framework/Versions/A/F.tbd", FILE, "stub"),
                    ("./sdk/F.framework/Versions/A/Headers/f.h", FILE, "f"),
                    ("./sdk/F.framework/Versions/Current", SYMLINK, "A"),
                    ("./sdk/F.framework/F.tbd", SYMLINK, "Versions/Current/F.tbd"),
                    (
                        "./sdk/F.framework/Headers",
                        SYMLINK,
                        "Versions/Current/Headers",
                    ),
                ]),
                &[
                    "F.framework/F.tbd=stub",
                    "F.framework/Headers/f.h=f",
                    "F.framework/Versions/A/F.tbd=stub",
                ],
            ),
            (
                "read_only_directory",
                sdk(&[
                    ("./sdk/a.h", FILE, "a"),
                    ("./sdk/d", READ_ONLY_DIRECTORY, ""),
                    ("./sdk/d/b.h", FILE, "b"),
                    ("./sdk/d/link.h", SYMLINK, "../a.h"),
                ]),
                &["a.h=a", "d/b.h=b", "d/link.h=a"],
            ),
            (
                "no_leading_dot",
                sdk(&[("sdk/a.h", FILE, "a"), ("sdk/link.h", SYMLINK, "a.h")]),
                &["a.h=a", "link.h=a"],
            ),
            (
                "hard_links",
                package(&pbzx(&[&xz(&hard_links)])),
                &["a.h=a", "b.h=a", "link.h=a"],
            ),
            (
                "raw_block_first",
                package(&pbzx(&[first, &xz(second)])),
                &["a.h=a", "link.h=a"],
            ),
            (
                "raw_block_last",
                package(&pbzx(&[&xz(first), second])),
                &["a.h=a", "link.h=a"],
            ),
            (
                "raw_block_of_odd_length",
                package(&pbzx(&[odd, &xz(after_odd)])),
                &["a.h=a", "link.h=a"],
            ),
            (
                "raw_block_with_uuencoded_text",
                package(&pbzx(&[&xz(before_text), text])),
                &["a.h=a", "text.h=begin 644 a\n#86)C\n`\nend\n"],
            ),
            (
                "dangling",
                sdk(&[
                    ("./sdk/a.h", FILE, "a"),
                    ("./sdk/through_file.h", SYMLINK, "a.h/../a.h"),
                    ("./sdk/through_missing.h", SYMLINK, "missing/../a.h"),
                ]),
                &["a.h=a"],
            ),
            (
                "newline_in_a_name",
                sdk(&[
                    ("./sdk/x_keep.h", FILE, "keep"),
                    ("./sdk/x\nkeep.h", SYMLINK, "missing.h"),
                ]),
                &["x_keep.h=keep"],
            ),
            (
                "pattern_in_a_name",
                sdk(&[
                    ("./sdk/a.h", FILE, "a"),
                    ("./sdk/[ab]*.h", SYMLINK, "missing.h"),
                ]),
                &["a.h=a"],
            ),
            (
                "path_of_a_link_repeated_below",
                sdk(&[
                    ("./sdk/a.h", FILE, "a"),
                    ("./sdk/link.h", SYMLINK, "a.h"),
                    ("./sdk/d/sdk/link.h", FILE, "file"),
                ]),
                &["a.h=a", "d/sdk/link.h=file", "link.h=a"],
            ),
            (
                "absolute_name_of_a_link",
                sdk(&[
                    ("./sdk/a.h", FILE, "a"),
                    ("./sdk/drive/s", FILE, ""),
                    ("./sdk/root/s", FILE, ""),
                    ("./sdk/unc/s", FILE, ""),
                    ("C:/sdk/drive", SYMLINK, &target),
                    ("/sdk/root", SYMLINK, &target),
                    ("//?/sdk/unc", SYMLINK, &target),
                ]),
                &["a.h=a", "drive/s=", "root/s=", "unc/s="],
            ),
        ];

        let mut failures = Vec::new();
        for (name, archive, expected) in cases {
            match fetch(&case, name, "Payload/sdk", &archive) {
                Ok(sysroot) => {
                    let mut found = BTreeSet::new();
                    contents(&sysroot, &sysroot, &mut found);
                    if !found.iter().eq(expected) {
                        failures.push(format!("{name}: {found:?}, expected {expected:?}"));
                    }
                }
                Err(output) => failures.push(format!("{name}: {output}")),
            }
        }
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    }

    #[test]
    fn a_prefix_is_not_a_pattern() {
        let archive = sdk(&[
            ("./s [d]k/a.h", FILE, "a"),
            ("./s [d]k/excluded.h", FILE, "excluded"),
            ("./s [d]k/link.h", SYMLINK, "a.h"),
        ]);
        let sysroot = fetch(&consumer(), "prefix", "Payload/s [d]k", &archive)
            .unwrap_or_else(|output| panic!("{output}"));
        let mut found = BTreeSet::new();
        contents(&sysroot, &sysroot, &mut found);
        assert!(found.iter().eq(&["a.h=a", "link.h=a"]), "{found:?}");
    }

    #[test]
    fn a_package_without_a_usable_payload_is_refused() {
        let case = consumer();
        let secret = case.root().join("secret");
        fs::write(&secret, cpio(&[("./sdk/secret.h", FILE, "secret")], 1))
            .expect("write the secret");
        case.write("outside/s", "outside");
        let outside = case.root().join("outside");
        let target = outside.to_string_lossy();
        // Why: on a Windows host without the right to create symlinks, pkgutil and bsdtar fail before the rule finds the link.
        let [payload_link, link_in_tree] =
            if symlink_file(&secret, case.root().join("link")).is_ok() {
                [
                    "The Payload of the package is a symlink to",
                    "The package has a symlink that is not excluded",
                ]
            } else {
                ["Can't create '"; 2]
            };
        let cases = [
            (
                "payload_symlink",
                "Payload/sdk",
                xar(
                    &format!(
                        "<type>symlink</type><link type=\"file\">{}</link>",
                        secret.display()
                    ),
                    b"",
                ),
                payload_link,
            ),
            (
                "copy_out",
                "Payload/sdk",
                sdk(&[
                    ("./sdk/a.h", FILE, "a"),
                    ("./sdk/x/../../../escaped.h", SYMLINK, "a.h"),
                ]),
                "Path contains '..'",
            ),
            (
                "member_below_a_link",
                "Payload/sdk",
                sdk(&[
                    ("./sdk/d/a.h", FILE, "a"),
                    ("./sdk/link", SYMLINK, "d"),
                    ("./sdk/link/b.h", FILE, "b"),
                ]),
                "we cannot insert",
            ),
            (
                "two_files_at_one_flat_path",
                "Payload/sdk",
                sdk(&[
                    ("./sdk/F.framework/H/f.h", FILE, "top"),
                    ("./sdk/F.framework/Versions/A/H/f.h", FILE, "version"),
                    ("./sdk/F.framework/Versions/Current", SYMLINK, "A"),
                ]),
                "are both F.framework/H/f.h in the sysroot",
            ),
            (
                "mtree",
                "Payload/sdk",
                package(b"#mtree\n./sdk/a.h type=file mode=0644 size=1\n"),
                "is not a cpio archive: mtree",
            ),
            (
                "other_prefix",
                "Payload/sdk",
                sdk(&[("./other/a.h", FILE, "a")]),
                "Nothing to extract from the package",
            ),
            (
                "absolute_name_of_a_link",
                "Payload",
                sdk(&[
                    ("./a.h", FILE, "a"),
                    ("./d/s", FILE, ""),
                    ("/d", SYMLINK, &target),
                ]),
                link_in_tree,
            ),
        ];

        let mut failures = Vec::new();
        for (name, strip_prefix, archive, message) in cases {
            match fetch(&case, name, strip_prefix, &archive) {
                Ok(sysroot) => failures.push(format!("{name}: fetched {}", sysroot.display())),
                Err(output) if output.contains(message) => {}
                Err(output) => failures.push(format!("{name}: {output}")),
            }
        }
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    }

    #[cfg(unix)]
    #[test]
    fn a_copy_has_the_mode_of_its_target() {
        use std::os::unix::fs::PermissionsExt as _;

        let archive = sdk(&[
            ("./sdk/a.h", FILE, "a"),
            ("./sdk/link.h", SYMLINK, "a.h"),
            ("./sdk/link.sh", SYMLINK, "tool.sh"),
            ("./sdk/tool.sh", 0o100_755, "#!/bin/sh"),
        ]);
        let sysroot = fetch(&consumer(), "modes", "Payload/sdk", &archive)
            .unwrap_or_else(|output| panic!("{output}"));
        for (name, executable) in [
            ("a.h", false),
            ("link.h", false),
            ("link.sh", true),
            ("tool.sh", true),
        ] {
            let mode = fs::metadata(sysroot.join(name))
                .unwrap_or_else(|error| panic!("{name}: {error}"))
                .permissions()
                .mode();
            assert_eq!(mode & 0o111 != 0, executable, "{name}: {mode:o}");
        }
    }
}
