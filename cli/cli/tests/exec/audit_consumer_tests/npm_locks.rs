use super::{
    NO_ADVISORIES, assert_unassessed, clean_runner, consumer_harness, findings, manifest_of,
    notices, package_licenses, results_complete, run_with,
};
use crate::audit_live_tests::write_advisory;
use crate::test_support::Harness;
use dx_adopt::SourceTree;
use dx_adopt::dependency_sets::Ecosystem;

const REACT_LOCK: &str = "lockfileVersion: '9.0'\n\npackages:\n\n  'react@18.2.0':\n    resolution: {integrity: sha512-abc}\n";
const REACT_ADVISORY: &str = r#"[{
        "id": "GHSA-react-0001",
        "modified": "2026-09-18T00:00:00Z",
        "affected": [{
            "package": {"ecosystem": "npm", "name": "react"},
            "ranges": [{"type": "SEMVER", "events": [{"introduced": "18.0.0"}, {"fixed": "18.3.0"}]}]
        }]
    }]"#;

fn npm_module() -> String {
    let v0 = Ecosystem::Npm.lockfile();
    format!(
        "npm = use_extension(\"@aspect_rules_js//npm:extensions.bzl\", \"npm\")\nnpm.npm_translate_lock(name = \"frontend\", pnpm_lock = \"//apps/web:{v0}\")\n"
    )
}

fn npm_harness(name: &str) -> Harness {
    let harness = consumer_harness(name, &npm_module(), false);
    harness.write_source(&format!("apps/web/{}", manifest_of(Ecosystem::Npm)), "{}\n");
    harness.write_source(
        &format!("apps/web/{}", Ecosystem::Npm.lockfile()),
        REACT_LOCK,
    );
    harness
}

#[test]
fn consumer_npm_set_reads_its_lock_and_the_npm_snapshot() {
    let harness = npm_harness("npm-vuln");
    write_advisory(&harness, "npm", REACT_ADVISORY);
    let runner = clean_runner();
    let (code, out, err) = run_with(
        &["security", "--output=json", "frontend"],
        &runner,
        &harness,
    );
    assert_eq!(code, 1i32, "{out}{err}");
    assert_eq!(
        findings(&out),
        [(
            "vuln/GHSA-react-0001".to_owned(),
            format!("apps/web/{}", Ecosystem::Npm.lockfile())
        )],
        "{out}"
    );
    harness.write_source(
        "security.toml",
        "[[exception]]\nadvisory = \"GHSA-react-0001\"\n\
         package = \"react\"\nset = \"frontend\"\nversions = \">=18.0.0\"\n\
         reason = \"reviewed\"\nexpires = \"2999-01-01\"\n",
    );
    let (code_13, out_14, err_12) = run_with(
        &["security", "--output=json", "frontend"],
        &runner,
        &harness,
    );
    assert_eq!(code_13, 0i32, "{out_14}{err_12}");
    assert_eq!(findings(&out_14), [], "{out_14}");
}

#[test]
fn an_empty_npm_lock_fails_instead_of_scanning_clean() {
    let harness = npm_harness("npm-empty");
    write_advisory(&harness, "npm", REACT_ADVISORY);
    let lock = format!("apps/web/{}", Ecosystem::Npm.lockfile());
    for text in ["", " \n"] {
        harness.write_source(&lock, text);
        let (code, out, err) = run_with(
            &["security", "--output=json", "frontend"],
            &clean_runner(),
            &harness,
        );
        assert_eq!(code, 1i32, "{out}{err}");
        assert!(out.contains("the file is empty"), "{out}");
    }
}

