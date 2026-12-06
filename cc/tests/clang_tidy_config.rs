//! Crate root.
#![expect(
    clippy::disallowed_methods,
    reason = "tests run local programs under the Bazel test timeout"
)]

#[cfg(test)]
mod tests {
    use std::env;
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::process::Command;

    const POLICY_FAMILIES: &[&str] = &[
        "abseil",
        "altera",
        "boost",
        "darwin",
        "fuchsia",
        "google",
        "linuxkernel",
        "llvm",
        "llvmlibc",
        "mpi",
        "objc",
        "zircon",
    ];

    fn config_file() -> PathBuf {
        let srcdir = env::var("TEST_SRCDIR").expect("TEST_SRCDIR");
        let workspace = env::var("TEST_WORKSPACE").expect("TEST_WORKSPACE");
        Path::new(&srcdir)
            .join(workspace)
            .join("core/quality/configs/clang_tidy")
            .join("config.clang-tidy")
    }

    fn checks() -> Vec<String> {
        let text = fs::read_to_string(config_file()).expect("the config file is readable");
        let from_checks = text
            .split_once("Checks: >\n")
            .expect("the config file has a Checks block")
            .1;
        let body = from_checks
            .split_once("\nCheckOptions:")
            .map_or(from_checks, |(checks, _)| checks);
        body.split(',')
            .map(|entry| entry.trim().to_owned())
            .filter(|entry| !entry.is_empty())
            .collect()
    }

    fn warnings_as_errors() -> String {
        fs::read_to_string(config_file())
            .expect("the config file is readable")
            .lines()
            .find_map(|line| line.strip_prefix("WarningsAsErrors:"))
            .expect("the config file sets WarningsAsErrors")
            .trim()
            .to_owned()
    }

    #[test]
    fn the_config_enables_no_policy_family() {
        let enabled = checks();
        for family in [
            "bugprone-*",
            "cert-*",
            "clang-analyzer-*",
            "performance-*",
            "readability-*",
        ] {
            assert!(
                enabled.iter().any(|entry| entry == family),
                "the config must enable {family}: {enabled:?}"
            );
        }
        for entry in enabled {
            let family = entry
                .trim_start_matches('-')
                .split('-')
                .next()
                .unwrap_or("");
            // android-cloexec-* and openmp-* find bugs. From google-* only the
            // named bug-finding checks are enabled, never the whole family.
            let named_google_check = family == "google" && !entry.ends_with('*');
            assert!(
                (named_google_check || !POLICY_FAMILIES.contains(&family)) && entry != "*",
                "the config is limited to checks that find bugs or improve clarity: {entry}"
            );
        }
    }

    #[test]
    fn the_config_fails_on_any_diagnostic() {
        assert_eq!(warnings_as_errors(), "'*'");
    }

    fn include_cleaner_findings(config: &Path, name: &str) -> String {
        let root = PathBuf::from(env::var("TEST_TMPDIR").expect("TEST_TMPDIR")).join(name);
        let sdk = root.join("sdk");
        fs::create_dir_all(&sdk).expect("sdk dir");
        fs::write(sdk.join("probe.h"), "#pragma once\n#include \"_probe.h\"\n").expect("probe.h");
        fs::write(
            sdk.join("_probe.h"),
            "#pragma once\nint dx_probe_symbol(void);\n",
        )
        .expect("_probe.h");
        let source = root.join("main.c");
        fs::write(
            &source,
            "#include \"probe.h\"\n\nint main(void) {\n  return dx_probe_symbol();\n}\n",
        )
        .expect("main.c");
        let output = Command::new(env::var("DX_CLANG_TIDY").expect("DX_CLANG_TIDY"))
            .arg(format!("--config-file={}", config.display()))
            .arg("--checks=-*,misc-include-cleaner")
            .arg(&source)
            .arg("--")
            .arg(format!("-I{}", sdk.display()))
            .output()
            .expect("clang-tidy runs");
        format!(
            "{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        )
    }

    #[test]
    fn include_cleaner_accepts_the_public_header_over_a_private_sdk_header() {
        let shipped = include_cleaner_findings(&config_file(), "shipped");
        assert!(
            !shipped.contains("no header providing"),
            "the shipped config must not demand a private SDK header: {shipped}"
        );
        let plain = PathBuf::from(env::var("TEST_TMPDIR").expect("TEST_TMPDIR")).join("plain.cfg");
        fs::write(&plain, "Checks: 'misc-include-cleaner'\n").expect("plain config");
        let control = include_cleaner_findings(&plain, "control");
        assert!(
            control.contains("no header providing \"dx_probe_symbol\""),
            "without the option the probe must be flagged, or the test proves nothing: {control}"
        );
    }
}
