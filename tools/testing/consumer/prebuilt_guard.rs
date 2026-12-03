use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use dx_plan::args::Command;
use dx_plan::plan::registry::{Consumer, aspects_for};

pub const COMPILED: &[&str] = &[
    "cc_", "gazelle_", "go_", "haskell_", "java_", "kt_jvm_", "rust_", "scala_",
];

pub const BUILD_SCRIPT: &str = ":_bs_";

pub const PREBUILT_HUB_REPO: &str = "rules_dx++dx_prebuilt+dx_prebuilt";

pub const RULE_SET_REPO: &str = "rules_dx++dx_pins+rules_";

pub const UPSTREAM_RUSTFMT_REPO: &str = "rules_rust++rust+rustfmt_";

#[derive(Debug, Default, PartialEq)]
pub struct Allowlist {
    pub labels: BTreeMap<String, BTreeSet<String>>,
    pub repos: BTreeMap<String, BTreeSet<String>>,
}

impl Allowlist {
    pub fn labels_for(&self, langs: &[&str]) -> BTreeSet<String> {
        self.labels
            .iter()
            .filter(|(_, only)| only.is_empty() || langs.iter().any(|lang| only.contains(*lang)))
            .map(|(label, _)| label.clone())
            .collect()
    }

    pub fn repos_for(&self, langs: &[&str]) -> BTreeSet<String> {
        self.repos
            .iter()
            .filter(|(_, only)| langs.iter().any(|lang| only.contains(*lang)))
            .map(|(repo, _)| repo.clone())
            .collect()
    }
}

pub fn allowlist(text: &str) -> Result<Allowlist, String> {
    let mut list = Allowlist::default();
    for (number, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let (entry, reason) = line.split_once('#').unwrap_or((line, ""));
        if reason.trim().is_empty() {
            return Err(format!("line {}: no `# reason`: {line}", number + 1));
        }
        match entry.split_whitespace().collect::<Vec<_>>()[..] {
            ["label", label, ref langs @ ..] => {
                list.labels.insert(
                    label.to_owned(),
                    langs.iter().map(|lang| (*lang).to_owned()).collect(),
                );
            }
            ["repo", repo, ref langs @ ..]
                if repo.starts_with(RULE_SET_REPO)
                    && repo.len() > RULE_SET_REPO.len()
                    && !langs.is_empty() =>
            {
                list.repos.insert(
                    repo.to_owned(),
                    langs.iter().map(|lang| (*lang).to_owned()).collect(),
                );
            }
            _ => {
                return Err(format!(
                    "line {}: want `label <label> [<lang>...]` or `repo {RULE_SET_REPO}<name> <lang>...`: {line}",
                    number + 1
                ));
            }
        }
    }
    Ok(list)
}

pub fn compiled_binaries(cquery: &str) -> BTreeMap<String, BTreeSet<String>> {
    let mut found: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for line in cquery.lines() {
        let Some((kind, rest)) = line.split_once(" rule ") else {
            continue;
        };
        let bare = kind.trim().trim_start_matches('_');
        if !bare.ends_with("_binary") || !COMPILED.iter().any(|prefix| bare.starts_with(prefix)) {
            continue;
        }
        let label = rest.split_whitespace().next().unwrap_or_default();
        if label.ends_with(BUILD_SCRIPT) {
            continue;
        }
        let repo = label_repo(label);
        if bare == "java_binary" && repo == PREBUILT_HUB_REPO {
            continue;
        }
        if repo.starts_with("rules_dx+") {
            found
                .entry(label.to_owned())
                .or_default()
                .insert(line.trim().to_owned());
        }
    }
    found
}

fn label_repo(label: &str) -> &str {
    label
        .trim_start_matches('@')
        .split("//")
        .next()
        .unwrap_or_default()
}

pub fn drop_rule_set_repos(
    found: &mut BTreeMap<String, BTreeSet<String>>,
    repos: &BTreeSet<String>,
) -> BTreeSet<String> {
    let mut matched = BTreeSet::new();
    found.retain(|label, _| {
        let repo = label_repo(label);
        if repos.contains(repo) {
            matched.insert(repo.to_owned());
            false
        } else {
            true
        }
    });
    matched
}

pub fn stale_repos(repos: &BTreeSet<String>, matched: &BTreeSet<String>) -> Vec<String> {
    repos
        .difference(matched)
        .map(|repo| format!("no longer compiled, remove it from the allowlist: repo {repo}"))
        .collect()
}

pub fn jvm_sources_query(label: &str) -> String {
    format!("attr(srcs, \"\\[.+\\]\", kind(\"(java|kt_jvm|scala)_\", deps({label})))")
}

pub fn compiles_rules_dx_sources(cquery: &str) -> bool {
    cquery
        .lines()
        .any(|line| line.trim().trim_start_matches('@').starts_with("rules_dx+"))
}

pub fn java_binary_only(lines: &BTreeSet<String>) -> bool {
    lines
        .iter()
        .all(|line| line.trim_start_matches('_').starts_with("java_binary "))
}

