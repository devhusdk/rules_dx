#[cfg(test)]
mod tests {
    use consumer_network::prebuilt_guard_test::assert_reads_only_analysis_inputs;
    use dx_nested::Case;
    use dx_nested::compose;
    use std::collections::{BTreeMap, BTreeSet};
    use std::env::consts::{ARCH, OS};
    use std::path::Path;

    const USER_PATCHES: &str = "include(\"//third_party/rules_dx:rules_dx.MODULE.bazel\")\n";

    const HOST_REPO: &str = "platforms+host_platform+host_platform";

    const TOML2JSON_REPO: &str = "toml2json++http_file+toml2json_";

    const SCOPE: &str = "kind(rule, //... + @rules_dx//apple/private/... + @rules_dx//cc/private/toolchain/... + @rules_dx//core/exec:all + @rules_dx//swift/private/...)";

    const BUILD: &str = r#"load("@rules_dx//cc:defs.bzl", "cc_binary")
load("@rules_dx//csharp:defs.bzl", "csharp_library")
load("@rules_dx//dart:defs.bzl", "dart_package_metadata")
load("@rules_dx//flutter:defs.bzl", "flutter_android_app", "flutter_app", "flutter_library")
load("@rules_dx//fsharp:defs.bzl", "fsharp_library")
load("@rules_dx//qt:defs.bzl", "qt_cc_binary")
load("@rules_dx//swift:defs.bzl", "swift_library")
load("@rules_dx//typescript:defs.bzl", "typescript_config", "typescript_library")

cc_binary(
    name = "hello",
    srcs = ["hello.c"],
)

swift_library(
    name = "greet",
    srcs = ["Greet.swift"],
    module_name = "Greet",
)

qt_cc_binary(
    name = "window",
    srcs = ["hello.c"],
)

typescript_library(
    name = "shout",
    srcs = ["shout.ts"],
)

typescript_config(
    name = "tsconfig",
    src = "tsconfig.json",
)

csharp_library(
    name = "hello_cs",
    srcs = ["Hello.cs"],
)

fsharp_library(
    name = "hello_fs",
    srcs = ["Hello.fs"],
)

dart_package_metadata(
    name = "pubspec-metadata",
    package_name = "consumer",
)

flutter_library(
    name = "flutter_lib",
    srcs = ["lib/greet.dart"],
    package = ":pubspec-metadata",
)

flutter_app(
    name = "flutter_app",
    main = "lib/main.dart",
    package = ":pubspec-metadata",
    deps = [":flutter_lib"],
)

flutter_android_app(
    name = "flutter_apk",
    app_id = "dk.devhus.hostindependent",
    app = ":flutter_app",
)
"#;

    const HOSTS: [(&str, &str); 3] = [
        ("linux", "x86_64"),
        ("osx", "aarch64"),
        ("windows", "x86_64"),
    ];

    type Table = BTreeMap<String, (String, String, String)>;

    fn native() -> (&'static str, &'static str) {
        let os = match OS {
            "macos" => "osx",
            other => other,
        };
        (os, ARCH)
    }

    fn toml2json(os: &str, cpu: &str) -> String {
        let platform = match (os, cpu) {
            ("osx", "aarch64") => "darwin_arm64",
            ("osx", _) => "darwin_amd64",
            ("windows", "aarch64") => "windows_arm64",
            ("windows", _) => "windows_amd64",
            (_, "aarch64") => "linux_arm64",
            _ => "linux_amd64",
        };
        format!("{TOML2JSON_REPO}{platform}")
    }

    fn fake_host(dir: &Path, os: &str, cpu: &str) {
        dx_testing::write(&dir.join("REPO.bazel"), "");
        dx_testing::write(
            &dir.join("BUILD.bazel"),
            "exports_files([\"constraints.bzl\"])\n",
        );
        dx_testing::write(
            &dir.join("constraints.bzl"),
            format!(
                "HOST_CONSTRAINTS = [\n  '@platforms//cpu:{cpu}',\n  '@platforms//os:{os}',\n]\n"
            ),
        );
    }

