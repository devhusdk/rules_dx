use dx_error::tool::{reject, report};
use dx_tool_sys::args::expand_arguments;
use std::fs;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};

#[must_use]
#[inline]
pub fn archiver(argv: &[String]) -> i32 {
    match expand_arguments(argv) {
        Ok(expanded) => archive_with_args(&expanded),
        Err(error) => i32::from(report("archiver", Err(reject(error)))),
    }
}

fn archive_with_args(argv: &[String]) -> i32 {
    let flag = argv.get(1).map(String::as_str);
    let rest = argv.get(2..).unwrap_or_default();
    if flag == Some("--members") {
        let Some((dst_arg, member_argv)) = rest.split_first().filter(|pair| !pair.1.is_empty())
        else {
            return crate::bin_usage(
                "archiver",
                "--members <out> [--executable <member>]... <name=path>...",
            );
        };
        let dst = Path::new(dst_arg);
        let parsed = match crate::member_args(member_argv) {
            Ok(parsed) => parsed,
            Err(error) => {
                drop(writeln!(io::stderr(), "archiver: {error}"));
                return 1;
            }
        };
        let members: Vec<(&str, &Path, bool)> = parsed
            .iter()
            .map(|member| (member.0.as_str(), member.1.as_path(), member.2))
            .collect();
        return match crate::archive_members(&members, dst) {
            Ok(()) => 0,
            Err(error) => crate::bin_cannot("archiver", "archive", dst, error),
        };
    }
    if flag == Some("--hardlink-duplicates") {
        let (Some(dst_arg), Some(src_arg), None) = (argv.get(2), argv.get(3), argv.get(4)) else {
            return crate::bin_usage("archiver", "--hardlink-duplicates <out> <tar>");
        };
        let src = Path::new(src_arg);
        return match crate::hardlink_tar_duplicates(src, Path::new(dst_arg)) {
            Ok(()) => 0,
            Err(error) => crate::bin_cannot("archiver", "archive", src, error),
        };
    }
    if flag == Some("--imports") {
        let Some((dst_arg, import_argv)) = rest.split_first().filter(|pair| !pair.1.is_empty())
        else {
            return crate::bin_usage(
                "archiver",
                "--imports <out> [--check <member>]... [--provides <name>]... <member=path>...",
            );
        };
        let dst = Path::new(dst_arg);
        return match crate::check_imports(import_argv) {
            Ok(()) => match fs::write(dst, b"") {
                Ok(()) => 0,
                Err(error) => crate::bin_cannot("archiver", "write", dst, error),
            },
            Err(error) => {
                drop(writeln!(io::stderr(), "archiver: {error}"));
                1
            }
        };
    }
    if flag == Some("--oci-layout") {
        let (Some(dst_arg), Some(platform), Some(reference), Some(image_arg), None) = (
            argv.get(2),
            argv.get(3),
            argv.get(4),
            argv.get(5),
            argv.get(6),
        ) else {
            return crate::bin_usage("archiver", "--oci-layout <out> <platform> <ref> <image>");
        };
        let dst = Path::new(dst_arg);
        let image = Path::new(image_arg);
        return match crate::archive_oci_layout(image, platform, reference, dst) {
            Ok(()) => 0,
            Err(error) => crate::bin_cannot("archiver", "archive", image, error),
        };
    }
    if flag == Some("--image-base") || flag == Some("--image-check") {
        let Some((dst_arg, bases)) = rest
            .split_first()
            .and_then(|(dst_arg, args)| Some((dst_arg, crate::ImageBases::parse(args)?)))
        else {
            return crate::bin_usage(
                "archiver",
                "--image-base|--image-check <out> <image> <program> [--program <program>]... --base <name=layout>... [--layer <tar>]... [--runtime-config <json>]",
            );
        };
        let dst = Path::new(dst_arg);
        let done = if flag == Some("--image-base") {
            crate::write_image_base(&bases, dst)
        } else {
            crate::check_image_base(&bases, dst)
        };
        return match done {
            Ok(()) => 0,
            Err(error) => {
                drop(writeln!(io::stderr(), "archiver: {error}"));
                1
            }
        };
    }
    if flag == Some("--image") {
        let (Some(dst_arg), Some(platform), Some(entry)) = (argv.get(2), argv.get(3), argv.get(4))
        else {
            return crate::bin_usage(
                "archiver",
                "--image <out> <platform> <entrypoint> <layer>...",
            );
        };
        let layer_argv = argv.get(5..).unwrap_or_default();
        if layer_argv.is_empty() {
            return crate::bin_usage(
                "archiver",
                "--image <out> <platform> <entrypoint> <layer>...",
            );
        }
        let dst = Path::new(dst_arg);
        let entrypoint: Vec<&str> = entry.split_whitespace().collect();
        let layers: Vec<&Path> = layer_argv.iter().map(Path::new).collect();
        return match crate::archive_image(&layers, platform, &entrypoint, dst) {
            Ok(_) => 0,
            Err(error) => crate::bin_cannot("archiver", "archive", dst, error),
        };
    }
    let (Some(src_arg), Some(dst_arg), None) = (argv.get(1), argv.get(2), argv.get(3)) else {
        return crate::bin_usage("archiver", "<src> <out>");
    };
    let src = Path::new(src_arg);
    let dst = Path::new(dst_arg);
    match crate::archive_file(src, dst) {
        Ok(()) => 0,
        Err(error) => crate::bin_cannot("archiver", "archive", src, error),
    }
}

