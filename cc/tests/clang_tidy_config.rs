#[cfg(test)]
mod tests {
    use dx_testing::CommandExt as _;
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
        dx_testing::runfiles_root()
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
    fn the_config_lists_single_checks() {
        let enabled = checks();
        for family in [
            "bugprone-",
            "cert-",
            "clang-analyzer-",
            "performance-",
            "readability-",
        ] {
            assert!(
                enabled.iter().any(|entry| entry.starts_with(family)),
                "the config must enable {family} checks: {enabled:?}"
            );
        }
        for entry in &enabled {
            assert!(
                !entry.contains('*') && !entry.starts_with('-'),
                "the config names each enabled check: {entry}"
            );
        }
    }

    #[test]
    fn the_config_enables_no_policy_family() {
        for entry in checks() {
            let family = entry.split('-').next().unwrap_or("");
            assert!(
                family == "google" || !POLICY_FAMILIES.contains(&family),
                "the config is limited to checks that find bugs or improve clarity: {entry}"
            );
        }
    }

    #[test]
    fn the_config_fails_on_any_diagnostic() {
        assert_eq!(warnings_as_errors(), "'*'");
    }

    fn include_cleaner_findings(
        config: &Path,
        name: &str,
        headers: &[(&str, &str)],
        main: &str,
    ) -> String {
        let scratch = dx_test_scratch::tempdir(&format!("dx-clang-tidy-{name}-"));
        let root = scratch.path();
        let sdk = root.join("sdk");
        fs::create_dir_all(&sdk).expect("sdk dir");
        for (header, text) in headers {
            let path = sdk.join(header);
            fs::create_dir_all(path.parent().expect("header dir")).expect("header dir");
            fs::write(path, text).expect("sdk header");
        }
        let source = root.join("main.c");
        fs::write(&source, main).expect("main.c");
        let output = Command::new(dx_testing::env_file("DX_CLANG_TIDY"))
            .arg(format!("--config-file={}", config.display()))
            .arg("--checks=-*,misc-include-cleaner")
            .arg(&source)
            .arg("--")
            .arg(format!("-I{}", sdk.display()))
            .run_output()
            .expect("clang-tidy runs");
        format!(
            "{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        )
    }

    fn plain_findings(name: &str, headers: &[(&str, &str)], main: &str) -> String {
        let scratch = dx_test_scratch::tempdir("dx-clang-tidy-plain-");
        let plain = scratch.path().join("plain.cfg");
        fs::write(&plain, "Checks: 'misc-include-cleaner'\n").expect("plain config");
        include_cleaner_findings(&plain, name, headers, main)
    }

    const PRIVATE_SDK: &[(&str, &str)] = &[
        ("probe.h", "#pragma once\n#include \"_probe.h\"\n"),
        ("_probe.h", "#pragma once\nint dx_probe_symbol(void);\n"),
    ];
    const PRIVATE_MAIN: &str =
        "#include \"probe.h\"\n\nint main(void) {\n  return dx_probe_symbol();\n}\n";

    const UMBRELLA_SDK: &[(&str, &str)] = &[
        ("windows.h", "#pragma once\n#include <probeapi.h>\n"),
        ("probeapi.h", "#pragma once\nint dx_probe_symbol(void);\n"),
    ];
    const UMBRELLA_MAIN: &str = "#include <windows.h>\n\n#include <probeapi.h>\n\nint main(void) {\n  return dx_probe_symbol();\n}\n";

    #[test]
    fn include_cleaner_accepts_the_public_header_over_a_private_sdk_header() {
        let shipped =
            include_cleaner_findings(&config_file(), "shipped", PRIVATE_SDK, PRIVATE_MAIN);
        assert!(
            !shipped.contains("no header providing"),
            "the shipped config must not demand a private SDK header: {shipped}"
        );
        let control = plain_findings("control", PRIVATE_SDK, PRIVATE_MAIN);
        assert!(
            control.contains("no header providing \"dx_probe_symbol\""),
            "without the option the probe must be flagged, or the test proves nothing: {control}"
        );
    }

    #[test]
    fn include_cleaner_keeps_the_windows_umbrella_header_before_its_sub_headers() {
        let shipped =
            include_cleaner_findings(&config_file(), "umbrella", UMBRELLA_SDK, UMBRELLA_MAIN);
        assert!(
            !shipped.contains("not used directly"),
            "the shipped config must keep windows.h, which its sub-headers need first: {shipped}"
        );
        let control = plain_findings("umbrella-control", UMBRELLA_SDK, UMBRELLA_MAIN);
        assert!(
            control.contains("included header windows.h is not used directly"),
            "without the option windows.h must be flagged, or the test proves nothing: {control}"
        );
    }

    #[test]
    fn include_cleaner_accepts_python_h_for_what_its_sub_headers_declare() {
        for folder in [
            "python3.12",
            "python_3_12_x86_64-unknown-linux-gnu/include",
            "external/+python+python_x86_64_pc_windows_msvc/include",
            &format!("contents/{}/af321011/include", "0a".repeat(32)),
        ] {
            let umbrella = format!("{folder}/Python.h");
            let sdk = [
                (umbrella.as_str(), "#pragma once\n#include \"object.h\"\n"),
                (
                    &format!("{folder}/object.h"),
                    "#pragma once\nint dx_probe_symbol(void);\n",
                ),
            ];
            let main = format!(
                "#include <{umbrella}>\n\nint main(void) {{\n  return dx_probe_symbol();\n}}\n"
            );
            let shipped = include_cleaner_findings(&config_file(), "python", &sdk, &main);
            assert!(
                !shipped.contains("misc-include-cleaner"),
                "the shipped config must take Python.h as the one header of the C API: {shipped}"
            );
            let control = plain_findings("python-control", &sdk, &main);
            assert!(
                control.contains("no header providing \"dx_probe_symbol\""),
                "without the option Python.h must be flagged, or the test proves nothing: {control}"
            );
        }
    }
}
