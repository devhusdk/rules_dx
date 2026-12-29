use super::{
    MANIFEST, MANIFEST_DIGEST, NO_ADVISORIES, assert_unassessed, clean_runner, consumer_harness,
    error_event, findings, hub_lock, manifest_of, named, notices, package_licenses,
    results_complete, run_online, run_with,
};
use crate::audit_live_tests::write_advisory;
use crate::test_support::Harness;
use dx_adopt::dependency_sets;
use dx_adopt::dependency_sets::Ecosystem;
use dx_adopt::lock_hubs;
use dx_testing::cli::graph_rule;

const GEMFILE_LOCK: &str = "GEM\n  remote: https://rubygems.org/\n  specs:\n    rack (2.2.0)\n\nPLATFORMS\n  ruby\n\nDEPENDENCIES\n  rack\n";
const RACK_ADVISORY: &str = r#"[{
        "id": "GHSA-rack-0001",
        "modified": "2026-09-18T00:00:00Z",
        "affected": [{
            "package": {"ecosystem": "RubyGems", "name": "rack"},
            "ranges": [{"type": "ECOSYSTEM", "events": [{"introduced": "2.0.0"}, {"fixed": "2.2.8"}]}]
        }]
    }]"#;
const COMPOSER_MODULE: &str = "composer = use_extension(\"@rules_dx//php:extensions.bzl\", \"composer\")\ncomposer.lock(name = \"vendor\", lock = \"//apps/php:vendor.lock.json\")\n";
const COMPOSER_LOCK: &str = r#"{"packages": [{"name": "psr/http-message", "version": "v2.0", "notification-url": "https://packagist.org/downloads/", "dist": {"reference": "402d35bc"}}], "packages-dev": []}"#;
const COMPOSER_ADVISORY: &str = r#"[{
        "id": "GHSA-psr-0001",
        "modified": "2026-09-18T00:00:00Z",
        "affected": [{
            "package": {"ecosystem": "Packagist", "name": "psr/http-message"},
            "ranges": [{"type": "ECOSYSTEM", "events": [{"introduced": "1.0.0"}, {"fixed": "2.1.0"}]}]
        }]
    }]"#;
const OPAM_ADVISORY: &str = r#"[{
        "id": "OSV-OPAM-0001",
        "modified": "2026-09-18T00:00:00Z",
        "affected": [{
            "package": {"ecosystem": "opam", "name": "astring"},
            "ranges": [{"type": "ECOSYSTEM", "events": [{"introduced": "0"}, {"fixed": "0.8.6"}]}]
        }]
    }]"#;

fn pinned_module() -> String {
    let lock = lock_hubs::lock_of("ruby").expect("ruby lock");
    format!(
        "ruby = use_extension(\"@rules_dx//ruby:extensions.bzl\", \"ruby\")\nruby.lock(name = \"gems\", lock = \"//apps/rb:{lock}\")\n"
    )
}

fn pinned_harness(name: &str) -> Harness {
    let harness = consumer_harness(name, &pinned_module(), false);
    harness.write_source(
        &format!("apps/rb/{}", manifest_of(Ecosystem::Ruby)),
        "source \"https://rubygems.org\"\ngem \"rack\"\n",
    );
    harness.write_source(
        &format!(
            "apps/rb/{}",
            dependency_sets::gemfile_lock().expect("state")
        ),
        GEMFILE_LOCK,
    );
    harness.write_dx_lock(
        &format!("apps/rb/{}", lock_hubs::lock_of("ruby").expect("ruby lock")),
        "ruby",
        &serde_json::json!([]),
    );
    harness
}

#[test]
fn consumer_ruby_set_reads_its_gemfile_lock_and_the_rubygems_snapshot() {
    let harness = pinned_harness("ruby-vuln");
    write_advisory(&harness, "rubygems", RACK_ADVISORY);
    let runner = clean_runner();
    let (code, out, err) = run_with(&["security", "--output=json", "gems"], &runner, &harness);
    assert_eq!(code, 1i32, "{out}{err}");
    assert_eq!(
        findings(&out),
        [(
            "vuln/GHSA-rack-0001".to_owned(),
            format!(
                "apps/rb/{}",
                dependency_sets::gemfile_lock().expect("state")
            )
        )],
        "{out}"
    );
    harness.write_source(
        "security.toml",
        "[[exception]]\nadvisory = \"GHSA-rack-0001\"\n\
         package = \"rack\"\nset = \"gems\"\nversions = \">= 2.0.0\"\n\
         reason = \"reviewed\"\nexpires = \"2999-01-01\"\n",
    );
    let (code_11, out_12, err_10) =
        run_with(&["security", "--output=json", "gems"], &runner, &harness);
    assert_eq!(code_11, 0i32, "{out_12}{err_10}");
    assert_eq!(findings(&out_12), [], "{out_12}");
}

