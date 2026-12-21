#[cfg(test)]
mod tests {
    use dx_release_tools::render_bcr_source_for_digest;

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

    fn tasks_on(presubmit: &yaml_serde::Value, platform: &str) -> Vec<String> {
        presubmit["bcr_test_module"]["tasks"]
            .as_mapping()
            .expect("tasks are a mapping")
            .iter()
            .filter(|(_, task)| task["platform"].as_str() == Some(platform))
            .map(|(name, _)| name.as_str().expect("a task name").to_owned())
            .collect()
    }

    #[test]
    fn presubmit_matrix_tasks_run_on_every_platform() {
        let presubmit = yaml("presubmit.yml");
        assert_eq!(
            tasks_on(&presubmit, "${{ platform }}"),
            ["run_dx_help", "test_all"]
        );
        let all = &presubmit["bcr_test_module"]["tasks"]["test_all"];
        assert_eq!(
            strings(&all["build_flags"]),
            ["--skip_incompatible_explicit_targets"]
        );
    }

    #[test]
    fn presubmit_qt_builds_once_per_linux_platform_for_its_architecture() {
        let presubmit = yaml("presubmit.yml");
        for (platform, qt_platform) in [
            ("debian11", "--platforms=@rules_dx//qt:qt_linux_x86_64"),
            ("ubuntu2204", "--platforms=@rules_dx//qt:qt_linux_x86_64"),
            (
                "ubuntu2204_arm64",
                "--platforms=@rules_dx//qt:qt_linux_arm64",
            ),
        ] {
            let names = tasks_on(&presubmit, platform);
            assert_eq!(names.len(), 1, "{platform}: {names:?}");
            let task = &presubmit["bcr_test_module"]["tasks"][names[0].as_str()];
            assert_eq!(strings(&task["build_targets"]), ["//qt_hello"]);
            assert_eq!(strings(&task["build_flags"]), [qt_platform]);
        }
        assert_eq!(tasks_on(&presubmit, "macos_arm64"), Vec::<String>::new());
        assert_eq!(tasks_on(&presubmit, "windows"), Vec::<String>::new());
    }

    #[test]
    fn config_lists_the_root() {
        let config = yaml("config.yml");
        assert_eq!(strings(&config["moduleRoots"]), ["."]);
    }
}