#[test]
fn the_npm_step_makes_a_set_whatever_module_bazel_holds() {
    let aspect = "npm = use_extension(\"@aspect_rules_js//npm:extensions.bzl\", \"npm\")\n";
    let rules_dx = "bazel_dep(name = \"rules_dx\", version = \"1.0.0\")\n";
    let renamed = "bazel_dep(name = \"rules_dx\", version = \"1.0.0\", repo_name = \"dx\")\n";
    let other = format!(
        "{rules_dx}{aspect}npm.npm_translate_lock(name = \"npm_web\", pnpm_lock = \"//other:{}\")\n",
        Ecosystem::Npm.lockfile()
    );
    for (module, folder) in [
        (rules_dx, "web"),
        (renamed, "web"),
        (rules_dx, "packages/@acme/web"),
        (other.as_str(), "web"),
    ] {
        let harness = consumer_harness("npm-advice", module, false);
        write_advisory(&harness, "npm", REACT_ADVISORY);
        for dir in ["other", folder] {
            harness.write_source(
                &format!("{dir}/package.json"),
                "{\"dependencies\": {\"react\": \"18.2.0\"}}\n",
            );
        }
        harness.write_source(
            &format!("other/{}", Ecosystem::Npm.lockfile()),
            "lockfileVersion: '9.0'\n",
        );
        let lock = format!("{folder}/{}", Ecosystem::Npm.lockfile());
        harness.write_source(&lock, REACT_LOCK);
        let argv = ["security", "--output=json"];
        let (code, out, err) = run_with(&argv, &clean_runner(), &harness);
        assert_eq!(code, 0i32, "{out}{err}");
        assert!(
            notices(&out)[0].1.ends_with(", run `dx generate --apply`"),
            "{out}"
        );
        let hubs = dx_adopt::plan_lock_hubs(&SourceTree::changing(&harness.workspace)).unwrap();
        assert!(hubs.notes.is_empty(), "{:?}", hubs.notes);
        harness.write_source("MODULE.bazel", &hubs.edit.unwrap().new);
        let (found_code, found_out, found_err) = run_with(&argv, &clean_runner(), &harness);
        assert_eq!(found_code, 1i32, "{found_out}{found_err}");
        assert_eq!(
            findings(&found_out),
            [("vuln/GHSA-react-0001".to_owned(), lock)],
            "{module}: {found_out}"
        );
    }
}

#[test]
fn an_npm_lock_of_an_audited_workspace_member_names_the_workspace_lock() {
    let harness = npm_harness("npm-member");
    write_advisory(&harness, "npm", NO_ADVISORIES);
    harness.write_source("apps/web/pnpm-workspace.yaml", "packages: [\"libs/*\"]\n");
    harness.write_source(
        "apps/web/pnpm-lock.yaml",
        "lockfileVersion: '9.0'\n\nimporters:\n\n  .: {}\n\n  libs/ui: {}\n",
    );
    for member in ["ui", "new"] {
        harness.write_source(
            &format!("apps/web/libs/{member}/package.json"),
            "{\"dependencies\": {\"react\": \"18.2.0\"}}\n",
        );
    }
    harness.write_source("apps/web/libs/ui/yarn.lock", "");
    let (code, out, err) = run_with(&["security", "--output=json"], &clean_runner(), &harness);
    assert_eq!(code, 0i32, "{out}{err}");
    assert_eq!(
        notices(&out)[0].1,
        "no findings; not checked: not used by MODULE.bazel: apps/web/libs/ui/yarn.lock (npm, dx checks apps/web/pnpm-lock.yaml instead), apps/web/libs/new/package.json (npm); to check apps/web/libs/new/package.json, run `pnpm install --lockfile-only` in apps/web"
    );
}