#[test]
fn a_private_registry_is_assessed_only_when_the_policy_calls_it_a_mirror() {
    let mirror = "https://gems.example.com/public";
    let listed = |urls: &[&str]| format!("registry_mirrors = {urls:?}\n");
    let own = "https://gems.example.com/own/";
    for (case, remotes, policy, vulnerable, problem) in [
        (
            "unlisted",
            vec![mirror],
            String::new(),
            false,
            Some(
                "rack in gems comes from the private registry https://gems.example.com#fde8c7acfe4cf558c3cc57966458240e at 2.2.0",
            ),
        ),
        ("mirror", vec![mirror], listed(&[mirror]), true, None),
        (
            "mirror-and-own",
            vec![mirror, own],
            listed(&[mirror]),
            true,
            Some(
                "rack in gems comes from the private registry https://gems.example.com#f3a16b67e3999844f59746c7075022a8 at 2.2.0",
            ),
        ),
        (
            "public-and-own",
            vec!["https://rubygems.org/", own],
            String::new(),
            true,
            Some(
                "rack in gems comes from the private registry https://gems.example.com#f3a16b67e3999844f59746c7075022a8 at 2.2.0",
            ),
        ),
        (
            "unnamed",
            Vec::new(),
            String::new(),
            false,
            Some("rack in gems comes from a registry that the lock file does not name at 2.2.0"),
        ),
        (
            "unused",
            vec!["https://rubygems.org/"],
            listed(&[mirror]),
            true,
            Some(
                "security.toml:1: https://gems.example.com: registry mirror matches no locked package; remove it explicitly",
            ),
        ),
    ] {
        let harness = pinned_harness(case);
        let remotes: String = remotes
            .iter()
            .flat_map(|url| ["  remote: ", url, "\n"])
            .collect();
        harness.write_source(
            &format!(
                "apps/rb/{}",
                dependency_sets::gemfile_lock().expect("state")
            ),
            &GEMFILE_LOCK.replace("  remote: https://rubygems.org/\n", &remotes),
        );
        harness.write_dx_lock(
            &format!("apps/rb/{}", lock_hubs::lock_of("ruby").expect("ruby lock")),
            "ruby",
            &serde_json::json!([]),
        );
        harness.write_source("security.toml", &policy);
        write_advisory(&harness, "rubygems", RACK_ADVISORY);
        let (code, out, err) = run_with(&["security", "--output=json"], &clean_runner(), &harness);
        assert_eq!(code, 1i32, "{case}: {out}{err}");
        assert_eq!(!findings(&out).is_empty(), vulnerable, "{case}: {out}");
        assert_eq!(
            out.contains("incomplete assessment") || out.contains("registry mirror matches"),
            problem.is_some(),
            "{case}: {out}"
        );
        if let Some(wanted) = problem {
            assert!(out.contains(wanted), "{case}: {out}");
        }
    }
}

#[test]
fn consumer_composer_set_reads_its_composer_lock_and_the_packagist_snapshot() {
    let harness = consumer_harness("composer-vuln", COMPOSER_MODULE, false);
    harness.write_source(
        &format!(
            "apps/php/{}",
            dependency_sets::composer_lock().expect("hub")
        ),
        COMPOSER_LOCK,
    );
    harness.write_source("apps/php/composer.json", "{}");
    harness.write_dx_lock(
        "apps/php/vendor.lock.json",
        "composer",
        &serde_json::json!([]),
    );
    write_advisory(&harness, "packagist", COMPOSER_ADVISORY);
    let runner = clean_runner();
    let (code, out, err) = run_with(&["security", "--output=json", "vendor"], &runner, &harness);
    assert_eq!(code, 1i32, "{out}{err}");
    assert_eq!(
        findings(&out),
        [(
            "vuln/GHSA-psr-0001".to_owned(),
            format!(
                "apps/php/{}",
                dependency_sets::composer_lock().expect("hub")
            )
        )],
        "{out}"
    );
}

