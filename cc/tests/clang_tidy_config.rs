//! Crate root.

#[cfg(test)]
mod tests {
    use std::env;
    use std::fs;
    use std::path::{Path, PathBuf};

    const POLICY_FAMILIES: &[&str] = &[
        "abseil",
        "altera",
        "android",
        "boost",
        "darwin",
        "fuchsia",
        "google",
        "linuxkernel",
        "llvm",
        "llvmlibc",
        "mpi",
        "objc",
        "openmp",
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
        let body = text
            .split_once("Checks: >\n")
            .expect("the config file has a Checks block")
            .1;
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
            assert!(
                !POLICY_FAMILIES.contains(&family) && entry != "*",
                "the config is limited to checks that find bugs or improve clarity: {entry}"
            );
        }
    }

    #[test]
    fn the_config_fails_on_any_diagnostic() {
        assert_eq!(warnings_as_errors(), "'*'");
    }
}