    fn table(case: &Case, overrides: &[String]) -> Table {
        let mut args = vec![
            "query",
            "--color=no",
            "--curses=no",
            "--output=streamed_jsonproto",
            "--noproto:default_values",
            "--noproto:locations",
            "--noproto:instantiation_stack",
            "--proto:rule_classes",
            "--proto:include_synthetic_attribute_hash",
            "--proto:output_rule_attrs=",
        ];
        args.extend(overrides.iter().map(String::as_str));
        args.push(SCOPE);
        let run = case.bazel(&args);
        assert!(
            run.status.success(),
            "bazel query {overrides:?}: {}",
            run.combined()
        );
        let mut rules = Table::new();
        for line in run.stdout.lines().filter(|line| !line.trim().is_empty()) {
            let target: serde_json::Value = dx_testing::must(
                serde_json::from_str(line),
                "parse a streamed_jsonproto line",
            );
            let Some(rule) = target.get("rule") else {
                continue;
            };
            let hash = |name: &str| {
                rule["attribute"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .find(|attr| attr["name"] == name)
                    .and_then(|attr| attr["stringValue"].as_str())
                    .unwrap_or_default()
                    .to_owned()
            };
            let _prior = rules.insert(
                rule["name"].as_str().unwrap_or_default().to_owned(),
                (
                    rule["ruleClass"].as_str().unwrap_or_default().to_owned(),
                    hash("$internal_attr_hash"),
                    hash("$rule_implementation_hash"),
                ),
            );
        }
        rules
    }

    #[test]
    fn rule_digests_match_every_simulated_host() {
        let rules = dx_testing::must(
            dx_testing::rules_dx_runfiles(),
            "find the rules_dx runfiles",
        );
        let case = Case::consumer_at("host_independent", &rules, USER_PATCHES);
        let _include = dx_testing::must(
            compose::write_user_patches(case.root()),
            "write the rules_dx patches",
        );
        case.write("BUILD.bazel", BUILD);
        case.write("hello.c", "int main(void) { return 0; }\n");
        case.write("Greet.swift", "public func greet() -> String { \"hi\" }\n");
        case.write("tsconfig.json", "{}\n");
        case.write(
            "shout.ts",
            "export const shout = (s: string) => s.toUpperCase();\n",
        );
        case.write("Hello.cs", "public static class Hello { }\n");
        case.write("Hello.fs", "module Hello\n");
        case.write("lib/greet.dart", "String greet() => 'hi';\n");
        case.write("lib/main.dart", "void main() {}\n");
        let (os, cpu) = native();
        let tool_repo = toml2json(os, cpu);
        let own_copy = case.bazel(&[
            "fetch",
            "--remote_cache=",
            "--repo_contents_cache=",
            &format!("--repo=@@{tool_repo}"),
        ]);
        assert!(
            own_copy.status.success(),
            "bazel fetch {tool_repo}: {}",
            own_copy.combined()
        );
        let here = table(&case, &[]);
        assert_reads_only_analysis_inputs(&case, &rules);
        assert!(
            here.keys()
                .any(|label| label.contains("exec_probe_windows_x86_64")),
            "the scope misses the execution probes: {:?}",
            here.keys().collect::<Vec<_>>()
        );
        let info = case.bazel(&["info", "output_base"]);
        assert!(info.status.success(), "bazel info: {}", info.combined());
        let external = Path::new(info.stdout.trim()).join("external");
        let tool = external.join(tool_repo);
        let scratch = dx_test_scratch::tempdir("hosts");
        for &(sim_os, sim_cpu) in HOSTS.iter().filter(|host| **host != (os, cpu)) {
            let dir = scratch.path().join(format!("{sim_os}_{sim_cpu}"));
            fake_host(&dir.join("host"), sim_os, sim_cpu);
            dx_testing::copy_tree(&tool, &dir.join("toml2json"));
            let overrides = [
                format!(
                    "--override_repository={HOST_REPO}={}",
                    dir.join("host").display()
                ),
                format!(
                    "--override_repository={}={}",
                    toml2json(sim_os, sim_cpu),
                    dir.join("toml2json").display()
                ),
            ];
            let there = table(&case, &overrides);
            let differ: BTreeSet<&String> = here
                .keys()
                .chain(there.keys())
                .filter(|label| here.get(*label) != there.get(*label))
                .collect();
            assert!(
                differ.is_empty(),
                "{} rules analyze differently on a simulated {sim_os} {sim_cpu} host: {differ:?}",
                differ.len()
            );
        }
    }
}