#[test]
fn a_private_composer_repository_is_assessed_only_as_a_mirror() {
    let harness = consumer_harness("composer-private", COMPOSER_MODULE, false);
    let lock = format!(
        "apps/php/{}",
        dependency_sets::composer_lock().expect("hub")
    );
    harness.write_source(
        &lock,
        &COMPOSER_LOCK.replace(
            "https://packagist.org/",
            "https://composer.example.com/proxy/",
        ),
    );
    harness.write_source("apps/php/composer.json", "{}");
    harness.write_dx_lock(
        "apps/php/vendor.lock.json",
        "composer",
        &serde_json::json!([]),
    );
    write_advisory(&harness, "packagist", COMPOSER_ADVISORY);
    let run = || run_with(&["security", "--output=json"], &clean_runner(), &harness);
    let (code, out, err) = run();
    assert_eq!(code, 1i32, "{out}{err}");
    assert_eq!(findings(&out), [], "{out}");
    let wanted = "psr/http-message in vendor comes from the private registry https://composer.example.com#e48f4a4732a741d9604e47d0a036c40d at 402d35bc";
    assert!(out.contains(wanted), "{out}");
    harness.write_source(
        "security.toml",
        "registry_mirrors = [\"https://composer.example.com/proxy\"]\n",
    );
    let (code_2, out_2, err_2) = run();
    assert_eq!(code_2, 1i32, "{out_2}{err_2}");
    assert_eq!(
        findings(&out_2),
        [("vuln/GHSA-psr-0001".to_owned(), lock)],
        "{out_2}"
    );
    assert!(!out_2.contains("incomplete assessment"), "{out_2}");
}

fn opam_module() -> String {
    format!(
        "opam = use_extension(\"//ocaml:extensions.bzl\", \"opam\")\nopam.lock(name = \"ocaml_app\", lock = \"//apps/ml:{}\")\n",
        named(Ecosystem::Opam, ".json")
    )
}

#[test]
fn consumer_opam_set_reads_its_opam_locked_and_the_opam_snapshot() {
    let hub_lock_path = format!("apps/ml/{}", named(Ecosystem::Opam, ".json"));
    for (broken, problem) in [
        (None, None),
        (
            Some(
                r#"{"schema": 1, "ecosystem": "opam", "inputs": {"ocaml_app.opam": "0000000000000000000000000000000000000000000000000000000000000000"}, "packages": []}"#,
            ),
            Some("is stale"),
        ),
        (Some("<<<<<<< HEAD\n"), Some("could not parse")),
    ] {
        let harness = consumer_harness("opam-vuln", &opam_module(), false);
        harness.write_source("apps/ml/ocaml_app.opam", "opam-version: \"2.0\"\n");
        harness.write_source(
            "apps/ml/ocaml_app.opam.locked",
            "opam-version: \"2.0\"\ndepends: [\n  \"astring\" {= \"0.8.5\"}\n]\n",
        );
        match broken {
            Some(text) => harness.write_source(&hub_lock_path, text),
            None => harness.write_dx_lock(&hub_lock_path, "opam", &serde_json::json!([])),
        }
        write_advisory(&harness, "opam", OPAM_ADVISORY);
        let runner = clean_runner();
        let (code, out, err) = run_with(
            &["security", "--output=json", "ocaml_app"],
            &runner,
            &harness,
        );
        assert_eq!(code, 1i32, "{broken:?}: {out}{err}");
        match problem {
            Some(wanted) => {
                let (error_code, message) = error_event(&out);
                assert_eq!(error_code, "audit_failed", "{broken:?}: {out}");
                assert!(message.contains(wanted), "{broken:?}: {message}");
            }
            None => assert_eq!(
                findings(&out),
                [(
                    "vuln/OSV-OPAM-0001".to_owned(),
                    "apps/ml/ocaml_app.opam.locked".to_owned()
                )],
                "{out}"
            ),
        }
    }
}

