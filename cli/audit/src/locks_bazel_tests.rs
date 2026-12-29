use super::*;

const REGISTRY: &str = "https://bcr.bazel.build";
const DIGEST_A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const DIGEST_B: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
const ARCHIVE_SHA: &str = "cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc";

const HTTP_FILE: &str = "@@bazel_tools//tools/build_defs/repo:http.bzl%http_file";
const EXT_A: &str = "@@rules_a+//:ext.bzl%a";
const EXT_B: &str = "@@rules_b+//:ext.bzl%b";

fn no_includes(label: &str) -> Result<String, DxError> {
    Err(DxError::failure(format!("no include {label}")))
}

fn inputs_of(module: &str, lock_text: &str) -> Result<Vec<BazelInput>, DxError> {
    parse_bazel_inputs(module, lock_text, &no_includes).map(|inventory| inventory.inputs)
}

fn modules_of(module: &str, lock_text: &str) -> Result<Vec<LockedPackage>, DxError> {
    Ok(inputs_of(module, lock_text)?
        .iter()
        .map(BazelInput::locked)
        .collect())
}

fn lock(modules: &[(&str, &str)]) -> String {
    let mut hashes = serde_json::Map::new();
    hashes.extend([(
        format!("{REGISTRY}/bazel_registry.json"),
        serde_json::json!(DIGEST_B),
    )]);
    for &(name, version) in modules {
        hashes.extend([(
            format!("{REGISTRY}/modules/{name}/{version}/MODULE.bazel"),
            serde_json::json!(DIGEST_B),
        )]);
        hashes.extend([(
            format!("{REGISTRY}/modules/{name}/{version}/source.json"),
            serde_json::json!(DIGEST_A),
        )]);
    }
    serde_json::json!({"lockFileVersion": 28u32, "registryFileHashes": hashes}).to_string()
}

#[test]
fn registry_modules_come_from_source_json_entries_with_origin_and_digest() {
    let module = "bazel_dep(name = \"rules_cc\", version = \"0.2.0\")\n";
    let inputs = inputs_of(
        module,
        &lock(&[("rules_cc", "0.2.1"), ("platforms", "1.0.0")]),
    )
    .expect("parses");
    let names: Vec<(&str, &str)> = inputs
        .iter()
        .map(|input| (input.name.as_str(), input.version.as_str()))
        .collect();
    assert_eq!(names, vec![("platforms", "1.0.0"), ("rules_cc", "0.2.1")]);
    let cc = &inputs[1];
    assert_eq!(cc.source, BazelSource::Registry);
    assert_eq!(cc.origin, REGISTRY);
    assert_eq!(
        cc.digest.as_deref(),
        Some(format!("source.json sha256:{DIGEST_A}").as_str())
    );
    assert_eq!(
        cc.provenance(),
        format!("registry {REGISTRY} source.json sha256:{DIGEST_A}")
    );
}

#[test]
fn a_module_fetched_but_not_selected_is_not_inventoried() {
    let lock_text = lock(&[("rules_cc", "0.2.1")]);
    let mut root: serde_json::Value = serde_json::from_str(&lock_text).expect("json");
    root["registryFileHashes"][format!("{REGISTRY}/modules/rules_cc/0.1.0/MODULE.bazel")] =
        serde_json::json!(DIGEST_B);
    let inputs = inputs_of("", &root.to_string()).expect("parses");
    assert_eq!(inputs.len(), 1);
    assert_eq!(inputs[0].version, "0.2.1");
}

#[test]
fn locked_packages_are_bazel_set_members_with_provenance_location() {
    let packages = modules_of("", &lock(&[("platforms", "1.0.0")])).expect("parses");
    assert_eq!(packages.len(), 1);
    assert_eq!(packages[0].set, "bazel");
    assert_eq!(packages[0].source, PackageSource::Registry);
    assert_eq!(
        packages[0].location.as_deref(),
        Some(format!("registry {REGISTRY} source.json sha256:{DIGEST_A}").as_str())
    );
}

