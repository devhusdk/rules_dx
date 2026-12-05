//! Command-line entry points of the deploy binaries.

use core::iter;
use std::fs;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};

/// Runs the archiver tool and returns the process exit code.
// LCOV_EXCL_START - reason: argv parsing, issue: 1055
#[inline]
pub fn archiver(argv: &[String]) -> i32 {
    if let (Some(name), Some(arg), None) = (argv.first(), argv.get(1), argv.get(2))
        && let Some(path) = arg.strip_prefix('@')
    {
        return match fs::read_to_string(path) {
            Ok(text) => {
                let expanded: Vec<String> = iter::once(name.clone())
                    .chain(text.lines().map(str::to_owned))
                    .collect();
                archive_with_args(&expanded)
            }
            Err(error) => {
                drop(writeln!(
                    io::stderr(),
                    "archiver: cannot read {path}: {error}"
                ));
                1
            }
        };
    }
    archive_with_args(argv)
}
// LCOV_EXCL_STOP - reason: end argv parsing, issue: 1055

// LCOV_EXCL_START - reason: argv parsing, issue: 1055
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
        // LCOV_EXCL_STOP - reason: end argv parsing, issue: 1055
        return match crate::archive_members(&members, dst) {
            Ok(()) => 0,
            Err(error) => crate::bin_cannot("archiver", "archive", dst, error),
        };
    }
    if flag == Some("--imports") {
        // LCOV_EXCL_START - reason: argv parsing, issue: 1055
        let Some((dst_arg, import_argv)) = rest.split_first().filter(|pair| !pair.1.is_empty())
        else {
            return crate::bin_usage(
                "archiver",
                "--imports <out> [--check <member>]... [--provides <name>]... <member=path>...",
            );
        };
        let dst = Path::new(dst_arg);
        // LCOV_EXCL_STOP - reason: end argv parsing, issue: 1055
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
        // LCOV_EXCL_START - reason: argv parsing, issue: 1055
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
        // LCOV_EXCL_STOP - reason: end argv parsing, issue: 1055
        return match crate::archive_oci_layout(image, platform, reference, dst) {
            Ok(()) => 0,
            Err(error) => crate::bin_cannot("archiver", "archive", image, error),
        };
    }
    if flag == Some("--image") {
        // LCOV_EXCL_START - reason: argv parsing, issue: 1055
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
        // LCOV_EXCL_STOP - reason: end argv parsing, issue: 1055
        return match crate::archive_image(&layers, platform, &entrypoint, dst) {
            Ok(_) => 0,
            Err(error) => crate::bin_cannot("archiver", "archive", dst, error),
        };
    }
    // LCOV_EXCL_START - reason: argv parsing, issue: 1055
    let (Some(src_arg), Some(dst_arg), None) = (argv.get(1), argv.get(2), argv.get(3)) else {
        return crate::bin_usage("archiver", "<src> <out>");
    };
    let src = Path::new(src_arg);
    let dst = Path::new(dst_arg);
    // LCOV_EXCL_STOP - reason: end argv parsing, issue: 1055
    match crate::archive_file(src, dst) {
        Ok(()) => 0,
        Err(error) => crate::bin_cannot("archiver", "archive", src, error),
    }
}

/// Runs the hasher tool and returns the process exit code.
// LCOV_EXCL_START - reason: argv parsing, issue: 1055
#[inline]
#[must_use]
pub fn hasher(argv: &[String]) -> i32 {
    let (Some(src_arg), Some(dst_arg), None) = (argv.get(1), argv.get(2), argv.get(3)) else {
        return crate::bin_usage("hasher", "<src> <out>");
    };
    let src = Path::new(src_arg);
    let dst = Path::new(dst_arg);
    // LCOV_EXCL_STOP - reason: end argv parsing, issue: 1055
    match crate::hash_file(src, dst) {
        Ok(()) => 0,
        Err(error) => crate::bin_cannot("hasher", "hash", src, error),
    }
}

/// Runs the size checker tool and returns the process exit code.
// LCOV_EXCL_START - reason: argv parsing, issue: 1055
#[inline]
pub fn size_checker(argv: &[String]) -> i32 {
    let parsed_budget = argv.get(1).and_then(|text| text.parse::<u64>().ok());
    let (Some(budget), Some(stamp)) = (parsed_budget, argv.get(2)) else {
        return crate::bin_usage("size_checker", "<budget_bytes> <stamp> <path>...");
    };
    let paths: Vec<PathBuf> = argv.iter().skip(3).map(PathBuf::from).collect();
    // LCOV_EXCL_STOP - reason: end argv parsing, issue: 1055
    match crate::check_files_size_budget(&paths, budget) {
        Ok(bytes) => match fs::write(stamp, format!("{bytes} of {budget} bytes\n")) {
            Ok(()) => 0,
            Err(error) => crate::bin_cannot("size_checker", "write", Path::new(stamp), error),
        },
        Err(message) => {
            drop(writeln!(io::stderr(), "size_checker: {message}"));
            1
        }
    }
}