#[test]
fn consumer_opam_set_without_an_opam_locked_file_fails_in_both_families() {
    let cases: [(&[&str], &str); 3] = [
        (&["ocaml_app.opam"], "ocaml_app.opam.locked"),
        (
            &["ocaml_app.opam", "ocaml_app.opam.locked", "ocaml_lib.opam"],
            "ocaml_lib.opam.locked",
        ),
        (&[], "*.opam.locked"),
    ];
    for (sources, missing) in cases {
        let harness = consumer_harness("opam-unlocked", &opam_module(), false);
        harness.write_source(
            &format!("apps/ml/{}", named(Ecosystem::Opam, ".json")),
            r#"{"ecosystem": "opam", "packages": []}"#,
        );
        for name in sources {
            harness.write_source(
                &format!("apps/ml/{name}"),
                "opam-version: \"2.0\"\ndepends: [\n]\n",
            );
        }
        write_advisory(&harness, "opam", OPAM_ADVISORY);
        let runner = clean_runner();
        for family in ["security", "license"] {
            let (code, out, err) =
                run_with(&[family, "--output=json", "ocaml_app"], &runner, &harness);
            assert_ne!(code, 0i32, "{sources:?}: {out}{err}");
            assert_eq!(
                error_event(&out),
                (
                    "audit_failed".to_owned(),
                    format!(
                        "audit {family}: failed to assess ocaml_app: could not read apps/ml/{missing}: no such file"
                    )
                ),
                "{sources:?}: {out}"
            );
        }
    }
}

#[test]
fn consumer_ruby_missing_snapshot_fails_and_is_never_clean() {
    for extra in [None, Some("--offline")] {
        let harness = pinned_harness("ruby-missing");
        write_advisory(&harness, "pypi", NO_ADVISORIES);
        let runner = clean_runner();
        let mut argv = vec!["security", "--output=json"];
        argv.extend(extra);
        argv.push("gems");
        let (code, out, err) = run_online(&argv, &runner, &harness);
        assert_ne!(code, 0i32, "{extra:?} {out}{err}");
        assert_unassessed(&out, "gems", "rubygems", extra.is_some());
    }
}

#[test]
fn consumer_pinned_license_uses_the_ecosystem_inventory_keys() {
    let harness = pinned_harness("pinned-license");
    let runner = clean_runner();
    let (_, out, err) = run_with(&["license", "--output=json"], &runner, &harness);
    assert_eq!(
        package_licenses(&out),
        [("rack".to_owned(), "UNKNOWN".to_owned())],
        "{out}{err}"
    );
    assert!(results_complete(&out), "{out}");
    harness.write_source(
        "license.toml",
        "[policy.distributed]\nallow = [\"MIT\", \"Apache-2.0\"]\nreview = []\ndeny = []\n\n\
         [[inventory]]\npackage = \"rack\"\nfamily = \"ruby\"\nlicense = \"MIT\"\n\
         versions = \"2.2.0\"\ntext_present = true\n",
    );
    let (code, out_11, err_9) = run_with(&["license", "--output=json"], &runner, &harness);
    assert_eq!(code, 0i32, "{out_11}{err_9}");
    assert_eq!(package_licenses(&out_11), [], "{out_11}");
    assert!(results_complete(&out_11), "{out_11}");
}

const DUB_MODULE: &str = "dub = use_extension(\"@rules_dx//d:extensions.bzl\", \"dub\")\ndub.lock(name = \"dub_deps\", lock = \"//d:dub.lock.json\")\n";

fn dub_harness(name: &str) -> Harness {
    let harness = consumer_harness(name, DUB_MODULE, false);
    for (path, text) in [
        ("d/dub.sdl", "dependency \"vibe-d\" version=\"0.9.6\"\n"),
        (
            "d/dub.lock.json",
            r#"{"schema": 1, "ecosystem": "dub", "inputs": {"dub.sdl": "3961987a7e2f19b5d265e0de3c077784f9cb2bae3681399135bd76feda8a4489", "dub.selections.json": "db47f7ef1427266a98a36ca626251968d89b97d1d15569157adb77de4d028fad"}, "packages": []}"#,
        ),
        (
            "d/dub.selections.json",
            r#"{"fileVersion": 1, "versions": {"vibe-d": "0.9.6"}}"#,
        ),
    ] {
        harness.write_source(path, text);
    }
    harness
}

