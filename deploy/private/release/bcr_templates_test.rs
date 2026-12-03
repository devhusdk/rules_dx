use dx_release_tools::presubmit::{host_build_flags, host_run_flags, host_targets};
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

#[test]
fn templates_carry_the_placeholders_bcr_substitutes() {
    let text = template("source.template.json");
    for key in ["{OWNER}", "{REPO}", "{VERSION}", "{TAG}"] {
        assert!(text.contains(key), "source.template.json lacks {key}");
    }
    json(
        &template("metadata.template.json")
            .replace("{OWNER}", "o")
            .replace("{REPO}", "r"),
    );
}

#[test]
fn presubmit_covers_five_platforms_and_the_dx_commands() {
    let text = template("presubmit.yml");
    for want in [
        "debian11",
        "ubuntu2204",
        "macos_arm64",
        "windows",
        "ubuntu2204_arm64",
        "@rules_dx//dx/launch:dx",
        "--help",
        "//:hello_test",
    ] {
        assert!(text.contains(want), "presubmit.yml lacks {want}");
    }
}

const LINUX: &[&str] = &["debian11", "ubuntu2204"];
const MACOS: &[&str] = &["macos_arm64"];

fn count(targets: &[(String, String)], target: &str) -> usize {
    targets.iter().filter(|(_, t)| t == target).count()
}

#[test]
fn presubmit_linux_host_builds_qt_once_and_skips_apple() {
    let targets = host_targets(&template("presubmit.yml"), LINUX);
    assert_eq!(count(&targets, "//qt_hello"), 1);
    assert_eq!(count(&targets, "//:macos_arm64_cc"), 0);
}

#[test]
fn presubmit_macos_host_builds_apple_and_skips_qt() {
    let targets = host_targets(&template("presubmit.yml"), MACOS);
    assert_eq!(count(&targets, "//:macos_arm64_cc"), 1);
    assert_eq!(count(&targets, "//qt_hello"), 0);
}

#[test]
fn presubmit_every_host_gets_the_shared_targets() {
    for host in [LINUX, MACOS, &["windows"], &["ubuntu2204_arm64"]] {
        let targets = host_targets(&template("presubmit.yml"), host);
        assert_eq!(count(&targets, "//:hello_test"), 1);
        assert_eq!(count(&targets, "//:android_device_cc"), 1);
        assert_eq!(count(&targets, "//main_in_dep"), 1);
    }
}

#[test]
fn presubmit_unknown_host_gets_only_matrix_tasks() {
    let targets = host_targets(&template("presubmit.yml"), &[]);
    assert_eq!(count(&targets, "//qt_hello"), 0);
    assert_eq!(count(&targets, "//:hello_test"), 1);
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
    assert!(host_build_flags(&text, LINUX, "//main_in_dep").is_empty());
}

#[test]
fn config_lists_only_the_root() {
    let config = template("config.yml");
    let mut roots: Vec<String> = config
        .lines()
        .filter_map(|line| line.trim().strip_prefix("- "))
        .map(|root| root.trim_matches('"').to_owned())
        .collect();
    roots.sort();
    let want = vec![".".to_owned()];
    assert!(config.starts_with("moduleRoots:"));
    assert_eq!(roots, want);
}