#[test]
fn a_higher_selected_version_is_accepted() {
    let module = "bazel_dep(name = \"rules_cc\", version = \"0.2.0\")\n";
    drop(inputs_of(module, &lock(&[("rules_cc", "0.2.1")])).expect("parses"));
}

#[test]
fn archive_override_replaces_the_registry_identity_with_the_archive_facts() {
    let module = r#"
bazel_dep(name = "rules_foo", version = "1.2.3")
archive_override(
    module_name = "rules_foo",
    urls = ["https://example.com/rules_foo.tar.gz", "https://mirror.example.com/rules_foo.tar.gz"],
    integrity = "sha256-AAAA",
    patches = ["//patches:fix.patch"],
)
"#;
    let inputs = inputs_of(module, &lock(&[])).expect("parses");
    assert_eq!(inputs.len(), 1);
    let input = &inputs[0];
    assert_eq!(input.name, "rules_foo");
    assert_eq!(input.version, "1.2.3");
    assert_eq!(input.source, BazelSource::ArchiveOverride);
    assert_eq!(input.origin, "https://example.com/rules_foo.tar.gz");
    assert_eq!(input.digest.as_deref(), Some("sha256-AAAA"));
    assert!(input.patched);
    assert_eq!(
        input.provenance(),
        "archive_override https://example.com/rules_foo.tar.gz sha256-AAAA patched"
    );
}

#[test]
fn git_override_is_a_git_package_pinned_to_its_commit() {
    let module = r#"
bazel_dep(name = "rules_bar", version = "0.1.0")
git_override(module_name = "rules_bar", remote = "https://example.com/rules_bar.git", commit = "0123456789abcdef")
"#;
    let packages = modules_of(module, &lock(&[])).expect("parses");
    assert_eq!(packages.len(), 1);
    assert_eq!(
        packages[0].source,
        PackageSource::Git("https://example.com/rules_bar.git".to_owned())
    );
    assert_eq!(packages[0].version, "0123456789abcdef");
    assert_eq!(
        packages[0].location.as_deref(),
        Some("git_override https://example.com/rules_bar.git commit:0123456789abcdef")
    );
}

#[test]
fn local_path_override_is_a_directory() {
    let module = r#"
bazel_dep(name = "rules_baz", version = "0.0.0")
local_path_override(module_name = "rules_baz", path = "../rules_baz")
"#;
    let packages = modules_of(module, &lock(&[])).expect("parses");
    assert_eq!(packages.len(), 1);
    assert_eq!(
        packages[0].source,
        PackageSource::Directory("../rules_baz".to_owned())
    );
}

#[test]
fn single_version_override_marks_the_registry_module_patched() {
    let module = r#"
bazel_dep(name = "rules_cc", version = "0.2.0")
single_version_override(module_name = "rules_cc", patches = ["//p:a.patch"], patch_strip = 1)
"#;
    let inputs = inputs_of(module, &lock(&[("rules_cc", "0.2.0")])).expect("parses");
    assert_eq!(inputs.len(), 1);
    assert!(inputs[0].patched);
    assert_eq!(inputs[0].source, BazelSource::Registry);
}

#[test]
fn http_archives_declared_through_use_repo_rule_are_inventoried_by_digest() {
    let module = format!(
        r#"
_http_archive = use_repo_rule("@bazel_tools//tools/build_defs/repo:http.bzl", "http_archive")
_custom = use_repo_rule("//tools:repos.bzl", "custom_repo")
_http_archive(
    name = "tool_linux",
    urls = ["https://example.com/tool-1.0.tar.gz"],
    sha256 = "{ARCHIVE_SHA}",
)
_custom(name = "not_an_archive")
"#
    );
    let inputs = inputs_of(&module, &lock(&[])).expect("parses");
    assert_eq!(inputs.len(), 2);
    let input = inputs
        .iter()
        .find(|candidate| candidate.name == "tool_linux")
        .expect("tool_linux");
    assert_eq!(input.source, BazelSource::HttpArchive);
    assert_eq!(input.origin, "https://example.com/tool-1.0.tar.gz");
    assert_eq!(input.version, format!("sha256:{ARCHIVE_SHA}"));
}