fn assert_used_is_reported(harness: &Harness, rule: &str, path: &str) {
    for (family, tool) in [("security", "vuln"), ("license", "license")] {
        let argv = [family, "--output=json"];
        let (code, out, _) = run_with(&argv, &clean_runner(), harness);
        assert_eq!(code, 1i32, "{path}: {out}");
        let reported: Vec<(String, String)> = findings(&out)
            .into_iter()
            .filter(|finding| finding.0.contains("/un"))
            .collect();
        assert_eq!(
            reported,
            [(format!("{tool}/{rule}"), path.to_owned())],
            "{out}"
        );
        assert!(
            error_event(&out).1.contains("1 uncovered file or hub"),
            "{out}"
        );
    }
}

#[test]
fn a_lock_beside_a_set_that_module_bazel_does_not_use_is_named() {
    let harness = dub_harness("powershell-lock");
    let lock = format!("ps/{}", Ecosystem::PowerShell.lockfile());
    harness.write_source(&lock, "{}");
    let argv = ["security", "--output=json"];
    let (code, out, err) = run_with(&argv, &clean_runner(), &harness);
    assert_eq!(code, 0i32, "{out}{err}");
    assert_eq!(
        notices(&out),
        [(
            "audit_not_checked".to_owned(),
            format!(
                "no findings; not checked: dub, 1 package; not used by MODULE.bazel: {lock} (powershell)"
            )
        )],
        "{out}"
    );
}

fn gallery_lock(inputs: &serde_json::Value) -> String {
    hub_lock(Ecosystem::PowerShell, inputs, ("Pester", "5.7.1"))
}

fn gallery_inputs() -> serde_json::Value {
    serde_json::json!({manifest_of(Ecosystem::PowerShell): MANIFEST_DIGEST})
}

fn gallery_harness(name: &str) -> Harness {
    let harness = dub_harness(name);
    let lock = Ecosystem::PowerShell.lockfile();
    harness.write_source(
        "MODULE.bazel",
        &format!(
            "{DUB_MODULE}powershell = use_extension(\"@rules_dx//powershell:extensions.bzl\", \"powershell\")\npowershell.lock(name = \"gallery\", lock = \"//ps:{lock}\")\n"
        ),
    );
    harness.write_source(
        &format!("ps/{}", manifest_of(Ecosystem::PowerShell)),
        MANIFEST,
    );
    harness.write_source(&format!("ps/{lock}"), &gallery_lock(&gallery_inputs()));
    harness
}

fn imported_gallery_harness(name: &str) -> Harness {
    let harness = gallery_harness(name);
    let module = harness.workspace.join("MODULE.bazel");
    let mut text = std::fs::read_to_string(&module).expect("MODULE.bazel");
    text.push_str("use_repo(dub, \"dub_deps\")\nuse_repo(powershell, \"gallery\")\n");
    harness.write_source("MODULE.bazel", &text);
    harness
}

#[test]
fn a_lock_file_in_the_scope_that_no_target_uses_is_named_in_every_output() {
    let harness = imported_gallery_harness("in-scope-not-used");
    let note = format!(
        "not checked: powershell, 1 package; dependency sets in the scope that none of its targets use (add the set name as a scope): {} (set dub_deps)",
        Ecosystem::Dub
            .lockfiles()
            .iter()
            .map(|lock| format!("d/{lock}"))
            .collect::<Vec<_>>()
            .join(", ")
    );
    assert_named_in_every_output(&harness, &["//d/..."], &GALLERY_USE, &note);
}

#[test]
fn a_scope_that_matches_no_target_is_named_in_every_output() {
    assert_named_in_every_output(
        &imported_gallery_harness("scope-without-target"),
        &["//d:app", "//d:gone"],
        &GALLERY_USE,
        "not checked: scopes that match no target: //d:gone; powershell, 1 package",
    );
}