pub fn drop_jar_launchers(
    found: &mut BTreeMap<String, BTreeSet<String>>,
    mut sources: impl FnMut(&str) -> Result<String, String>,
) -> Result<(), String> {
    let mut launchers = Vec::new();
    for (label, lines) in found.iter() {
        if java_binary_only(lines) && !compiles_rules_dx_sources(&sources(label)?) {
            launchers.push(label.clone());
        }
    }
    for label in launchers {
        found.remove(&label);
    }
    Ok(())
}

pub fn problems(
    found: &BTreeMap<String, BTreeSet<String>>,
    allowed: &BTreeSet<String>,
) -> Vec<String> {
    let mut problems = unlisted(found, allowed);
    problems.extend(stale(found, allowed));
    problems
}

pub fn unlisted(
    found: &BTreeMap<String, BTreeSet<String>>,
    allowed: &BTreeSet<String>,
) -> Vec<String> {
    found
        .iter()
        .filter(|(label, _)| !allowed.contains(*label))
        .flat_map(|(_, lines)| lines.iter().map(|line| format!("compiles {line}")))
        .collect()
}

pub fn stale(
    found: &BTreeMap<String, BTreeSet<String>>,
    allowed: &BTreeSet<String>,
) -> Vec<String> {
    allowed
        .iter()
        .filter(|label| !found.contains_key(*label))
        .map(|label| format!("no longer compiled, remove it from the allowlist: {label}"))
        .collect()
}

pub fn consumer_label(label: &str, fixtures: &str) -> String {
    if let Some(rest) = label.strip_prefix(&format!("@@{fixtures}//")) {
        format!("//{rest}")
    } else if let Some(rest) = label
        .strip_prefix("@@//")
        .or_else(|| label.strip_prefix("//"))
    {
        format!("@@rules_dx+//{rest}")
    } else if let Some(rest) = label.strip_prefix("@@+") {
        format!("@@rules_dx++{rest}")
    } else {
        label.to_owned()
    }
}

pub fn root_label(label: &str) -> String {
    if let Some(rest) = label.strip_prefix("@@rules_dx+//") {
        format!("@@//{rest}")
    } else if let Some(rest) = label.strip_prefix("@@rules_dx++") {
        format!("@@+{rest}")
    } else {
        label.to_owned()
    }
}

pub fn consumer_line(line: &str, fixtures: &str) -> String {
    let Some((kind, rest)) = line.split_once(" rule ") else {
        return line.to_owned();
    };
    let (label, tail) = rest.split_once(' ').unwrap_or((rest, ""));
    format!("{kind} rule {} {tail}", consumer_label(label, fixtures))
        .trim_end()
        .to_owned()
}

pub fn guard_aspects(extensions: &BTreeSet<String>) -> (Vec<&'static str>, Vec<&'static str>) {
    let consumer = Consumer::of(extensions);
    let mut check: Vec<&'static str> = Vec::new();
    for command in [Command::Format, Command::Lint, Command::Typecheck] {
        for aspect in aspects_for(command, consumer) {
            if !check.contains(&aspect) {
                check.push(aspect);
            }
        }
    }
    (check, aspects_for(Command::Docs, consumer))
}

pub const DOCS_FOREIGN: &[(&str, &[&str])] = &[("java", &["scala", "dokka", "kotlin"])];

pub fn foreign_docs_labels(cquery: &str, fragments: &[&str]) -> Vec<String> {
    cquery
        .lines()
        .filter_map(|line| line.split_whitespace().next())
        .filter(|label| fragments.iter().any(|fragment| label.contains(fragment)))
        .map(str::to_owned)
        .collect()
}

pub fn wrapper_bzl(rules_dx: &str, check: &[&str], docs: &[&str]) -> String {
    let mut loads = String::new();
    let mut rules = String::from("def _root_impl(_ctx):\n    return []\n");
    for (prefix, aspects) in [("check", check), ("docs", docs)] {
        let mut names = Vec::new();
        for (index, aspect) in aspects.iter().enumerate() {
            let (file, name) = aspect.split_once('%').unwrap_or((aspect, ""));
            let alias = format!("{prefix}_{index}");
            loads.push_str(&format!(
                "load(\"{rules_dx}//{file}\", {alias} = \"{name}\")\n"
            ));
            names.push(alias);
        }
        rules.push_str(&format!(
            "\n{prefix}_root = rule(\n    implementation = _root_impl,\n    attrs = {{\"deps\": attr.label_list(aspects = [{}])}},\n)\n",
            names.join(", ")
        ));
    }
    format!("{loads}\n{rules}")
}

pub fn command_roots(repo: &str, langs: &[&str]) -> Vec<String> {
    dx_families::COMMAND_TARGETS
        .iter()
        .copied()
        .chain(
            langs
                .iter()
                .flat_map(|lang| dx_families::language_commands(lang)),
        )
        .map(|label| format!("{repo}//{}", dx_families::repo_relative(label)))
        .collect()
}