#[test]
fn custom_repo_rules_are_inventoried_as_repo_rule_inputs() {
    let module = r#"
_git = use_repo_rule("@bazel_tools//tools/build_defs/repo:git.bzl", "git_repository")
_git(name = "tool_src", remote = "https://example.com/tool.git", commit = "abc123")
_custom = use_repo_rule("//tools:repos.bzl", "custom_repo")
_custom(name = "loose")
"#;
    let inputs = inputs_of(module, &lock(&[])).expect("parses");
    assert_eq!(inputs.len(), 2);
    assert!(
        inputs
            .iter()
            .all(|input| input.source == BazelSource::RepoRule)
    );
    let git = inputs
        .iter()
        .find(|input| input.name == "tool_src")
        .expect("git");
    assert_eq!(git.origin, "https://example.com/tool.git");
    assert_eq!(git.digest.as_deref(), Some("commit:abc123"));
    let loose = inputs
        .iter()
        .find(|input| input.name == "loose")
        .expect("loose");
    assert_eq!(loose.version, "unpinned");
    assert_eq!(loose.origin, "//tools:repos.bzl custom_repo");
}

#[test]
fn included_segments_are_read() {
    let module = "include(\"//:deps.MODULE.bazel\")\n";
    let read = |label: &str| -> Result<String, DxError> {
        assert_eq!(label, "//:deps.MODULE.bazel");
        Ok("bazel_dep(name = \"rules_bar\", version = \"0.1.0\")\ngit_override(module_name = \"rules_bar\", remote = \"https://example.com/bar.git\", commit = \"abc123\")\n".to_owned())
    };
    let inputs = parse_bazel_inputs(module, &lock(&[]), &read)
        .expect("parses")
        .inputs;
    assert_eq!(inputs.len(), 1);
    assert_eq!(inputs[0].name, "rules_bar");
    assert_eq!(inputs[0].source, BazelSource::GitOverride);
}

#[test]
fn a_single_version_override_pin_sets_the_declared_floor() {
    let module = r#"
bazel_dep(name = "rules_cc", version = "2.0")
single_version_override(module_name = "rules_cc", version = "1.5")
"#;
    drop(inputs_of(module, &lock(&[("rules_cc", "1.5")])).expect("parses"));
}

#[test]
fn archive_override_accepts_a_single_url_string() {
    let module = format!(
        r#"
bazel_dep(name = "rules_foo", version = "1.2.3")
archive_override(module_name = "rules_foo", urls = "https://example.com/foo.tar.gz", sha256 = "{ARCHIVE_SHA}")
"#
    );
    let inputs = inputs_of(&module, &lock(&[])).expect("parses");
    assert_eq!(inputs[0].origin, "https://example.com/foo.tar.gz");
}

fn lock_with_extensions(extensions: serde_json::Value) -> String {
    let mut root: serde_json::Value = serde_json::from_str(&lock(&[])).expect("json");
    root["moduleExtensions"] = extensions;
    root.to_string()
}

fn general(specs: &serde_json::Value) -> serde_json::Value {
    serde_json::json!({"general": {"bzlTransitiveDigest": "x", "generatedRepoSpecs": specs}})
}

fn spec(attributes: &serde_json::Value) -> serde_json::Value {
    serde_json::json!({"repoRuleId": HTTP_FILE, "attributes": attributes})
}

fn extension_inputs_of(extensions: serde_json::Value) -> Result<Vec<BazelInput>, DxError> {
    inputs_of("", &lock_with_extensions(extensions))
}