#[test]
fn another_npm_lock_beside_an_audited_one_is_named_without_a_step() {
    let harness = npm_harness("npm-beside");
    write_advisory(&harness, "npm", NO_ADVISORIES);
    let path = "apps/web/package-lock.json";
    harness.write_source(path, "{}\n");
    let argv = ["security", "--output=json"];
    let (code, out, err) = run_with(&argv, &clean_runner(), &harness);
    assert_eq!(code, 0i32, "{out}{err}");
    assert_eq!(
        notices(&out)[0].1,
        format!(
            "no findings; not checked: not used by MODULE.bazel: {path} (npm, dx checks apps/web/pnpm-lock.yaml instead)"
        )
    );
    harness.write_source(
        "MODULE.bazel",
        &format!(
            "{}tool.lock(file = \"//apps/web:package-lock.json\")\n",
            npm_module()
        ),
    );
    let (used_code, used_out, used_err) = run_with(&argv, &clean_runner(), &harness);
    assert_eq!(used_code, 1i32, "{used_out}{used_err}");
    assert_eq!(
        findings(&used_out),
        [("vuln/unowned-lock".to_owned(), path.to_owned())]
    );
    assert!(
        used_out
            .contains("leave it out of MODULE.bazel, dx checks apps/web/pnpm-lock.yaml instead"),
        "{used_out}"
    );
}

#[test]
fn consumer_npm_missing_snapshot_fails_and_is_never_clean() {
    let harness = npm_harness("npm-missing");
    write_advisory(&harness, "pypi", NO_ADVISORIES);
    let runner = clean_runner();
    let (code, out, err) = run_with(
        &["security", "--output=json", "--offline", "frontend"],
        &runner,
        &harness,
    );
    assert_ne!(code, 0i32, "{out}{err}");
    assert_unassessed(&out, "frontend", "npm", true);
}

#[test]
fn consumer_npm_license_reports_unknown_until_inventoried() {
    let harness = npm_harness("npm-license");
    let runner = clean_runner();
    let (code, out, err) = run_with(&["license", "--output=json", "frontend"], &runner, &harness);
    assert_eq!(code, 1i32, "{out}{err}");
    assert_eq!(
        package_licenses(&out),
        [("react".to_owned(), "UNKNOWN".to_owned())],
        "{out}"
    );
    harness.write_source(
        "license.toml",
        "[policy.distributed]\nallow = [\"MIT\", \"Apache-2.0\"]\nreview = []\ndeny = []\n\n\
         [[inventory]]\npackage = \"react\"\nfamily = \"npm\"\nlicense = \"MIT\"\n\
         versions = \"18.2.0\"\ntext_present = true\n",
    );
    let (code_12, out_13, err_11) =
        run_with(&["license", "--output=json", "frontend"], &runner, &harness);
    assert_eq!(code_12, 0i32, "{out_13}{err_11}");
    assert_eq!(package_licenses(&out_13), [], "{out_13}");
    assert!(results_complete(&out_13), "{out_13}");
}

#[test]
fn an_npm_package_comes_from_the_registry_that_its_set_configures() {
    let own = "https://npm.example.com/own/";
    let public = "https://registry.npmjs.org/";
    let wanted = "react in frontend comes from the private registry https://npm.example.com#65565c68c6c65b15f261e60d1f0015f4 at sha512-abc";
    for (case, file, settings, vulnerable, is_private) in [
        (
            "npm-public",
            ".npmrc",
            format!("registry={public}\n"),
            true,
            false,
        ),
        (
            "npm-npmrc",
            ".npmrc",
            format!("registry={own}\n"),
            false,
            true,
        ),
        (
            "npm-scope",
            ".npmrc",
            format!("@own:registry={own}\n"),
            true,
            false,
        ),
        (
            "npm-workspace",
            "pnpm-workspace.yaml",
            format!("registries:\n  default: {own}\n"),
            false,
            true,
        ),
    ] {
        let harness = npm_harness(case);
        harness.write_source(&format!("apps/web/{file}"), &settings);
        write_advisory(&harness, "npm", REACT_ADVISORY);
        let (code, out, err) = run_with(&["security", "--output=json"], &clean_runner(), &harness);
        assert_eq!(code, 1i32, "{case}: {out}{err}");
        assert_eq!(!findings(&out).is_empty(), vulnerable, "{case}: {out}");
        assert_eq!(out.contains(wanted), is_private, "{case}: {out}");
    }
}