#[test]
fn a_package_pinned_beside_a_lock_file_is_named_in_every_output() {
    let manifest = manifest_of(Ecosystem::Go);
    let harness = consumer_harness(
        "pinned-beside-lock",
        &format!(
            r#"go_deps = use_extension("@gazelle//:extensions.bzl", "go_deps")
go_deps.from_file(go_mod = "//g:{manifest}")
go_deps.module(path = "github.com/rhysd/actionlint", sum = "h1:abc=", version = "v1.7.12")
use_repo(go_deps, "com_github_rhysd_actionlint")
"#
        ),
        false,
    );
    harness.write_source(
        &format!("g/{manifest}"),
        "module example.com/m\n\ngo 1.22\n\nrequire github.com/example/lib v1.1.0\n",
    );
    harness.write_source(
        &format!("g/{}", Ecosystem::Go.lockfile()),
        "github.com/example/lib v1.1.0 h1:abc=\n",
    );
    write_advisory(&harness, "go", NO_ADVISORIES);
    assert_named_in_every_output(
        &harness,
        &["//g:app"],
        &Use {
            input: "@com_github_rhysd_actionlint//cmd/actionlint",
            mapping: r#"{"com_github_rhysd_actionlint": "gazelle++go_deps+com_github_rhysd_actionlint"}"#,
            target: "//g:app",
        },
        "not checked: targets that use no lock file of a dependency set: //g:app; no dependency set: @com_github_rhysd_actionlint (used by //g:app)",
    );
}

struct Use {
    input: &'static str,
    mapping: &'static str,
    target: &'static str,
}

const GALLERY_USE: Use = Use {
    input: "@gallery//:Pester",
    mapping: r#"{"dub_deps": "rules_dx++dub+dub_deps", "gallery": "rules_dx++powershell+gallery"}"#,
    target: "//d:app",
};

fn assert_named_in_every_output(harness: &Harness, scopes: &[&str], used: &Use, note: &str) {
    let line = format!("audit security: no findings; {note}\n");
    let run = |options: &[&str]| {
        harness.query.script_stdout(used.mapping);
        harness
            .query
            .script_graph(&[graph_rule(used.target, &[used.input], &[])]);
        let argv = [&["security"][..], scopes, options].concat();
        let (code, out, err) = run_with(&argv, &clean_runner(), harness);
        assert_eq!(code, 0i32, "{options:?}: {out}{err}");
        (out, err)
    };
    let (json, _) = run(&["--output=json"]);
    assert_eq!(
        notices(&json),
        [(
            "audit_not_checked".to_owned(),
            format!("no findings; {note}")
        )]
    );
    assert!(run(&[]).0.contains(&line));
    assert_eq!(run(&["--quiet"]), (String::new(), line.clone()));
    let (sarif, err) = run(&["--report=sarif=-"]);
    assert_eq!(err, line);
    assert!(sarif.contains(note), "{sarif}");
}

#[test]
fn sets_without_advisories_are_named_as_not_checked() {
    let harness = gallery_harness("not-checked");
    let checked = "no findings; not checked: dub, 1 package; powershell, 1 package";
    let (code, out, err) = run_with(&["security", "--output=json"], &clean_runner(), &harness);
    assert_eq!(code, 0i32, "{out}{err}");
    assert_eq!(
        notices(&out),
        [("audit_not_checked".to_owned(), checked.to_owned())],
        "{out}"
    );
    let (text_code, text, text_err) = run_with(&["security"], &clean_runner(), &harness);
    assert_eq!(
        (text_code, text.as_str(), text_err.as_str()),
        (
            0i32,
            format!(
                "Running audit security for //... (offline, cache-only)\naudit security: {checked}\ndx security/license: 1 partly checked, 0 failed\n"
            )
            .as_str(),
            ""
        )
    );
    let argv = ["security", "--report=sarif=-"];
    let (sarif_code, sarif, sarif_err) = run_with(&argv, &clean_runner(), &harness);
    assert_eq!(sarif_code, 0i32, "{sarif}{sarif_err}");
    let document: serde_json::Value = serde_json::from_str(&sarif).expect("SARIF");
    let noted: Vec<(&str, &str)> = document["runs"]
        .as_array()
        .expect("runs")
        .iter()
        .filter_map(|run| {
            let note = &run["invocations"][0]["toolExecutionNotifications"][0]["message"]["text"];
            Some((run["tool"]["driver"]["name"].as_str()?, note.as_str()?))
        })
        .collect();
    assert_eq!(
        noted,
        [("vuln", "not checked: dub, 1 package; powershell, 1 package")],
        "{sarif}"
    );
}