#[test]
fn extension_repos_with_urls_are_listed_with_origin_and_digest() {
    let inputs = extension_inputs_of(serde_json::json!({
        EXT_A: general(&serde_json::json!({
            "tool_jar": spec(&serde_json::json!({"urls": ["https://example.com/tool.jar"], "sha256": ARCHIVE_SHA})),
            "custom": {"repoRuleId": "@@rules_a+//:repo.bzl%custom_repo", "attributes": {"url": "https://example.com/custom.tgz", "integrity": "sha256-abc="}},
        })),
    }))
    .expect("parses");
    assert_eq!(inputs.len(), 2);
    let custom = &inputs[0];
    assert_eq!(custom.name, "custom");
    assert_eq!(custom.source, BazelSource::Extension);
    assert_eq!(custom.origin, "https://example.com/custom.tgz");
    assert_eq!(custom.version, "sha256-abc=");
    let jar = &inputs[1];
    assert_eq!(jar.name, "tool_jar");
    assert_eq!(jar.version, format!("sha256:{ARCHIVE_SHA}"));
    assert_eq!(
        jar.provenance(),
        format!("module_extension https://example.com/tool.jar sha256:{ARCHIVE_SHA}")
    );
    assert!(!jar.patched);
}

#[test]
fn an_extension_repo_under_several_platform_keys_is_listed_once() {
    let repo =
        spec(&serde_json::json!({"url": "https://example.com/a.tgz", "sha256": ARCHIVE_SHA}));
    let inputs = extension_inputs_of(serde_json::json!({
        EXT_A: {
            "os:linux": {"generatedRepoSpecs": {"tool": repo}},
            "os:macos": {"generatedRepoSpecs": {"tool": repo}},
        },
    }))
    .expect("parses");
    assert_eq!(inputs.len(), 1);
}

#[test]
fn an_extension_hub_without_a_url_is_skipped() {
    let inputs = extension_inputs_of(serde_json::json!({
        EXT_A: general(&serde_json::json!({
            "hub": {"repoRuleId": "@@rules_a+//:hub.bzl%hub", "attributes": {"repos": ["a"]}},
            "empty_urls": spec(&serde_json::json!({"urls": []})),
        })),
    }))
    .expect("parses");
    assert!(inputs.is_empty(), "{inputs:?}");
}

#[test]
fn an_extension_repo_without_a_digest_is_unpinned_and_empty_integrity_is_absent() {
    let inputs = extension_inputs_of(serde_json::json!({
        EXT_A: general(&serde_json::json!({
            "loose": spec(&serde_json::json!({"url": "https://example.com/loose.tgz"})),
            "pinned": spec(&serde_json::json!({"url": "https://example.com/p.tgz", "urls": [], "integrity": "", "sha256": ARCHIVE_SHA})),
        })),
    }))
    .expect("parses");
    assert_eq!(inputs[0].name, "loose");
    assert_eq!(inputs[0].version, "unpinned");
    assert_eq!(inputs[0].digest, None);
    assert_eq!(inputs[1].origin, "https://example.com/p.tgz");
    assert_eq!(inputs[1].version, format!("sha256:{ARCHIVE_SHA}"));
}

#[test]
fn an_old_style_extension_spec_names_its_rule_by_file_and_class() {
    let inputs = extension_inputs_of(serde_json::json!({
        EXT_A: general(&serde_json::json!({
            "old": {"bzlFile": "@@bazel_tools//tools/build_defs/repo:http.bzl", "ruleClassName": "http_archive", "attributes": {"urls": ["https://example.com/old.tgz"], "sha256": ARCHIVE_SHA}},
        })),
    }))
    .expect("parses");
    assert_eq!(inputs.len(), 1);
    assert_eq!(inputs[0].origin, "https://example.com/old.tgz");
}

