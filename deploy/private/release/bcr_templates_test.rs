//! The crate.
#[cfg(test)]
mod tests {
    use dx_release_tools::presubmit::{
        host_build_flags, host_run_flags, host_targets, platforms_for,
    };
    use dx_release_tools::render_bcr_source_for_digest;

    const LINUX: &[&str] = &["debian11", "ubuntu2204"];

    const MACOS: &[&str] = &["macos_arm64"];

    fn template(name: &str) -> String {
        dx_testing::read_runfiles(&format!(".bcr/{name}"))
    }

    fn fill(text: &str, version: &str) -> String {
        text.replace("{OWNER}", "devhusdk")
            .replace("{REPO}", "rules_dx")
            .replace("{VERSION}", version)
            .replace("{TAG}", &format!("v{version}"))
    }

    fn json(text: &str) -> serde_json::Value {
        serde_json::from_str(text).expect("template is JSON")
    }

    #[test]
    fn metadata_template_names_homepage_maintainer_and_repository() {
        let meta = json(&fill(&template("metadata.template.json"), "1.2.3"));
        assert_eq!(meta["homepage"], "https://github.com/devhusdk/rules_dx");
        assert_eq!(meta["repository"][0], "github:devhusdk/rules_dx");
        assert_eq!(meta["maintainers"][0]["github"], "devhusdk");
    }

    #[test]
    fn source_template_matches_the_bcr_source_output() {
        let digest = "0".repeat(64);
        let want = json(&render_bcr_source_for_digest("rules_dx", "1.2.3", &digest).unwrap());
        let got = json(&fill(&template("source.template.json"), "1.2.3"));
        assert_eq!(got["url"], want["url"]);
        assert_eq!(got["docs_url"], want["docs_url"]);
        assert_eq!(got["strip_prefix"], want["strip_prefix"]);
    }

    fn yaml(name: &str) -> yaml_serde::Value {
        yaml_serde::from_str(&template(name)).expect("template is YAML")
    }

    fn strings(value: &yaml_serde::Value) -> Vec<&str> {
        value
            .as_sequence()
            .expect("a list")
            .iter()
            .map(|item| item.as_str().expect("a string"))
            .collect()
    }
    #[test]
    fn presubmit_covers_five_platforms_and_the_dx_commands() {
        let presubmit = yaml("presubmit.yml");
        let module = &presubmit["bcr_test_module"];
        assert_eq!(
            strings(&module["matrix"]["platform"]),
            [
                "debian11",
                "ubuntu2204",
                "macos_arm64",
                "windows",
                "ubuntu2204_arm64"
            ]
        );
        let help = &module["tasks"]["run_dx_help"];
        assert_eq!(strings(&help["run_targets"]), ["@rules_dx//dx/launch:dx"]);
        assert_eq!(strings(&help["run_flags"]), ["--", "--help"]);
        assert_eq!(module["module_path"], "e2e");
        let all = &module["tasks"]["test_all"];
        assert_eq!(strings(&all["build_targets"]), ["//..."]);
        assert_eq!(strings(&all["test_targets"]), ["//..."]);
    }

    fn count(targets: &[(String, String)], target: &str) -> usize {
        targets
            .iter()
            .filter(|(_, item_value)| item_value == target)
            .count()
    }

    #[test]
    fn presubmit_linux_host_builds_qt_once_and_skips_apple() {
        let targets = host_targets(&template("presubmit.yml"), LINUX);
        assert_eq!(count(&targets, "//qt_hello"), 1);
        assert_eq!(count(&targets, "//phone:phone_app"), 0);
    }

    #[test]
    fn presubmit_macos_host_builds_apple_and_skips_qt() {
        let targets = host_targets(&template("presubmit.yml"), MACOS);
        assert_eq!(count(&targets, "//phone:phone_app"), 1);
        assert_eq!(count(&targets, "//qt_hello"), 0);
    }

    #[test]
    fn presubmit_platforms_split_macos_by_architecture() {
        assert_eq!(platforms_for("macos", "aarch64"), ["macos_arm64"]);
        assert_eq!(platforms_for("macos", "x86_64"), ["macos"]);
        assert_eq!(platforms_for("linux", "x86_64"), LINUX);
        assert_eq!(platforms_for("linux", "aarch64"), ["ubuntu2204_arm64"]);
        assert_eq!(platforms_for("windows", "aarch64"), ["windows"]);
        assert!(platforms_for("freebsd", "x86_64").is_empty());
    }

    #[test]
    fn presubmit_every_host_gets_the_shared_targets() {
        for host in [LINUX, MACOS, &["windows"], &["ubuntu2204_arm64"]] {
            let targets = host_targets(&template("presubmit.yml"), host);
            assert!(targets.contains(&("build".to_owned(), "//...".to_owned())));
            assert!(targets.contains(&("test".to_owned(), "//...".to_owned())));
        }
    }

    #[test]
    fn presubmit_unknown_host_gets_only_matrix_tasks() {
        let targets = host_targets(&template("presubmit.yml"), &[]);
        assert_eq!(count(&targets, "//qt_hello"), 0);
        assert_eq!(count(&targets, "//..."), 2);
    }

    #[test]
    fn presubmit_run_flags_belong_to_the_run_task() {
        let text = template("presubmit.yml");
        assert_eq!(host_run_flags(&text, LINUX), ["--", "--help"]);
        assert!(
            host_targets(&text, LINUX)
                .iter()
                .any(|pair| pair == &("run".to_owned(), "@rules_dx//dx/launch:dx".to_owned()))
        );
    }

    #[test]
    fn presubmit_qt_builds_for_the_qt_platform_of_the_host() {
        let text = template("presubmit.yml");
        assert_eq!(
            host_build_flags(&text, LINUX, "//qt_hello"),
            ["--platforms=@rules_dx//qt:linux_x86_64"]
        );
        assert_eq!(
            host_build_flags(&text, &["ubuntu2204_arm64"], "//qt_hello"),
            ["--platforms=@rules_dx//qt:linux_arm64"]
        );
        assert_eq!(
            host_build_flags(&text, LINUX, "//..."),
            ["--skip_incompatible_explicit_targets"]
        );
    }

    #[test]
    fn config_lists_the_root() {
        let config = yaml("config.yml");
        assert_eq!(strings(&config["moduleRoots"]), ["."]);
    }
}