#[test]
fn a_failed_run_still_names_what_it_did_not_check() {
    let harness = gallery_harness("not-checked-failed");
    harness.write_source("tools/requirements.txt", "requests==2.32.0\n");
    let module = harness.workspace.join("MODULE.bazel");
    let used = format!(
        "{}tool.lock(file = \"//tools:requirements.txt\")\n",
        std::fs::read_to_string(module).expect("module")
    );
    harness.write_source("MODULE.bazel", &used);
    let (code, out, _) = run_with(&["security", "--output=json"], &clean_runner(), &harness);
    assert_eq!(code, 1i32, "{out}");
    let (_, message) = error_event(&out);
    assert!(
        message.ends_with("; not checked: dub, 1 package; powershell, 1 package"),
        "{message}"
    );
    assert_eq!(notices(&out), [], "{out}");
}

#[test]
fn a_set_without_advisories_still_needs_a_current_lock() {
    use std::fs;
    let lock = format!("ps/{}", Ecosystem::PowerShell.lockfile());
    let manifest = format!("ps/{}", manifest_of(Ecosystem::PowerShell));
    let current = gallery_lock(&gallery_inputs());
    let empty = gallery_lock(&serde_json::json!({}));
    let unrecorded = current.replace("\"inputs\"", "\"unknown\"");
    let cases: [(&str, Option<&str>, Option<&str>, String); 7] = [
        (
            "missing",
            None,
            Some(MANIFEST),
            format!("could not read {lock}: no such file"),
        ),
        (
            "unreadable",
            Some("{"),
            Some(MANIFEST),
            format!("could not parse {lock}: "),
        ),
        (
            "conflicted",
            Some("<<<<<<< HEAD\n"),
            Some(MANIFEST),
            format!("could not parse {lock}: "),
        ),
        (
            "empty inputs",
            Some(&empty),
            Some(MANIFEST),
            format!("could not parse {lock}: inputs is empty"),
        ),
        (
            "no inputs",
            Some(&unrecorded),
            Some(MANIFEST),
            format!("could not parse {lock}: "),
        ),
        (
            "edited",
            Some(&current),
            Some("@{\n    Pester = '5.8.0'\n}\n"),
            format!("{lock} is stale: its input files changed; run `dx generate --apply`"),
        ),
        (
            "no manifest",
            Some(&current),
            None,
            format!("could not check {lock}: "),
        ),
    ];
    for (case, text, source, problem) in cases {
        let harness = gallery_harness("lock-state");
        for (path, content) in [(&lock, text), (&manifest, source)] {
            match content {
                Some(content) => {
                    harness.write_source(path, content);
                }
                None => fs::remove_file(harness.workspace.join(path)).expect("remove"),
            }
        }
        for scope in ["//...", "gallery"] {
            let argv = ["security", "--output=json", scope];
            let (code, out, err) = run_with(&argv, &clean_runner(), &harness);
            assert_eq!(code, 1i32, "{case} {scope}: {out}{err}");
            let (name, message) = error_event(&out);
            assert_eq!(name, "audit_failed", "{case} {scope}: {out}");
            assert!(message.contains(&problem), "{case} {scope}: {message}");
            assert_eq!(notices(&out), [], "{case} {scope}: {out}");
        }
    }
}

#[test]
fn a_manifest_the_lock_does_not_record_makes_the_lock_stale() {
    let harness = dub_harness("second-rockspec");
    let lock = format!("rocks/{}", Ecosystem::LuaRocks.lockfile());
    harness.write_source(
        "MODULE.bazel",
        &format!(
            "{DUB_MODULE}luarocks = use_extension(\"@rules_dx//lua:extensions.bzl\", \"luarocks\")\nluarocks.lock(name = \"rocks\", lock = \"//{}\")\n",
            lock.replace('/', ":")
        ),
    );
    harness.write_source("rocks/app-1.0-1.rockspec", MANIFEST);
    harness.write_source(
        &lock,
        &hub_lock(
            Ecosystem::LuaRocks,
            &serde_json::json!({"app-1.0-1.rockspec": MANIFEST_DIGEST}),
            ("inspect", "3.1.3-0"),
        ),
    );
    let argv = ["security", "--output=json", "rocks"];
    let (current, current_out, err) = run_with(&argv, &clean_runner(), &harness);
    assert_eq!(current, 0i32, "{current_out}{err}");
    harness.write_source("rocks/tool-1.0-1.rockspec", MANIFEST);
    let (stale, stale_out, _) = run_with(&argv, &clean_runner(), &harness);
    assert_eq!(stale, 1i32, "{stale_out}");
    let (_, message) = error_event(&stale_out);
    assert!(message.contains(&format!("{lock} is stale: ")), "{message}");
}