#[test]
fn a_lock_without_module_extensions_lists_no_extension_inputs() {
    let lock_text = lock(&[("rules_cc", "0.2.1")]);
    let empty = lock_with_extensions(serde_json::json!({}));
    let mut root: serde_json::Value = serde_json::from_str(&empty).expect("json");
    root["registryFileHashes"] = serde_json::from_str::<serde_json::Value>(&lock_text)
        .expect("json")["registryFileHashes"]
        .clone();
    assert_eq!(
        inputs_of("", &lock_text).expect("parses"),
        inputs_of("", &root.to_string()).expect("parses")
    );
}

#[test]
fn patched_and_commit_pinned_extension_repos_keep_those_facts() {
    let inputs = extension_inputs_of(serde_json::json!({
        EXT_A: general(&serde_json::json!({
            "git_repo": {"repoRuleId": "@@bazel_tools//tools/build_defs/repo:git.bzl%git_repository", "attributes": {"remote": "https://example.com/r.git", "commit": "abc123"}},
            "patched": spec(&serde_json::json!({"url": "https://example.com/p.tgz", "sha256": ARCHIVE_SHA, "patches": ["//:fix.patch"]})),
        })),
    }))
    .expect("parses");
    assert_eq!(inputs[0].name, "git_repo");
    assert_eq!(inputs[0].origin, "https://example.com/r.git");
    assert_eq!(inputs[0].version, "commit:abc123");
    assert!(!inputs[0].patched);
    assert!(inputs[1].patched);
}

fn unrecorded_of(module: &str, extensions: serde_json::Value) -> Vec<String> {
    let mut root: serde_json::Value =
        serde_json::from_str(&lock(&[("rules_a", "1"), ("rules_b", "1")])).expect("json");
    root["moduleExtensions"] = extensions;
    parse_bazel_inputs(module, &root.to_string(), &no_includes)
        .expect("parses")
        .unrecorded_extensions
}

#[test]
fn root_extensions_missing_from_the_lock_are_named() {
    let module = "bazel_dep(name = \"rules_a\", version = \"1\", repo_name = \"a\")\n\
bazel_dep(name = \"rules_b\", version = \"1\")\n\
x = use_extension(\"@a//:ext.bzl\", \"ext\")\n\
y = use_extension(\"@rules_b//p:b.bzl\", \"b\")\n\
z = use_extension(\"//:local.bzl\", \"local\")\n";
    let recorded = serde_json::json!({
        "@@rules_a+//:ext.bzl%ext": general(&serde_json::json!({})),
        "@@rules_b+//p:b.bzl%b%isolated": general(&serde_json::json!({})),
    });
    assert_eq!(unrecorded_of(module, recorded), vec!["//:local.bzl%local"]);
    let tilde = serde_json::json!({
        "@@rules_a~//:ext.bzl%ext": general(&serde_json::json!({})),
        "@@rules_b+//p:b.bzl%b": general(&serde_json::json!({})),
    });
    assert_eq!(
        unrecorded_of(module, tilde),
        vec!["//:local.bzl%local", "@a//:ext.bzl%ext"]
    );
    assert_eq!(
        unrecorded_of(module, serde_json::json!({})),
        vec![
            "//:local.bzl%local",
            "@a//:ext.bzl%ext",
            "@rules_b//p:b.bzl%b"
        ]
    );
}

fn http_archive_module(call: &str) -> String {
    format!(
        "_http_archive = use_repo_rule(\"@bazel_tools//tools/build_defs/repo:http.bzl\", \"http_archive\")\n{call}\n"
    )
}

fn one_extension(repos: &serde_json::Value) -> String {
    lock_with_extensions(serde_json::json!({EXT_A: general(repos)}))
}