#[inline]
#[must_use]
pub fn hasher(argv: &[String]) -> i32 {
    let mut operands = argv.get(1..).unwrap_or_default();
    let env = operands
        .first()
        .and_then(|first| first.strip_prefix("--env="));
    if env.is_some() {
        operands = operands.get(1..).unwrap_or_default();
    }
    let Some((dst, sources)) = operands
        .split_last()
        .filter(|(_, sources)| !sources.is_empty() && (env.is_none() || sources.len() == 1))
    else {
        return crate::bin_usage("hasher", "[--env=NAME] <src>... <out>");
    };
    let mut text = String::new();
    for source in sources {
        let src = Path::new(source);
        let line = match env {
            Some(name) => crate::env_line(src, name),
            None => crate::checksum_line(src),
        };
        match line {
            Ok(line) => text.push_str(&line),
            Err(error) => return crate::bin_cannot("hasher", "hash", src, error),
        }
    }
    let dst = Path::new(dst);
    match fs::write(dst, text) {
        Ok(()) => 0,
        Err(error) => crate::bin_cannot("hasher", "write", dst, error),
    }
}

#[inline]
pub fn size_checker(argv: &[String]) -> i32 {
    let parsed_budget = argv.get(1).and_then(|text| text.parse::<u64>().ok());
    let (Some(budget), Some(stamp)) = (parsed_budget, argv.get(2)) else {
        return crate::bin_usage("size_checker", "<budget_bytes> <stamp> <path>...");
    };
    let paths: Vec<PathBuf> = argv.iter().skip(3).map(PathBuf::from).collect();
    match crate::check_files_size_budget(&paths, budget) {
        Ok(bytes) => match fs::write(stamp, format!("{bytes} of {budget} bytes\n")) {
            Ok(()) => 0,
            Err(error) => crate::bin_cannot("size_checker", "write", Path::new(stamp), error),
        },
        Err(error) => {
            drop(writeln!(io::stderr(), "size_checker: {error}"));
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn argv(items: &[&str]) -> Vec<String> {
        items.iter().map(|item| (*item).to_owned()).collect()
    }

    fn text(path: &Path) -> String {
        path.display().to_string()
    }

    #[test]
    fn archiver_reads_its_arguments_from_a_params_file() {
        let dir = dx_test_scratch::tempdir("entry-archiver");
        let src = dir.path().join("payload.txt");
        fs::write(&src, "payload").unwrap();
        let out = dir.path().join("out.tar.gz");
        let params = dir.path().join("args.params");
        fs::write(&params, format!("{}\n{}\n", text(&src), text(&out))).unwrap();
        assert_eq!(
            archiver(&argv(&["archiver", &format!("@{}", text(&params))])),
            0
        );
        assert!(out.is_file());
        let absent = format!("@{}", text(&dir.path().join("absent.params")));
        assert_eq!(archiver(&argv(&["archiver", &absent])), 1);
    }

    #[test]
    fn archiver_writes_members_and_checks_imports() {
        let dir = dx_test_scratch::tempdir("entry-members");
        let src = dir.path().join("payload.txt");
        fs::write(&src, "payload").unwrap();
        let member = format!("payload.txt={}", text(&src));
        let archive = dir.path().join("members.tar.gz");
        let stamp = dir.path().join("imports.stamp");
        assert_eq!(
            archiver(&argv(&[
                "archiver",
                "--members",
                &text(&archive),
                "--executable",
                "payload.txt",
                &member
            ])),
            0
        );
        assert!(archive.is_file());
        assert_eq!(
            archiver(&argv(&["archiver", "--imports", &text(&stamp), &member])),
            0
        );
        assert!(stamp.is_file());
        for args in [
            vec!["archiver", "--members", "out", "no-equals"],
            vec!["archiver", "--imports", "out", "no-equals"],
        ] {
            assert_eq!(archiver(&argv(&args)), 1, "{args:?}");
        }
    }

    #[test]
    fn archiver_names_what_it_cannot_read_or_write() {
        let dir = dx_test_scratch::tempdir("entry-cannot");
        let absent = text(&dir.path().join("absent"));
        let blocked = dir.path().join("blocked");
        fs::create_dir_all(&blocked).unwrap();
        let src = dir.path().join("payload.txt");
        fs::write(&src, "payload").unwrap();
        let member = format!("payload.txt={}", text(&src));
        for args in [
            vec!["archiver", "--members", &text(&blocked), &member],
            vec!["archiver", "--imports", &text(&blocked), &member],
            vec![
                "archiver",
                "--oci-layout",
                "out",
                "linux/amd64",
                "ref",
                &absent,
            ],
            vec![
                "archiver",
                "--image",
                "out",
                "linux/amd64",
                "entry",
                &absent,
            ],
            vec!["archiver", &absent, "out"],
            vec!["archiver", "--hardlink-duplicates", "out", &absent],
        ] {
            assert_eq!(archiver(&argv(&args)), 1, "{args:?}");
        }
    }

    #[test]
    fn archiver_hardlinks_the_duplicates_of_a_tar() {
        let dir = dx_test_scratch::tempdir("entry-hardlink");
        let layer = dir.path().join("layer.tar");
        let mut tar = dx_archive::TarWriter::new();
        tar.add_file("lib.so.1", b"code", 0o755).expect("original");
        tar.add_file("lib.so", b"code", 0o755).expect("copy");
        fs::write(&layer, tar.finish_tar().expect("tar")).unwrap();
        let out = dir.path().join("out.tar");
        assert_eq!(
            archiver(&argv(&[
                "archiver",
                "--hardlink-duplicates",
                &text(&out),
                &text(&layer)
            ])),
            0
        );
        let mut kinds = Vec::new();
        dx_archive::visit_tar_entries(
            fs::File::open(&out).unwrap(),
            dx_archive::Limits::default(),
            |entry, _| {
                kinds.push(entry.kind);
                Ok(())
            },
        )
        .unwrap();
        assert_eq!(
            kinds,
            [dx_archive::EntryKind::File, dx_archive::EntryKind::HardLink]
        );
    }

    #[test]
    fn archiver_builds_an_image_and_lays_it_out() {
        let dir = dx_test_scratch::tempdir("entry-image");
        let layer = dir.path().join("layer.tar");
        fs::write(&layer, crate::test_support::oci_test_layer(false)).unwrap();
        let image = dir.path().join("image.tar");
        assert_eq!(
            archiver(&argv(&[
                "archiver",
                "--image",
                &text(&image),
                "linux/amd64",
                "/app/hello",
                &text(&layer)
            ])),
            0
        );
        let layout = dir.path().join("layout");
        assert_eq!(
            archiver(&argv(&[
                "archiver",
                "--oci-layout",
                &text(&layout),
                "linux/amd64",
                "latest",
                &text(&image)
            ])),
            0
        );
        assert!(layout.join("index.json").is_file());
    }

    #[test]
    fn incomplete_command_lines_print_the_usage() {
        for args in [
            vec!["archiver", "--members", "out"],
            vec!["archiver", "--hardlink-duplicates", "out"],
            vec!["archiver", "--imports", "out"],
            vec!["archiver", "--oci-layout", "out", "linux/amd64", "ref"],
            vec!["archiver", "--image", "out", "linux/amd64"],
            vec!["archiver", "--image", "out", "linux/amd64", "entry"],
            vec!["archiver", "src"],
        ] {
            assert_eq!(archiver(&argv(&args)), 1, "{args:?}");
        }
        assert_eq!(hasher(&argv(&["hasher", "src"])), 1);
        assert_eq!(size_checker(&argv(&["size_checker", "many", "stamp"])), 1);
    }

    #[test]
    fn hasher_and_size_checker_write_their_outputs() {
        let dir = dx_test_scratch::tempdir("entry-hasher");
        let src = dir.path().join("payload.txt");
        fs::write(&src, "payload").unwrap();
        let digest = dir.path().join("payload.sha256");
        assert_eq!(hasher(&argv(&["hasher", &text(&src), &text(&digest)])), 0);
        assert!(digest.is_file());
        let line = text(&digest);
        let listed = dir.path().join("SHA256SUMS");
        assert_eq!(
            hasher(&argv(&["hasher", &text(&src), &text(&src), &text(&listed)])),
            0
        );
        let one = fs::read_to_string(&line).unwrap();
        assert_eq!(fs::read_to_string(&listed).unwrap(), one.repeat(2));
        let env = dir.path().join("payload.env");
        assert_eq!(
            hasher(&argv(&["hasher", "--env=KEY", &text(&src), &text(&env)])),
            0
        );
        let hex = one.split(' ').next().unwrap();
        assert_eq!(fs::read_to_string(&env).unwrap(), format!("KEY={hex}\n"));
        assert_eq!(hasher(&argv(&["hasher", &text(&env)])), 1);
        assert_eq!(
            hasher(&argv(&[
                "hasher",
                &text(&dir.path().join("absent")),
                &text(&digest)
            ])),
            1
        );
        let stamp = dir.path().join("size.stamp");
        assert_eq!(
            size_checker(&argv(&["size_checker", "100", &text(&stamp), &text(&src)])),
            0
        );
        assert!(
            fs::read_to_string(&stamp)
                .unwrap()
                .ends_with("of 100 bytes\n")
        );
        assert_eq!(
            size_checker(&argv(&["size_checker", "1", &text(&stamp), &text(&src)])),
            1
        );
        let blocked = dir.path().join("blocked");
        fs::create_dir_all(&blocked).unwrap();
        assert_eq!(
            size_checker(&argv(&[
                "size_checker",
                "100",
                &text(&blocked),
                &text(&src)
            ])),
            1
        );
    }
}