pub fn resolver_roots(langs: &[&str]) -> Vec<String> {
    let roots: BTreeSet<String> = langs
        .iter()
        .copied()
        .flat_map(dx_families::resolvers)
        .collect();
    roots.into_iter().collect()
}

pub fn stub_url(path: &Path) -> String {
    let path = path.to_string_lossy().replace('\\', "/");
    if path.starts_with('/') {
        format!("file://{path}")
    } else {
        format!("file:///{path}")
    }
}

#[derive(Debug, PartialEq)]
pub struct BundleTool {
    pub name: String,
    pub launcher: String,
}

impl BundleTool {
    pub fn hub_target(&self) -> String {
        format!("@@{PREBUILT_HUB_REPO}//:python_tool_{}", self.name)
    }
}

pub fn bundle_tools(text: &str) -> Result<Vec<BundleTool>, String> {
    text.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(
            |line| match line.split_whitespace().collect::<Vec<_>>()[..] {
                [name, launcher] => Ok(BundleTool {
                    name: name.to_owned(),
                    launcher: launcher.to_owned(),
                }),
                _ => Err(format!("want `<name> <launcher>`: {line}")),
            },
        )
        .collect()
}

pub fn stub_bundle(tool: &BundleTool, windows: bool) -> std::io::Result<Vec<u8>> {
    let mut tar = dx_archive::TarWriter::new();
    let launcher = format!("bin/{}", tool.launcher);
    tar.add_file(
        &launcher,
        format!("#!/bin/sh\n# stub {}\nexit 0\n", tool.name).as_bytes(),
        0o755,
    )?;
    if windows {
        tar.add_file(
            &format!("{launcher}.cmd"),
            format!("@rem stub {}\r\n@exit /b 0\r\n", tool.name).as_bytes(),
            0o755,
        )?;
    }
    tar.finish()
}

pub fn wrapper_build(targets: &[&str]) -> String {
    let deps: String = targets
        .iter()
        .map(|target| format!("        \"{target}\",\n"))
        .collect();
    let mut build = String::from("load(\":defs.bzl\", \"check_root\", \"docs_root\")\n");
    for name in ["check", "docs"] {
        build.push_str(&format!(
            "\n{name}_root(\n    name = \"{name}\",\n    testonly = True,\n    deps = [\n{deps}    ],\n)\n"
        ));
    }
    build
}

pub fn release_platform(key: &str) -> Option<(&str, &str)> {
    let (os, cpu) = key.split_once('_')?;
    Some((os, if cpu == "arm64" { "aarch64" } else { cpu }))
}

pub fn target_guard_bzl(rules_dx: &str) -> String {
    format!(
        "_PLATFORMS = Label(\"{rules_dx}//tools/platforms:BUILD.bazel\")\n\n\
         def _platforms_impl(_settings, attr):\n    return {{key: {{\"//command_line_option:platforms\": [str(_PLATFORMS.same_package_label(key))]}} for key in attr.keys}}\n\n\
         _platforms = transition(\n    implementation = _platforms_impl,\n    inputs = [],\n    outputs = [\"//command_line_option:platforms\"],\n)\n\n\
         def _root_impl(_ctx):\n    return []\n\n\
         target_root = rule(\n    implementation = _root_impl,\n    attrs = {{\n        \"keys\": attr.string_list(),\n        \"deps\": attr.label_list(cfg = _platforms, allow_files = True),\n    }},\n)\n"
    )
}

pub struct TargetRoot {
    pub tool: String,
    pub keys: Vec<String>,
    pub targets: Vec<String>,
}

pub fn target_guard_build(roots: &[TargetRoot]) -> String {
    let quoted = |items: &[String]| -> String {
        items
            .iter()
            .map(|item| format!("        \"{item}\",\n"))
            .collect()
    };
    let mut build = String::from("load(\":defs.bzl\", \"target_root\")\n");
    for root in roots {
        build.push_str(&format!(
            "\ntarget_root(\n    name = \"{}\",\n    testonly = True,\n    keys = [\n{}    ],\n    deps = [\n{}    ],\n)\n",
            root.tool,
            quoted(&root.keys),
            quoted(&root.targets)
        ));
    }
    let names: Vec<String> = roots.iter().map(|root| format!(":{}", root.tool)).collect();
    build.push_str(&format!(
        "\nfilegroup(\n    name = \"targets\",\n    testonly = True,\n    srcs = [\n{}    ],\n)\n",
        quoted(&names)
    ));
    build
}

pub fn target_repo(tool: &str, key: &str) -> Option<String> {
    let (os, cpu) = release_platform(key)?;
    Some(format!(
        "rules_dx++dx_prebuilt+dx_{tool}_prebuilt_{os}_{cpu}"
    ))
}

fn cquery_repos(cquery: &str) -> BTreeSet<&str> {
    cquery
        .lines()
        .filter_map(|line| {
            line.split_whitespace()
                .nth(2)?
                .strip_prefix("@@")?
                .split_once("//")
        })
        .map(|(repo, _)| repo)
        .collect()
}