#[test]
fn a_package_exception_of_a_set_that_is_not_assessed_is_reported() {
    let harness = dub_harness("stale-package");
    let accepted = "reason = \"Reviewed.\"\nexpires = \"2999-01-01\"\n";
    harness.write_source(
        "security.toml",
        &format!(
            "[[exception]]\nset = \"dub_deps\"\npackage = \"vibe-d\"\nsource = \"https://github.com/o/vibe-d\"\n{accepted}"
        ),
    );
    for scope in ["//...", "dub_deps"] {
        let argv = ["security", "--output=json", scope];
        let (code, out, err) = run_with(&argv, &clean_runner(), &harness);
        assert_eq!(code, 1i32, "{scope}: {out}{err}");
        assert!(
            error_event(&out)
                .1
                .contains("dub_deps:vibe-d:https://github.com/o/vibe-d matches no"),
            "{scope}: {out}"
        );
    }
}

#[test]
fn a_hub_without_a_lock_beside_a_set_is_reported() {
    let harness = dub_harness("unlocked-hub");
    let maven = "maven = use_extension(\"@rules_jvm_external//:extensions.bzl\", \"maven\")\nmaven.install(name = \"jars\", artifacts = [\"junit:junit:4.13.2\"])\n";
    harness.write_source("MODULE.bazel", &format!("{DUB_MODULE}{maven}"));
    assert_used_is_reported(&harness, "unlocked-hub", "MODULE.bazel");
}

#[test]
fn a_used_manifest_beside_a_set_is_reported() {
    for (path, text) in [
        ("tools/requirements.txt", "requests==2.32.0\n"),
        (
            "web/package.json",
            "{\"dependencies\": {\"left-pad\": \"1.3.0\"}}",
        ),
        ("web/package.json", "{\n"),
    ] {
        let harness = dub_harness("unowned-manifest");
        harness.write_source(path, text);
        harness.write_source(
            "MODULE.bazel",
            &format!(
                "{DUB_MODULE}tool.lock(file = \"//{}\")\n",
                path.replace('/', ":")
            ),
        );
        assert_used_is_reported(&harness, "unowned-manifest", path);
    }
    let harness = dub_harness("empty-manifest");
    harness.write_source("tools/requirements.txt", "# nothing yet\n");
    let argv = ["security", "--output=json"];
    let (code, out, err) = run_with(&argv, &clean_runner(), &harness);
    assert_eq!(code, 0i32, "{out}{err}");
    assert!(!out.contains("requirements.txt"), "{out}");
}

#[test]
fn a_set_in_an_excluded_folder_is_audited() {
    let harness = consumer_harness("excluded-set", DUB_MODULE, false);
    harness.write_source("d/BUILD.bazel", "# dx:exclude\n");
    harness.write_source("d/dub.sdl", "dependency \"vibe-d\" version=\"0.9.6\"\n");
    for family in ["security", "license"] {
        let (code, out, _) = run_with(&[family, "--output=json"], &clean_runner(), &harness);
        assert_eq!(code, 1i32, "{family}: {out}");
        assert!(out.contains("d/dub.lock.json"), "{family}: {out}");
    }
}

#[cfg(unix)]
#[test]
fn a_link_is_reported_unless_its_target_is_audited_or_reported() {
    use std::os::unix::fs::symlink;
    let lock = Ecosystem::Cargo.lockfile();
    let harness = dub_harness("linked-lock");
    harness.write_source("locks/rust.lock", "");
    let link = |target: &str, name: &str| {
        symlink(harness.workspace.join(target), harness.workspace.join(name)).expect("link");
    };
    link("d/dub.selections.json", "dub.selections.json");
    link("locks/rust.lock", lock);
    let use_label = |label: &str| {
        harness.write_source(
            "MODULE.bazel",
            &format!("{DUB_MODULE}tool.lock(file = \"{label}\")\n"),
        );
    };
    use_label(&format!("//:{lock}"));
    assert_used_is_reported(&harness, "unowned-lock", lock);
    harness.write_source(&format!("app/{lock}"), "");
    link(&format!("app/{lock}"), &format!("locks/{lock}"));
    use_label(&format!("//locks:{lock}"));
    assert_used_is_reported(&harness, "unowned-lock", &format!("app/{lock}"));
}