#[test]
fn bazel_input_failures_name_the_input_and_the_cause() {
    let read = |label: &str| -> Result<String, DxError> {
        if label == "//:a.MODULE.bazel" {
            Ok(String::new())
        } else {
            no_includes(label)
        }
    };
    let url = |url: &str, digest: (&str, &str)| {
        spec(&serde_json::json!({"url": url, digest.0: digest.1}))
    };
    let tool = |url_text: &str| {
        general(&serde_json::json!({"tool": url(url_text, ("sha256", ARCHIVE_SHA))}))
    };
    let cases: Vec<(&str, String, String, String)> = vec![
        (
            "declared dep missing from the lock",
            "bazel_dep(name = \"rules_go\", version = \"0.50.0\")\n".to_owned(),
            lock(&[("platforms", "1.0.0")]),
            "bazel_dep rules_go is not selected in MODULE.bazel.lock; refresh the lock with `bazel mod deps`".to_owned(),
        ),
        (
            "declared version above the selected one",
            "bazel_dep(name = \"rules_cc\", version = \"0.3.0\")\n".to_owned(),
            lock(&[("rules_cc", "0.2.1")]),
            "bazel_dep rules_cc declares 0.3.0 but MODULE.bazel.lock selects 0.2.1; refresh the lock with `bazel mod deps`".to_owned(),
        ),
        (
            "git_override without a commit",
            "bazel_dep(name = \"rules_bar\", version = \"0.1.0\")\ngit_override(module_name = \"rules_bar\", remote = \"https://example.com/rules_bar.git\", branch = \"main\")\n".to_owned(),
            lock(&[]),
            "git_override for rules_bar at MODULE.bazel line 2 is not pinned to a commit".to_owned(),
        ),
        (
            "override the lock still resolves from a registry",
            "bazel_dep(name = \"rules_foo\", version = \"1.0.0\")\nlocal_path_override(module_name = \"rules_foo\", path = \"../rules_foo\")\n".to_owned(),
            lock(&[("rules_foo", "1.0.0")]),
            "MODULE.bazel.lock selects rules_foo@1.0.0 from a registry but MODULE.bazel overrides it with local_path_override; refresh the lock with `bazel mod deps`".to_owned(),
        ),
        (
            "archive_override without a digest",
            "bazel_dep(name = \"rules_foo\", version = \"1.0.0\")\narchive_override(module_name = \"rules_foo\", urls = [\"https://example.com/a.tar.gz\"])\n".to_owned(),
            lock(&[]),
            "archive_override at MODULE.bazel line 2 has no sha256 or integrity".to_owned(),
        ),
        (
            "computed override module_name",
            "archive_override(module_name = NAME, urls = [\"https://e/a\"], integrity = \"sha256-A\")\n".to_owned(),
            lock(&[]),
            "archive_override at MODULE.bazel line 1 has a computed module_name; write it as a string literal".to_owned(),
        ),
        (
            "http_archive without a digest",
            http_archive_module("_http_archive(name = \"floating\", urls = [\"https://example.com/a.tar.gz\"])"),
            lock(&[]),
            "_http_archive at MODULE.bazel line 2 has no sha256 or integrity".to_owned(),
        ),
        (
            "malformed sha256",
            http_archive_module("_http_archive(name = \"short\", urls = [\"https://example.com/a.tar.gz\"], sha256 = \"abc\")"),
            lock(&[]),
            "_http_archive at MODULE.bazel line 2 has a sha256 that is not 64 lowercase hex digits".to_owned(),
        ),
        (
            "lock without registryFileHashes",
            String::new(),
            "{\"lockFileVersion\": 28}".to_owned(),
            "invalid MODULE.bazel.lock: missing registryFileHashes".to_owned(),
        ),
        ("lock without lockFileVersion", String::new(), "{}".to_owned(), "invalid MODULE.bazel.lock: missing lockFileVersion".to_owned()),
        ("lock that is not json", String::new(), "not json".to_owned(), "invalid MODULE.bazel.lock: expected ident at line 1 column 2".to_owned()),
        (
            "source.json entry without a digest",
            String::new(),
            serde_json::json!({
                "lockFileVersion": 28u32,
                "registryFileHashes": {format!("{REGISTRY}/modules/a/1.0/source.json"): null}
            })
            .to_string(),
            "invalid MODULE.bazel.lock: https://bcr.bazel.build/modules/a/1.0/source.json has no sha256 digest".to_owned(),
        ),
        (
            "source.json entry without a version",
            String::new(),
            serde_json::json!({
                "lockFileVersion": 28u32,
                "registryFileHashes": {format!("{REGISTRY}/modules/a/source.json"): DIGEST_A}
            })
            .to_string(),
            "invalid MODULE.bazel.lock: https://bcr.bazel.build/modules/a/source.json is not <registry>/modules/<name>/<version>/source.json".to_owned(),
        ),
        ("module that does not parse", "bazel_dep(".to_owned(), lock(&[]), "MODULE.bazel does not parse at line 1: Parse error: unexpected new line, expected expression".to_owned()),
        (
            "duplicate bazel_dep",
            "bazel_dep(name = \"a\", version = \"1\")\nbazel_dep(name = \"a\", version = \"1\")\n".to_owned(),
            lock(&[("a", "1")]),
            "MODULE.bazel declares bazel_dep a twice".to_owned(),
        ),
        (
            "duplicate override",
            "local_path_override(module_name = \"a\", path = \"x\")\nlocal_path_override(module_name = \"a\", path = \"y\")\n".to_owned(),
            lock(&[]),
            "MODULE.bazel overrides module a more than once".to_owned(),
        ),
        (
            "unreadable include",
            "include(\"//:deps.MODULE.bazel\")\n".to_owned(),
            lock(&[]),
            "no include //:deps.MODULE.bazel".to_owned(),
        ),
        (
            "repeated include",
            "include(\"//:a.MODULE.bazel\")\ninclude(\"//:a.MODULE.bazel\")\n".to_owned(),
            lock(&[]),
            "MODULE.bazel includes //:a.MODULE.bazel more than once".to_owned(),
        ),
        (
            "include of a repo label",
            "include(\"@//:deps.MODULE.bazel\")\n".to_owned(),
            lock(&[]),
            "include @//:deps.MODULE.bazel is not a //package:file label; Bazel accepts only // labels in include at MODULE.bazel line 1".to_owned(),
        ),
        (
            "extension sha256 that is not hex",
            String::new(),
            one_extension(&serde_json::json!({"bad": url("https://example.com/a.tgz", ("sha256", "ABC"))})),
            "invalid MODULE.bazel.lock: @@rules_a+//:ext.bzl%a bad has a sha256 that is not 64 lowercase hex digits".to_owned(),
        ),
        (
            "extension integrity that is not sha256",
            String::new(),
            one_extension(&serde_json::json!({"bad": url("https://example.com/a.tgz", ("integrity", "md5-abc"))})),
            "invalid MODULE.bazel.lock: @@rules_a+//:ext.bzl%a bad has an integrity that is not sha256-, sha384-, or sha512-".to_owned(),
        ),
        (
            "extension repo without a rule",
            String::new(),
            one_extension(&serde_json::json!({"norule": {"attributes": {"url": "https://example.com/a"}}})),
            "invalid MODULE.bazel.lock: @@rules_a+//:ext.bzl%a norule has no repo rule".to_owned(),
        ),
        (
            "two extensions generating one repo from different urls",
            String::new(),
            lock_with_extensions(serde_json::json!({
                EXT_A: tool("https://a.example/t.tgz"),
                EXT_B: tool("https://b.example/t.tgz"),
            })),
            format!("invalid MODULE.bazel.lock: extensions @@rules_a+//:ext.bzl%a and @@rules_b+//:ext.bzl%b both generate repo tool at sha256:{ARCHIVE_SHA} from https://a.example/t.tgz and https://b.example/t.tgz"),
        ),
        (
            "extension repo that the module also downloads",
            http_archive_module(&format!(
                "_http_archive(name = \"tool\", urls = [\"https://a.example/t.tgz\"], sha256 = \"{ARCHIVE_SHA}\")"
            )),
            lock_with_extensions(serde_json::json!({EXT_A: tool("https://a.example/t.tgz")})),
            format!("tool@sha256:{ARCHIVE_SHA} is declared twice across MODULE.bazel and MODULE.bazel.lock"),
        ),
        (
            "moduleExtensions entry that is not an object",
            String::new(),
            lock_with_extensions(serde_json::json!({EXT_A: []})),
            "invalid MODULE.bazel.lock: @@rules_a+//:ext.bzl%a is not an object".to_owned(),
        ),
    ];
    let actual: Vec<(&str, String)> = cases
        .iter()
        .map(|case| {
            let error = parse_bazel_inputs(&case.1, &case.2, &read).expect_err(case.0);
            (case.0, error.message().to_owned())
        })
        .collect();
    let expected: Vec<(&str, String)> = cases.iter().map(|case| (case.0, case.3.clone())).collect();
    assert_eq!(actual, expected);
}