pub fn upstream_rustfmt_repos(cquery: &str) -> Vec<String> {
    cquery_repos(cquery)
        .into_iter()
        .filter(|repo| repo.starts_with(UPSTREAM_RUSTFMT_REPO))
        .map(|repo| {
            format!("resolves rules_rust's own rustfmt instead of the rules_dx pin: @@{repo}")
        })
        .collect()
}

pub fn missing_target_repos(cquery: &str, roots: &[TargetRoot]) -> Vec<String> {
    let repos = cquery_repos(cquery);
    roots
        .iter()
        .flat_map(|root| {
            root.keys
                .iter()
                .map(move |key| (root.tool.as_str(), key.as_str()))
        })
        .filter_map(|(tool, key)| match target_repo(tool, key) {
            Some(repo) if repos.contains(repo.as_str()) => None,
            Some(repo) => Some(format!("{tool} on {key} does not select @@{repo}")),
            None => Some(format!("{tool}: {key} is no registry platform key")),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn release_keys_map_to_platforms_constraints() {
        assert_eq!(release_platform("linux_x86_64"), Some(("linux", "x86_64")));
        assert_eq!(
            release_platform("windows_arm64"),
            Some(("windows", "aarch64"))
        );
        assert_eq!(release_platform("any"), None);
        assert_eq!(
            target_repo("runtime", "macos_arm64").as_deref(),
            Some("rules_dx++dx_prebuilt+dx_runtime_prebuilt_macos_aarch64")
        );
    }

    #[test]
    fn the_target_guard_splits_each_tool_over_its_keys() {
        let bzl = target_guard_bzl("@rules_dx");
        assert!(
            bzl.starts_with("_PLATFORMS = Label(\"@rules_dx//tools/platforms:BUILD.bazel\")\n")
        );
        assert!(bzl.contains("[str(_PLATFORMS.same_package_label(key))]"));
        assert!(bzl.contains("\"deps\": attr.label_list(cfg = _platforms, allow_files = True)"));
        let roots = [TargetRoot {
            tool: "runtime".to_owned(),
            keys: vec!["linux_x86_64".to_owned(), "windows_arm64".to_owned()],
            targets: vec!["@@rules_dx++dx_prebuilt+dx_prebuilt//:runtime".to_owned()],
        }];
        let build = target_guard_build(&roots);
        assert!(build.starts_with("load(\":defs.bzl\", \"target_root\")\n"));
        assert!(build.contains(
            "name = \"runtime\",\n    testonly = True,\n    keys = [\n        \"linux_x86_64\",\n        \"windows_arm64\",\n    ],\n    deps = [\n        \"@@rules_dx++dx_prebuilt+dx_prebuilt//:runtime\",\n    ],"
        ));
        assert!(build.contains(
            "name = \"targets\",\n    testonly = True,\n    srcs = [\n        \":runtime\",\n    ],"
        ));
        let cquery = "native_binary rule @@rules_dx++dx_prebuilt+dx_prebuilt//:runtime_linux_x86_64 (abc)\n\
                      source file @@rules_dx++dx_prebuilt+dx_runtime_prebuilt_linux_x86_64//file:runtime (null)\n";
        assert_eq!(
            missing_target_repos(cquery, &roots),
            [
                "runtime on windows_arm64 does not select @@rules_dx++dx_prebuilt+dx_runtime_prebuilt_windows_aarch64"
            ]
        );
    }

    #[test]
    fn rules_rust_rustfmt_repos_are_reported() {
        let cquery = "rustfmt_toolchain rule @@rules_rust++rust+rustfmt_nightly-2026-01-01__x86_64-unknown-linux-gnu_tools//:rustfmt_toolchain (abc)\n\
                      rustfmt_toolchain rule @@rules_dx++rust_toolchains+rustfmt_1.99.1__x86_64-unknown-linux-gnu_tools//:rustfmt_toolchain (abc)\n\
                      rust_toolchain rule @@rules_rust++rust+rust_linux_x86_64__x86_64-unknown-linux-gnu__stable_tools//:rust_toolchain (abc)\n";
        assert_eq!(
            upstream_rustfmt_repos(cquery),
            [
                "resolves rules_rust's own rustfmt instead of the rules_dx pin: @@rules_rust++rust+rustfmt_nightly-2026-01-01__x86_64-unknown-linux-gnu_tools"
            ]
        );
    }

    #[test]
    fn a_java_binary_without_rules_dx_sources_launches_jars() {
        assert_eq!(
            jvm_sources_query("@@rules_dx+//t:detekt"),
            "attr(srcs, \"\\[.+\\]\", kind(\"(java|kt_jvm|scala)_\", deps(@@rules_dx+//t:detekt)))"
        );
        assert!(java_binary_only(&BTreeSet::from([
            "java_binary rule @@rules_dx+//t:detekt (abc)".to_owned(),
            "java_binary rule @@rules_dx+//t:detekt (exec)".to_owned(),
        ])));
        assert!(!java_binary_only(&BTreeSet::from([
            "rust_binary rule @@rules_dx+//cli/cli:dx (abc)".to_owned(),
        ])));
        assert!(!compiles_rules_dx_sources(
            "@@rules_java+//toolchains:singlejar (exec)\n"
        ));
        assert!(compiles_rules_dx_sources(
            "@@rules_dx+//java/private/quality/tools/javac_check:javac_check_lib (abc)\n"
        ));
    }

    fn launchers() -> BTreeMap<String, BTreeSet<String>> {
        BTreeMap::from([
            (
                "@@rules_dx+//t:detekt".to_owned(),
                BTreeSet::from(["java_binary rule @@rules_dx+//t:detekt (abc)".to_owned()]),
            ),
            (
                "@@rules_dx+//t:javac_check".to_owned(),
                BTreeSet::from(["java_binary rule @@rules_dx+//t:javac_check (abc)".to_owned()]),
            ),
            (
                "@@rules_dx+//cli/cli:dx".to_owned(),
                BTreeSet::from(["rust_binary rule @@rules_dx+//cli/cli:dx (abc)".to_owned()]),
            ),
        ])
    }

    #[test]
    fn drop_jar_launchers_keeps_binaries_with_rules_dx_sources() {
        let mut found = launchers();
        let mut asked = Vec::new();
        drop_jar_launchers(&mut found, |label| {
            asked.push(label.to_owned());
            Ok(if label.ends_with(":javac_check") {
                "@@rules_dx+//t:javac_check_lib (abc)\n".to_owned()
            } else {
                "@@rules_java+//toolchains:singlejar (exec)\n".to_owned()
            })
        })
        .expect("no cquery error");
        assert_eq!(
            found.keys().collect::<Vec<_>>(),
            ["@@rules_dx+//cli/cli:dx", "@@rules_dx+//t:javac_check"]
        );
        assert_eq!(
            asked,
            ["@@rules_dx+//t:detekt", "@@rules_dx+//t:javac_check"]
        );
    }

    #[test]
    fn drop_jar_launchers_passes_up_a_cquery_error() {
        let mut found = launchers();
        assert_eq!(
            drop_jar_launchers(&mut found, |_| Err("cquery failed".to_owned())),
            Err("cquery failed".to_owned())
        );
        assert_eq!(found, launchers());
    }

    #[test]
    fn root_label_inverts_consumer_label() {
        let fixtures = "+_repo_rules+dx_api_fixtures";
        for root in [
            "@@//java/private/quality/tools/kotlinc_check:kotlinc_check",
            "@@+dx_prebuilt+dx_prebuilt//:javac_check",
            "@@rules_java+//toolchains:singlejar",
        ] {
            assert_eq!(root_label(&consumer_label(root, fixtures)), root);
        }
        assert_eq!(
            root_label("@@rules_dx++dx_prebuilt+dx_prebuilt//:javac_check"),
            "@@+dx_prebuilt+dx_prebuilt//:javac_check"
        );
    }

    #[test]
    fn bundle_tools_read_the_name_and_launcher() {
        let tools =
            bundle_tools("ansible_lint_tool ansible_lint\nyamllint yamllint\n\n").expect("parses");
        assert_eq!(
            tools,
            [
                BundleTool {
                    name: "ansible_lint_tool".to_owned(),
                    launcher: "ansible_lint".to_owned(),
                },
                BundleTool {
                    name: "yamllint".to_owned(),
                    launcher: "yamllint".to_owned(),
                },
            ]
        );
        assert_eq!(
            tools[1].hub_target(),
            "@@rules_dx++dx_prebuilt+dx_prebuilt//:python_tool_yamllint"
        );
        assert!(bundle_tools("yamllint\n").is_err());
        assert!(bundle_tools("ansible_lint_tool ansible_lint windows_arm64\n").is_err());
    }

    #[test]
    fn the_stub_bundle_holds_the_one_tool_launcher() {
        let tools = bundle_tools("cfn_lint cfn_lint\n").expect("parses");
        let names = |windows| {
            let archive = stub_bundle(&tools[0], windows).expect("writes");
            let mut names = Vec::new();
            dx_archive::visit(
                std::io::Cursor::new(archive),
                dx_archive::Format::TarGz,
                dx_archive::Limits::default(),
                |name, _, _| {
                    names.push(name.to_owned());
                    Ok(())
                },
            )
            .expect("reads");
            names
        };
        assert_eq!(names(false), ["bin/cfn_lint"]);
        assert_eq!(names(true), ["bin/cfn_lint", "bin/cfn_lint.cmd"]);
    }

    #[test]
    fn stub_url_has_three_slashes_before_a_drive() {
        assert_eq!(
            stub_url(Path::new(r"C:\t\stubs\go")),
            "file:///C:/t/stubs/go"
        );
        assert_eq!(
            stub_url(Path::new(r"C:/t/_tmp\stubs\go")),
            "file:///C:/t/_tmp/stubs/go"
        );
        assert_eq!(stub_url(Path::new("/opt/stubs/go")), "file:///opt/stubs/go");
    }

    #[test]
    fn command_roots_name_the_shared_and_language_targets() {
        assert_eq!(
            command_roots("@rules_dx", &["go", "rust"]),
            [
                "@rules_dx//dx:generate",
                "@rules_dx//dx:generate_check",
                "@rules_dx//deploy/private/release:cosign",
                "@rules_dx//core/quality/artifacts:gitleaks",
                "@rules_dx//core/quality/artifacts:trivy",
                "@rules_dx//dx/launch:dx",
                "@rules_dx//dx:env",
                "@rules_dx//dx:codegen",
                "@rules_dx//tools/docs/site:scope_tools",
                "@rules_dx//go/private/tools:go",
                "@rules_dx//go/private/ide:gopackagesdriver",
                "@rules_dx//rust/private/ide:discover",
                "@rules_dx//rust/private/ide:flycheck",
            ]
        );
        assert!(command_roots("", &[]).contains(&"//dx/launch:dx".to_owned()));
    }

    #[test]
    fn a_rules_dx_binary_behind_a_command_root_fails_the_guards() {
        let list = allowlist(include_str!("prebuilt_guard_allowlist.txt")).unwrap();

        assert!(
            command_roots("@@rules_dx+", &["go"])
                .contains(&"@@rules_dx+//go/private/tools:go".to_owned())
        );
        let nested = compiled_binaries(
            "alias rule @@rules_dx+//go/private/tools:go (abc)\n\
             go_binary rule @@rules_dx+//go/private/tools:go_source (exec)\n",
        );
        assert_eq!(
            unlisted(&nested, &list.labels_for(&["go"])),
            ["compiles go_binary rule @@rules_dx+//go/private/tools:go_source (exec)"]
        );

        assert!(command_roots("", &["dart"]).contains(&"//dart/private/tools:dart".to_owned()));
        let in_graph = compiled_binaries(&consumer_line(
            "rust_binary rule @@//dart/private/tools:dart_source (exec)",
            "+_repo_rules+dx_api_fixtures",
        ));
        assert_eq!(
            unlisted(&in_graph, &list.labels_for(&["dart"])),
            ["compiles rust_binary rule @@rules_dx+//dart/private/tools:dart_source (exec)"]
        );
    }

    #[test]
    fn resolver_roots_name_the_hub_resolvers_of_the_languages() {
        assert_eq!(
            resolver_roots(&["go", "zig", "perl", "d", "zig", "dart", "csharp"]),
            [
                "@rules_dx//csharp/private/tools/lock",
                "@rules_dx//d/private/tools/lock",
                "@rules_dx//dart/private/tools/lock",
                "@rules_dx//perl/private/tools/lock",
                "@rules_dx//zig/private/tools/lock",
            ]
        );
        assert!(resolver_roots(&["go", "kotlin"]).is_empty());
    }

    #[test]
    fn allowlist_lines_need_a_kind_and_a_reason() {
        let list = allowlist(
            "# header\nlabel @@rules_dx+//a:b  # why\nlabel @@rules_dx+//l:c lua  # lua only\n\n",
        )
        .expect("parses");
        assert_eq!(
            list,
            Allowlist {
                labels: BTreeMap::from([
                    ("@@rules_dx+//a:b".to_owned(), BTreeSet::new()),
                    (
                        "@@rules_dx+//l:c".to_owned(),
                        BTreeSet::from(["lua".to_owned()])
                    ),
                ]),
                repos: BTreeMap::new(),
            }
        );
        assert_eq!(
            list.labels_for(&["go"]),
            BTreeSet::from(["@@rules_dx+//a:b".to_owned()])
        );
        assert_eq!(
            list.labels_for(&["lua"]),
            BTreeSet::from(["@@rules_dx+//a:b".to_owned(), "@@rules_dx+//l:c".to_owned()])
        );
        assert_eq!(
            list.labels_for(&["go", "lua"]),
            BTreeSet::from(["@@rules_dx+//a:b".to_owned(), "@@rules_dx+//l:c".to_owned()])
        );
        assert!(allowlist("label @@rules_dx+//a:b\n").is_err());
        assert!(allowlist("tool x # why\n").is_err());
        assert!(allowlist("untagged python_tools # why\n").is_err());
        let repos =
            allowlist("repo rules_dx++dx_pins+rules_scala scala  # upstream\n").expect("parses");
        assert_eq!(
            repos.repos_for(&["scala"]),
            BTreeSet::from(["rules_dx++dx_pins+rules_scala".to_owned()])
        );
        assert!(repos.repos_for(&["java"]).is_empty());
        assert!(repos.labels_for(&["scala"]).is_empty());
        assert!(allowlist("repo rules_dx++dx_pins+rules_scala  # no language\n").is_err());
        assert!(allowlist("repo rules_dx++dx_pins+dx_selene_src lua  # tool\n").is_err());
        assert!(allowlist("repo rules_dx+ scala  # main repo\n").is_err());
        assert!(allowlist("repo rules_dx++dx_pins+rules_ scala  # no name\n").is_err());
    }

    #[test]
    fn rule_set_repos_drop_their_binaries_only() {
        let mut found = compiled_binaries(
            "\
scala_binary rule @@rules_dx++dx_pins+rules_scala//src/java/io/bazel/rulesscala/exe:exe (exec)
rust_binary rule @@rules_dx++dx_pins+dx_selene_src//:selene (exec)
rust_binary rule @@rules_dx+//cli/cli:dx (abc)
",
        );
        let matched = drop_rule_set_repos(
            &mut found,
            &BTreeSet::from(["rules_dx++dx_pins+rules_scala".to_owned()]),
        );
        assert_eq!(
            matched,
            BTreeSet::from(["rules_dx++dx_pins+rules_scala".to_owned()])
        );
        assert_eq!(
            found.keys().cloned().collect::<Vec<_>>(),
            [
                "@@rules_dx++dx_pins+dx_selene_src//:selene",
                "@@rules_dx+//cli/cli:dx",
            ]
        );
    }

    #[test]
    fn only_rules_dx_compiled_binaries_count() {
        let cquery = "\
    rust_binary rule @@rules_dx+//cli/cli:dx (abc)
    go_binary rule @@rules_dx++dx_gazelle+dx_gazelle//:gazelle (exec)
    native_binary rule @@rules_dx++dx_prebuilt+dx_prebuilt//:selene_linux_x86_64 (abc)
    sh_binary rule @@rules_dx+//tools:stub (abc)
    go_binary rule @@rules_go+//go/tools/builders:builder (exec)
    go_library rule @@rules_dx+//gazelle/go:go (abc)
    rust_binary rule @@rules_dx++crate+dx_crates__anyhow-1.0.104//:_bs_ (abc)
    java_binary rule @@rules_dx++dx_prebuilt+dx_prebuilt//:javac_check (exec)
    java_binary rule @@rules_dx+//java/private/quality/tools/javac_check:javac_check_upstream (exec)
    source file @@rules_dx+//cli/cli:main.rs (null)
    ";
        let found = compiled_binaries(cquery);
        assert_eq!(
            found.keys().cloned().collect::<Vec<_>>(),
            [
                "@@rules_dx++dx_gazelle+dx_gazelle//:gazelle",
                "@@rules_dx+//cli/cli:dx",
                "@@rules_dx+//java/private/quality/tools/javac_check:javac_check_upstream",
            ]
        );
        let allowed = BTreeSet::from([
            "@@rules_dx+//cli/cli:dx".to_owned(),
            "@@rules_dx+//gone:tool".to_owned(),
        ]);
        assert_eq!(
            problems(&found, &allowed),
            [
                "compiles go_binary rule @@rules_dx++dx_gazelle+dx_gazelle//:gazelle (exec)",
                "compiles java_binary rule @@rules_dx+//java/private/quality/tools/javac_check:javac_check_upstream (exec)",
                "no longer compiled, remove it from the allowlist: @@rules_dx+//gone:tool",
            ]
        );
    }

    #[test]
    fn the_wrapper_carries_each_aspect_on_its_deps() {
        let bzl = wrapper_bzl(
            "@rules_dx",
            &["go/private/quality:go.bzl%real_go_lint_aspect"],
            &["tools/docs/go:aspect.bzl%real_go_docs_aspect"],
        );
        assert_eq!(
            bzl,
            "load(\"@rules_dx//go/private/quality:go.bzl\", check_0 = \"real_go_lint_aspect\")\n\
             load(\"@rules_dx//tools/docs/go:aspect.bzl\", docs_0 = \"real_go_docs_aspect\")\n\
             \n\
             def _root_impl(_ctx):\n    return []\n\
             \n\
             check_root = rule(\n    implementation = _root_impl,\n    attrs = {\"deps\": attr.label_list(aspects = [check_0])},\n)\n\
             \n\
             docs_root = rule(\n    implementation = _root_impl,\n    attrs = {\"deps\": attr.label_list(aspects = [docs_0])},\n)\n"
        );
        let build = wrapper_build(&["//a:b"]);
        assert!(build.contains(
            "    name = \"check\",\n    testonly = True,\n    deps = [\n        \"//a:b\",\n    ],"
        ));
        assert!(build.contains("docs_root(\n    name = \"docs\""));
    }

    #[test]
    fn guard_aspects_follow_the_consumer_languages() {
        let go = BTreeSet::from([".go".to_owned()]);
        let (check, docs) = guard_aspects(&go);
        assert!(check.contains(&"go/private/quality:go.bzl%real_go_lint_aspect"));
        assert!(docs.contains(&"tools/docs/go:aspect.bzl%real_go_docs_aspect"));
        assert!(!check.iter().chain(&docs).any(|label| label.contains("jvm")));
        let java = BTreeSet::from([".java".to_owned()]);
        let (check, docs) = guard_aspects(&java);
        assert!(
            check
                .iter()
                .any(|label| label.ends_with("%real_jvm_typecheck_aspect"))
        );
        assert!(
            docs.iter()
                .any(|label| label.ends_with("%real_jvm_docs_aspect"))
        );
        assert!(
            !docs
                .iter()
                .any(|label| label.contains("scala") || label.contains("kotlin"))
        );
        assert!(
            !check
                .iter()
                .any(|label| label.starts_with("kotlin/private/quality"))
        );
        let kotlin = BTreeSet::from([".kt".to_owned()]);
        let (check, _) = guard_aspects(&kotlin);
        assert!(
            check
                .iter()
                .any(|label| label.ends_with("%real_kotlin_typecheck_aspect"))
        );
    }

    #[test]
    fn java_docs_list_scala_and_kotlin_as_foreign() {
        assert_eq!(
            DOCS_FOREIGN
                .iter()
                .find(|(lang, _)| *lang == "java")
                .map(|(_, fragments)| *fragments),
            Some(&["scala", "dokka", "kotlin"][..])
        );
    }

    #[test]
    fn foreign_docs_labels_keep_only_matching_labels() {
        let cquery = "@@rules_dx++dx_prebuilt+dx_prebuilt//:javadoc_extract (abc)\n\
                      @@rules_dx++dx_prebuilt+dx_prebuilt//:scaladoc_extract (abc)\n\
                      @@rules_scala_config//:scala_version (def)\n\
                      @@rules_dx++dx_prebuilt+dx_prebuilt//:dokka_extract (abc)\n\
                      \n";
        assert_eq!(
            foreign_docs_labels(cquery, &["scala", "dokka", "kotlin"]),
            [
                "@@rules_dx++dx_prebuilt+dx_prebuilt//:scaladoc_extract",
                "@@rules_scala_config//:scala_version",
                "@@rules_dx++dx_prebuilt+dx_prebuilt//:dokka_extract",
            ]
        );
        assert_eq!(foreign_docs_labels(cquery, &["kotlin"]), [] as [&str; 0]);
    }

    #[test]
    fn root_mode_labels_map_to_consumer_labels() {
        let fixtures = "+_repo_rules+dx_api_fixtures";
        assert_eq!(
            consumer_label(
                "@@+_repo_rules+dx_api_fixtures//rego/tests/consumer:greet",
                fixtures
            ),
            "//rego/tests/consumer:greet"
        );
        assert_eq!(
            consumer_label("@@//cli/runtime:dx_runtime", fixtures),
            "@@rules_dx+//cli/runtime:dx_runtime"
        );
        assert_eq!(
            consumer_label("//cli/cli:dx", fixtures),
            "@@rules_dx+//cli/cli:dx"
        );
        assert_eq!(
            consumer_label("@@+dx_prebuilt+dx_prebuilt//:javac_check", fixtures),
            "@@rules_dx++dx_prebuilt+dx_prebuilt//:javac_check"
        );
        assert_eq!(
            consumer_label("@@rules_go+//go/tools/builders:builder", fixtures),
            "@@rules_go+//go/tools/builders:builder"
        );
        assert_eq!(
            consumer_line(
                "rust_binary rule @@//cli/runtime:dx_runtime (abc)",
                fixtures
            ),
            "rust_binary rule @@rules_dx+//cli/runtime:dx_runtime (abc)"
        );
        assert_eq!(
            consumer_line("source file @@//a:b.rs (null)", fixtures),
            "source file @@//a:b.rs (null)"
        );
        let found = compiled_binaries(&consumer_line(
            "java_binary rule @@+dx_prebuilt+dx_prebuilt//:javac_check (exec)",
            fixtures,
        ));
        assert!(found.is_empty());
    }

    #[test]
    fn stale_and_unlisted_split_the_problems() {
        let found = BTreeMap::from([(
            "@@rules_dx+//a:b".to_owned(),
            BTreeSet::from(["rust_binary rule @@rules_dx+//a:b (abc)".to_owned()]),
        )]);
        let allowed = BTreeSet::from(["@@rules_dx+//gone:tool".to_owned()]);
        assert_eq!(
            unlisted(&found, &allowed),
            ["compiles rust_binary rule @@rules_dx+//a:b (abc)"]
        );
        assert_eq!(
            stale(&found, &allowed),
            ["no longer compiled, remove it from the allowlist: @@rules_dx+//gone:tool"]
        );
    }

    #[test]
    fn an_unused_repo_line_is_stale() {
        let repos = BTreeSet::from([
            "rules_dx++dx_pins+rules_scala".to_owned(),
            "rules_dx++dx_pins+rules_ruby".to_owned(),
        ]);
        let matched = BTreeSet::from(["rules_dx++dx_pins+rules_scala".to_owned()]);
        assert_eq!(
            stale_repos(&repos, &matched),
            ["no longer compiled, remove it from the allowlist: repo rules_dx++dx_pins+rules_ruby"]
        );
    }
}