#[test]
fn problems_name_the_file_and_line_they_are_in() {
    let bare_override = "\ngit_override(module_name = \"rules_bar\", remote = \"r\")\n";
    let twice =
        "bazel_dep(name = \"a\", version = \"1\")\nbazel_dep(name = \"a\", version = \"1\")\n";
    let archive = "http_archive = use_repo_rule(\"@bazel_tools//tools/build_defs/repo:http.bzl\", \"http_archive\")\n\nhttp_archive(name = \"x\")\n";
    let include = "include(\"//tools:deps.MODULE.bazel\")\n";
    let dep = "bazel_dep(name = \"rules_cc\", version = \"2.0\")\n";
    let root = |line| Location::new("MODULE.bazel").with_line(Some(line));
    let included = Location::new("tools/deps.MODULE.bazel").with_line(Some(2));
    let in_lock = Location::new("MODULE.bazel.lock");
    let good = lock(&[]);
    for (module, lock_text, want) in [
        (bare_override, good.as_str(), root(2)),
        (twice, good.as_str(), root(2)),
        (archive, good.as_str(), root(3)),
        (include, good.as_str(), included),
        (dep, good.as_str(), in_lock.clone()),
        ("", "{\n  broken", in_lock.with_line(Some(2))),
    ] {
        let read = |_: &str| -> Result<String, DxError> { Ok(bare_override.to_owned()) };
        let error = parse_bazel_inputs(module, lock_text, &read).expect_err(module);
        assert_eq!(error.location(), Some(&want), "{module}: {error}");
    }
}

#[test]
fn platform_variants_of_one_toolchain_merge_into_one_input() {
    let toolchain = |platform: &str, release: &str| {
        spec(&serde_json::json!({
            "url": format!("https://example.com/{release}-{platform}.tgz"),
            "platform": platform,
            "python_version": release,
        }))
    };
    let inputs = extension_inputs_of(serde_json::json!({
        EXT_A: general(&serde_json::json!({
            "py_3_11_linux": toolchain("linux", "3.11.1"),
            "py_3_11_linux-stripped": toolchain("linux", "3.11.1"),
            "py_3_11_macos": toolchain("macos", "3.11.1"),
            "py_3_12_linux": toolchain("linux", "3.12.0"),
            "tool_jar": spec(&serde_json::json!({"url": "https://example.com/tool.jar"})),
        })),
    }))
    .expect("parses");
    let merged = merge_platform_variants(&inputs);
    let listed: Vec<(&str, &str)> = merged
        .iter()
        .map(|input| (input.name.as_str(), input.version.as_str()))
        .collect();
    assert_eq!(
        listed,
        [
            ("py_3_11", "3.11.1"),
            ("py_3_12_linux", "unpinned"),
            ("tool_jar", "unpinned"),
        ]
    );
}
