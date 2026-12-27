use super::support::{consistency, exit_code, js_consistency, js_fixture, testdata_root};
use crate::{WorkspaceLocks, cmd_consistency, cmd_locks, consistency};
use dx_ecosystems::Language;
use dx_error::{ErrorKind, Location};
use std::path::{Path, PathBuf};

pub(super) const MODULE_EMPTY: &str = "maven.install(\n    artifacts = [],\n    lock_file = \"//java/private/deps:maven_install.json\",\n)\n";

const MODULE_JUNIT: &str = "maven.install(\n    artifacts = [\n        \"junit:junit:4.13.2\",\n    ],\n    lock_file = \"//java/private/deps:maven_install.json\",\n)\n";

pub(super) const RENAMED_MANIFEST: &str =
    "[dependencies]\njson = { package = \"serde_json\", version = \"1\" }\n";

const SYN_TWO_VERSIONS: &str = "[[package]]\nname = \"syn\"\nversion = \"1.0.109\"\n\n[[package]]\nname = \"syn\"\nversion = \"2.0.48\"\n";

#[test]
fn ansible_consistency_rejects_a_collection_the_lock_lacks() {
    let dir = dx_test_scratch::tempdir("dx-depcheck-");
    let manifest = dir.path().join("requirements.yml");
    let lock = dir.path().join("ansible.lock.json");
    dx_testing::write(
        &manifest,
        "collections:\n  - name: ansible.posix\n    version: 2.2.2\n  - name: ansible.utils\n    version: 5.1.2\n",
    );
    dx_testing::write(
        &lock,
        r#"{"packages": [{"name": "ansible.posix", "version": "2.2.1"}]}"#,
    );
    let mut out = String::new();
    let mut err = String::new();
    let code = exit_code(cmd_consistency(
        Language::Ansible,
        &manifest,
        &lock,
        &mut out,
        &mut err,
    ));
    assert_ne!(code, 0);
    assert!(
        err.contains("missing lock entry for 'ansible.utils'"),
        "{err}"
    );
    assert!(
        err.contains("stale lock entry for 'ansible.posix'"),
        "{err}"
    );
}

#[test]
fn cc_missing_sha256_fails() {
    let dir = dx_test_scratch::tempdir("dx-depcheck-");
    dx_testing::write(
        &dir.path().join("cc_deps.toml"),
        "[[dep]]\nname = \"greet\"\nversion = \"1.0.0\"\nscope = \"prod\"\n",
    );
    dx_testing::write(
        &dir.path().join("cc_lock.json"),
        r#"{"packages": {"greet": {"version": "1.0.0", "sha256": "abc"}}}"#,
    );
    let mut out = String::new();
    let mut err = String::new();
    let code = exit_code(cmd_consistency(
        Language::Cc,
        &dir.path().join("cc_deps.toml"),
        &dir.path().join("cc_lock.json"),
        &mut out,
        &mut err,
    ));
    assert_eq!(code, 1);
    assert!(err.contains("missing sha256"));
}

#[test]
fn cc_pair_checks_sha256_through_the_shared_body() {
    let dir = dx_test_scratch::tempdir("dx-depcheck-");
    let manifest = dir.path().join("cc_deps.toml");
    let lock = dir.path().join("cc_lock.json");
    dx_testing::write(
        &manifest,
        "[[dep]]\nname = \"greet\"\nversion = \"1.0.0\"\nsha256 = \"abc\"\nscope = \"prod\"\n",
    );
    dx_testing::write(
        &lock,
        r#"{"packages": {"greet": {"version": "1.0.0", "sha256": "abc"}}}"#,
    );
    let mut out = String::new();
    let mut err = String::new();
    let code = exit_code(consistency::check_pair(
        consistency::lock_pair(Language::Cc, &manifest, &lock),
        &mut out,
        &mut err,
    ));
    assert_eq!(code, 0, "{err}");
    dx_testing::write(
        &manifest,
        "[[dep]]\nname = \"greet\"\nversion = \"1.0.0\"\nsha256 = \"def\"\nscope = \"prod\"\n",
    );
    out.clear();
    err.clear();
    let stale_code = exit_code(consistency::check_pair(
        consistency::lock_pair(Language::Cc, &manifest, &lock),
        &mut out,
        &mut err,
    ));
    assert_eq!(stale_code, 1, "{err}");
    assert!(err.contains("stale sha256"), "{err}");
}

#[test]
fn consistency_cmd_error_paths() {
    let dir = dx_test_scratch::tempdir("dx-depcheck-");
    let man = dir.path().join("Cargo.toml");
    let lock = dir.path().join("Cargo.lock");
    let mut out = String::new();
    let mut err = String::new();
    let result = cmd_consistency(
        Language::Rust,
        &dir.path().join("MISSING.toml"),
        &lock,
        &mut out,
        &mut err,
    );
    assert_eq!(
        result.expect_err("missing manifest").kind(),
        ErrorKind::Usage
    );
    assert!(err.contains("manifest missing"), "{err}");

    err.clear();
    dx_testing::write(&man, "not = [valid");
    dx_testing::write(
        &lock,
        "[[package]]\nname = \"anyhow\"\nversion = \"1.0.0\"\n",
    );
    let bad_manifest = cmd_consistency(Language::Rust, &man, &lock, &mut out, &mut err);
    assert_eq!(
        bad_manifest.expect_err("bad manifest").kind(),
        ErrorKind::Failure
    );
    assert!(err.contains("unreadable manifest"), "{err}");

    err.clear();
    dx_testing::write(&man, "[dependencies]\nanyhow = \"1\"\n");
    dx_testing::write(&lock, "[[package]");
    let bad_lock = cmd_consistency(Language::Rust, &man, &lock, &mut out, &mut err);
    assert_eq!(bad_lock.expect_err("bad lock").kind(), ErrorKind::Failure);
    assert!(err.contains("unreadable lock"), "{err}");
}

#[test]
fn an_unreadable_lock_is_named_with_its_line() {
    for (language, manifest, manifest_text, lock, lock_text) in [
        (
            Language::Elixir,
            "mix.exs",
            "defmodule App.MixProject do\n  use Mix.Project\n\n  def project do\n    [app: :app, version: \"0.1.0\", deps: deps()]\n  end\n\n  defp deps do\n    []\n  end\nend\n",
            "hex.lock.json",
            "{\n  \"packages\": [\n",
        ),
        (
            Language::Rust,
            "Cargo.toml",
            "[dependencies]\nanyhow = \"1\"\n",
            "Cargo.lock",
            "version = 4\n\n[[package]\n",
        ),
    ] {
        let dir = dx_test_scratch::tempdir("dx-depcheck-");
        let manifest_path = dir.path().join(manifest);
        let lock_path = dir.path().join(lock);
        dx_testing::write(&manifest_path, manifest_text);
        dx_testing::write(&lock_path, lock_text);
        let mut out = String::new();
        let mut err = String::new();
        let error = cmd_consistency(language, &manifest_path, &lock_path, &mut out, &mut err)
            .expect_err("unreadable lock");
        let shown = lock_path.display().to_string();
        assert!(err.contains(&shown), "{err}");
        assert_eq!(
            error.location(),
            Some(&Location::new(shown).with_line(Some(3)))
        );
    }
}

#[test]
fn a_pnpm_lock_without_the_importer_is_named() {
    let dir = dx_test_scratch::tempdir("dx-depcheck-");
    let manifest = dir.path().join("app/package.json");
    let lock = dir.path().join("pnpm-lock.yaml");
    dx_testing::write(&manifest, "{\"dependencies\": {\"a\": \"1.0.0\"}}");
    dx_testing::write(&lock, "lockfileVersion: '9.0'\nimporters:\n  .: {}\n");
    let mut out = String::new();
    let mut err = String::new();
    let error = cmd_consistency(Language::Js, &manifest, &lock, &mut out, &mut err)
        .expect_err("missing importer");
    let shown = lock.display().to_string();
    assert!(err.contains(&shown), "{err}");
    assert_eq!(error.location(), Some(&Location::new(shown)));
}

#[test]
fn consistency_finds_renamed_crate() {
    let dir = dx_test_scratch::tempdir("dx-depcheck-");
    let man = dir.path().join("Cargo.toml");
    let lock = dir.path().join("Cargo.lock");
    dx_testing::write(&man, RENAMED_MANIFEST);
    dx_testing::write(
        &lock,
        "[[package]]\nname = \"serde_json\"\nversion = \"1.0.100\"\n",
    );
    let mut out = String::new();
    let mut err = String::new();
    let code = exit_code(cmd_consistency(
        Language::Rust,
        &man,
        &lock,
        &mut out,
        &mut err,
    ));
    assert_eq!(code, 0, "{err}");
    dx_testing::write(
        &lock,
        "[[package]]\nname = \"serde_json\"\nversion = \"0.9.0\"\n",
    );
    err.clear();
    let stale_code = exit_code(cmd_consistency(
        Language::Rust,
        &man,
        &lock,
        &mut out,
        &mut err,
    ));
    assert_eq!(stale_code, 1);
    assert!(err.contains("stale lock entry for 'json'"), "{err}");
}

#[test]
fn consistency_missing_entry_prefers_alt_names() {
    let dir = dx_test_scratch::tempdir("dx-depcheck-");
    let man = dir.path().join("Cargo.toml");
    let lock = dir.path().join("Cargo.lock");
    dx_testing::write(
        &man,
        "[dependencies]\ndash-name = \"1\"\nunderscore_name = \"1\"\n",
    );
    dx_testing::write(
        &lock,
        "[[package]]\nname = \"other\"\nversion = \"9.9.9\"\n",
    );
    let mut out = String::new();
    let mut err = String::new();
    let code = exit_code(cmd_consistency(
        Language::Rust,
        &man,
        &lock,
        &mut out,
        &mut err,
    ));
    assert_eq!(code, 1);
    assert!(err.contains("missing lock entry for 'dash-name'"), "{err}");
    assert!(
        err.contains("missing lock entry for 'underscore_name'"),
        "{err}"
    );
}

#[test]
fn consistency_passes_when_any_locked_version_matches() {
    let dir = dx_test_scratch::tempdir("dx-depcheck-");
    let man = dir.path().join("Cargo.toml");
    let lock = dir.path().join("Cargo.lock");
    dx_testing::write(&man, "[dependencies]\nsyn = \"2\"\n");
    dx_testing::write(&lock, SYN_TWO_VERSIONS);
    let mut out = String::new();
    let mut err = String::new();
    let code = exit_code(cmd_consistency(
        Language::Rust,
        &man,
        &lock,
        &mut out,
        &mut err,
    ));
    assert_eq!(code, 0, "{err}");
}

#[test]
fn consistency_stale_cc_sha_fails() {
    let dir = dx_test_scratch::tempdir("dx-depcheck-");
    dx_testing::write(
        &dir.path().join("cc_deps.toml"),
        "[[dep]]\nname = \"greet\"\nversion = \"1.0.0\"\nsha256 = \"aaa\"\nscope = \"prod\"\n",
    );
    dx_testing::write(
        &dir.path().join("cc_lock.json"),
        r#"{"packages": {"greet": {"version": "1.0.0", "sha256": "bbb"}}}"#,
    );
    let mut out = String::new();
    let mut err = String::new();
    let code = exit_code(cmd_consistency(
        Language::Cc,
        &dir.path().join("cc_deps.toml"),
        &dir.path().join("cc_lock.json"),
        &mut out,
        &mut err,
    ));
    assert_eq!(code, 1);
    assert!(err.contains("stale sha256"), "{err}");
}

#[test]
fn consistency_stale_lists_all_locked_versions() {
    let dir = dx_test_scratch::tempdir("dx-depcheck-");
    let man = dir.path().join("Cargo.toml");
    let lock = dir.path().join("Cargo.lock");
    dx_testing::write(&man, "[dependencies]\nsyn = \"3\"\n");
    dx_testing::write(&lock, SYN_TWO_VERSIONS);
    let mut out = String::new();
    let mut err = String::new();
    let code = exit_code(cmd_consistency(
        Language::Rust,
        &man,
        &lock,
        &mut out,
        &mut err,
    ));
    assert_eq!(code, 1);
    assert!(err.contains("lock has 1.0.109, 2.0.48"), "{err}");
}

#[test]
fn js_consistency_checks_concrete_dependency_also_declared_as_peer() {
    for manifest in [
        r#"{"dependencies":{"react":"^18.0.0"},"peerDependencies":{"react":">=16"}}"#,
        r#"{"peerDependencies":{"react":">=16"},"dependencies":{"react":"^18.0.0"}}"#,
        r#"{"devDependencies":{"react":"^18.0.0"},"peerDependencies":{"react":">=16"}}"#,
    ] {
        let missing = js_fixture(
            manifest,
            &[("other", "1.0.0")],
            "import { createElement } from 'react';\nexport const x = createElement;\n",
        );
        let (code, _, err) = js_consistency(missing.path());
        assert_eq!(code, 1, "{manifest}: {err}");
        assert!(err.contains("react"), "{err}");

        let stale = js_fixture(
            manifest,
            &[("react", "17.0.0")],
            "import { createElement } from 'react';\nexport const x = createElement;\n",
        );
        assert_eq!(js_consistency(stale.path()).0, 1, "{manifest}");

        let ok = js_fixture(
            manifest,
            &[("react", "18.2.0")],
            "import { createElement } from 'react';\nexport const x = createElement;\n",
        );
        assert_eq!(js_consistency(ok.path()).0, 0, "{manifest}");
    }
}

#[test]
fn js_consistency_conflicting_and_malformed_manifests_error() {
    let conflict = js_fixture(
        r#"{"dependencies":{"react":"^18.0.0"},"devDependencies":{"react":"^17.0.0"}}"#,
        &[("react", "18.2.0")],
        "",
    );
    assert_eq!(js_consistency(conflict.path()).0, 1);
    let malformed = js_fixture(r#"{"dependencies":{"react":1}}"#, &[], "");
    assert_eq!(js_consistency(malformed.path()).0, 1);
}

#[test]
fn js_consistency_peer_only_is_not_checked() {
    let dir = js_fixture(
        r#"{"peerDependencies":{"react":">=16"}}"#,
        &[("other", "1.0.0")],
        "",
    );
    assert_eq!(js_consistency(dir.path()).0, 0);
}

#[test]
fn locks_all_clean_passes() {
    let dir = dx_test_scratch::tempdir("dx-depcheck-");
    let code = locks_case(dir.path(), false);
    assert_eq!(code, 0);
}

fn locks_case(dir: &Path, stale_cargo: bool) -> i32 {
    write_workspace_locks(dir, stale_cargo);
    let owned = [
        dir.join("Cargo.toml"),
        dir.join("Cargo.lock"),
        dir.join("pyproject.toml"),
        dir.join("uv.lock"),
        dir.join("package.json"),
        dir.join("pnpm-lock.yaml"),
        dir.join("go.mod"),
        dir.join("go.sum"),
        dir.join("MODULE.bazel"),
        dir.join("maven_install.json"),
        dir.join("paket.dependencies"),
        dir.join("paket.lock"),
        dir.join("Gemfile"),
        dir.join("Gemfile.lock"),
    ]
    .into_iter()
    .collect::<Vec<_>>();
    let locks = WorkspaceLocks {
        cargo_lock: &owned[1],
        cargo_manifest: &owned[0],
        go_lock: &owned[7],
        go_manifest: &owned[6],
        maven_artifacts: &owned[8],
        maven_lock: &owned[9],
        paket_lock: &owned[11],
        paket_manifest: &owned[10],
        pnpm_lock: &owned[5],
        pnpm_manifest: &owned[4],
        ruby_lock: &owned[13],
        ruby_manifest: &owned[12],
        uv_lock: &owned[3],
        uv_manifest: &owned[2],
    };
    let mut out = String::new();
    let mut err = String::new();
    exit_code(cmd_locks(&locks, &mut out, &mut err))
}

#[test]
fn locks_cmd_error_paths() {
    for (case, kind) in [
        ("cargo_manifest_missing", ErrorKind::Usage),
        ("cargo_manifest_bad", ErrorKind::Failure),
        ("cargo_lock_bad", ErrorKind::Failure),
        ("maven_artifacts_missing", ErrorKind::Usage),
        ("maven_lock_missing", ErrorKind::Usage),
        ("maven_artifacts_empty", ErrorKind::Failure),
        ("maven_lock_bad", ErrorKind::Failure),
    ] {
        let dir = dx_test_scratch::tempdir("dx-depcheck-");
        write_workspace_locks(dir.path(), false);
        let mut paths = workspace_paths(dir.path());
        match case {
            "cargo_manifest_missing" => paths[0] = dir.path().join("MISSING.toml"),
            "cargo_manifest_bad" => dx_testing::write(&paths[0], "not = [valid"),
            "cargo_lock_bad" => dx_testing::write(&paths[1], "[[package]"),
            "maven_artifacts_missing" => paths[8] = dir.path().join("MISSING.bazel"),
            "maven_lock_missing" => paths[9] = dir.path().join("MISSING.json"),
            "maven_artifacts_empty" => dx_testing::write(&paths[8], MODULE_EMPTY),
            "maven_lock_bad" => dx_testing::write(&paths[9], "{not json"),
            _ => {}
        }
        let locks = locks_from(&paths);
        let mut out = String::new();
        let mut err = String::new();
        let error = cmd_locks(&locks, &mut out, &mut err).expect_err(case);
        assert_eq!(error.kind(), kind, "{case}: {err}");
    }
}

fn locks_from(paths: &[PathBuf; 14]) -> WorkspaceLocks<'_> {
    WorkspaceLocks {
        cargo_lock: &paths[1],
        cargo_manifest: &paths[0],
        go_lock: &paths[7],
        go_manifest: &paths[6],
        maven_artifacts: &paths[8],
        maven_lock: &paths[9],
        paket_lock: &paths[11],
        paket_manifest: &paths[10],
        pnpm_lock: &paths[5],
        pnpm_manifest: &paths[4],
        ruby_lock: &paths[13],
        ruby_manifest: &paths[12],
        uv_lock: &paths[3],
        uv_manifest: &paths[2],
    }
}

#[test]
fn locks_missing_file_is_actionable() {
    let dir = dx_test_scratch::tempdir("dx-depcheck-");
    write_workspace_locks(dir.path(), false);
    let missing = dir.path().join("MISSING.lock");
    let uv_manifest = dir.path().join("pyproject.toml");
    let uv_lock = dir.path().join("uv.lock");
    let pnpm_manifest = dir.path().join("package.json");
    let pnpm_lock = dir.path().join("pnpm-lock.yaml");
    let go_manifest = dir.path().join("go.mod");
    let go_lock = dir.path().join("go.sum");
    let maven_artifacts = dir.path().join("MODULE.bazel");
    let maven_lock = dir.path().join("maven_install.json");
    let paket_manifest = dir.path().join("paket.dependencies");
    let paket_lock = dir.path().join("paket.lock");
    let ruby_manifest = dir.path().join("Gemfile");
    let ruby_lock = dir.path().join("Gemfile.lock");
    let cargo_manifest = dir.path().join("Cargo.toml");
    let locks = WorkspaceLocks {
        cargo_lock: &missing,
        cargo_manifest: &cargo_manifest,
        go_lock: &go_lock,
        go_manifest: &go_manifest,
        maven_artifacts: &maven_artifacts,
        maven_lock: &maven_lock,
        paket_lock: &paket_lock,
        paket_manifest: &paket_manifest,
        pnpm_lock: &pnpm_lock,
        pnpm_manifest: &pnpm_manifest,
        ruby_lock: &ruby_lock,
        ruby_manifest: &ruby_manifest,
        uv_lock: &uv_lock,
        uv_manifest: &uv_manifest,
    };
    let mut out = String::new();
    let mut err = String::new();
    assert_eq!(exit_code(cmd_locks(&locks, &mut out, &mut err)), 2);
    assert!(err.contains("lock missing"));
}

#[test]
fn locks_stale_dialect_fails() {
    let dir = dx_test_scratch::tempdir("dx-depcheck-");
    let code = locks_case(dir.path(), true);
    assert_eq!(code, 1);
}

#[test]
fn parity_consistency_missing_lock_is_actionable() {
    let root = testdata_root();
    let man = root.join("rust/ok_used/Cargo.toml");
    let lock = root.join("rust/ok_used/MISSING.lock");
    let mut out = String::new();
    let mut err = String::new();
    let code = exit_code(cmd_consistency(
        Language::Rust,
        &man,
        &lock,
        &mut out,
        &mut err,
    ));
    assert_eq!(code, 2);
}

#[test]
fn paket_requirements_are_compared_whole_and_within_their_group() {
    let two_groups = "nuget A 11.0.102\ngroup Lint\nnuget A 10.1.201\nnuget B 1.0.0\n";
    for (manifest, main, lint, want) in [
        ("nuget A = 3.2.4\n", "3.2.4", "", 0),
        ("nuget A = 3.2.4\n", "3.2.5", "", 1),
        ("nuget A >= 1.0 < 2.0\n", "1.5.0", "", 0),
        ("nuget A >= 1.0 < 2.0\n", "2.5.0", "", 1),
        ("nuget A ~> 1.0 >= 1.0.3\n", "1.0.2", "", 1),
        ("nuget A @~> 1.2 framework: net10.0\n", "1.3.0", "", 0),
        ("nuget A !~> 1.2 rc // note\n", "2.0.0", "", 1),
        ("nuget A prerelease\n", "2.0.0", "", 0),
        ("nuget A >= 4.0 prerelease\n", "4.0.0-beta1", "", 0),
        ("nuget A >= 4.0 prerelease\n", "4.1.0", "", 0),
        ("nuget A >= 4.0 prerelease\n", "3.9.0-beta1", "", 1),
        ("nuget A >= 4.0 < 5.0 prerelease\n", "4.0.0-beta1", "", 0),
        ("nuget A >= 4.0 < 5.0 prerelease\n", "5.1.0-beta1", "", 1),
        ("nuget A ~> 4.0 prerelease // note\n", "4.0.0-beta1", "", 0),
        ("nuget A > 4.0 prerelease\n", "4.0.0-beta1", "", 1),
        ("nuget A == 4.0 prerelease\n", "4.0.0-beta1", "", 1),
        ("nuget A == 4.0 prerelease\n", "4.0.0", "", 0),
        ("nuget A 4.0 prerelease\n", "4.0.0-beta1", "", 0),
        ("nuget A >= 4.0 alpha beta\n", "4.0.0-beta1", "", 0),
        ("nuget A >= 4.0 rc\n", "4.0.0-beta1", "", 1),
        ("nuget A >= 4.0\n", "4.0.0-beta1", "", 1),
        ("nuget A 1.0.0$\n", "1.0.0", "", 1),
        (
            two_groups,
            "11.0.102",
            "    A (10.1.201)\n    B (1.0.0)\n",
            0,
        ),
        (
            two_groups,
            "10.1.201",
            "    A (10.1.201)\n    B (1.0.0)\n",
            1,
        ),
        (
            two_groups,
            "11.0.102",
            "    A (11.0.102)\n    B (1.0.0)\n",
            1,
        ),
        (two_groups, "11.0.102", "    B (1.0.0)\n", 1),
    ] {
        let dir = dx_test_scratch::tempdir("dx-depcheck-");
        let paths = [
            dir.path().join("paket.dependencies"),
            dir.path().join("paket.lock"),
        ];
        let source = "NUGET\n  remote: https://api.nuget.org/v3/index.json\n";
        dx_testing::write(&paths[0], manifest);
        dx_testing::write(
            &paths[1],
            format!("{source}    A ({main})\n\nGROUP Lint\n{source}{lint}"),
        );
        let mut out = String::new();
        let mut err = String::new();
        let code = exit_code(cmd_consistency(
            Language::Csharp,
            &paths[0],
            &paths[1],
            &mut out,
            &mut err,
        ));
        assert_eq!(code, want, "{manifest}{main} {lint}{err}");
    }
}

#[test]
fn parity_consistency_truth_table() {
    for eco in [
        Language::Rust,
        Language::Python,
        Language::Js,
        Language::Ts,
        Language::Go,
        Language::Java,
        Language::Kotlin,
        Language::Scala,
        Language::Csharp,
        Language::Fsharp,
        Language::Cc,
    ] {
        assert_eq!(consistency(eco, "ok_used"), 0, "{eco:?} ok_used");
        assert_eq!(consistency(eco, "stale"), 1, "{eco:?} stale");
        assert_eq!(consistency(eco, "unused"), 0, "{eco:?} unused");
        assert_eq!(
            consistency(eco, "transitive_shared"),
            0,
            "{eco:?} transitive"
        );
        assert_eq!(consistency(eco, "exception"), 0, "{eco:?} exception");
        assert_eq!(consistency(eco, "category"), 0, "{eco:?} category");
        assert_eq!(consistency(eco, "category_ok"), 0, "{eco:?} category_ok");
        assert_eq!(consistency(eco, "platform_optional"), 0, "{eco:?} platform");
    }
}

#[test]
fn powershell_consistency_flags_old_install() {
    let dir = dx_test_scratch::tempdir("dx-depcheck-");
    let psd1 = dir.path().join("M.psd1");
    let lock = dir.path().join("powershell.lock.json");
    dx_testing::write(
        &psd1,
        "@{ RequiredModules = @(@{ ModuleName = 'Pester'; ModuleVersion = '5.0.0' }) }\n",
    );
    dx_testing::write(
        &lock,
        r#"{"packages": [{"name": "Pester", "version": "4.10.1"}]}"#,
    );
    let mut out = String::new();
    let mut err = String::new();
    let code = exit_code(cmd_consistency(
        Language::Powershell,
        &psd1,
        &lock,
        &mut out,
        &mut err,
    ));
    assert_eq!(code, 1);
    assert!(err.contains("stale lock entry for 'Pester'"), "{err}");
}

#[test]
fn ruby_consistency_accepts_pessimistic() {
    for (locked, want) in [("3.13.0", 0), ("4.0.0", 1)] {
        let dir = dx_test_scratch::tempdir("dx-depcheck-");
        dx_testing::write(
            &dir.path().join("Gemfile"),
            "source \"https://rubygems.org\"\n\ngem \"rspec\", \"~> 3.13\"\n",
        );
        dx_testing::write(
            &dir.path().join("Gemfile.lock"),
            format!("GEM\n  remote: https://rubygems.org/\n  specs:\n    rspec ({locked})\n"),
        );
        let mut out = String::new();
        let mut err = String::new();
        let code = exit_code(cmd_consistency(
            Language::Ruby,
            &dir.path().join("Gemfile"),
            &dir.path().join("Gemfile.lock"),
            &mut out,
            &mut err,
        ));
        assert_eq!(code, want, "{locked} {err}");
    }
}

#[test]
fn every_gem_is_compared_with_all_its_requirements() {
    let dir = dx_test_scratch::tempdir("dx-depcheck-");
    let manifest = dir.path().join("Gemfile");
    let lock = dir.path().join("Gemfile.lock");
    dx_testing::write(&lock, "GEM\n  specs:\n    rake (13.2.1)\n");
    let stale = Some("stale lock entry for 'rake'");
    for (gems, want) in [
        ("gem(\"rake\", \"~> 13.0\")", None),
        ("gem(\"rake\", \"~> 12.0\")", stale),
        ("gem \"rake\", \">= 1\", \"< 14\"", None),
        ("gem \"rake\", \">= 1\",\n  \"< 2\"", stale),
        (
            "gem \"rake\", \"~> 14.0\", platforms: :jruby\ngem \"rake\", \"~> 13.0\"",
            None,
        ),
        (
            "gem \"rake\", \"~> 13.0\"\ngroup :test do\n  gem \"rake\", \"~> 12.0\", platforms: :jruby\nend",
            None,
        ),
        (
            "gem \"rake\", \"~> 14.0\"\ngem \"rake\", \"~> 12.0\", platforms: :jruby",
            Some("manifest requires ~> 14.0 || ~> 12.0, lock has 13.2.1"),
        ),
        ("gem \"rake\"\ngem name", Some("line 2")),
    ] {
        dx_testing::write(&manifest, format!("{gems}\n"));
        let mut err = String::new();
        let result = cmd_consistency(
            Language::Ruby,
            &manifest,
            &lock,
            &mut String::new(),
            &mut err,
        );
        let problem = result.err().map(|error| format!("{err}{error}"));
        assert_eq!(problem.is_some(), want.is_some(), "{gems} {problem:?}");
        assert!(
            problem.unwrap_or_default().contains(want.unwrap_or("")),
            "{gems} {err}"
        );
    }
}

#[test]
fn ruby_consistency_ok() {
    let dir = dx_test_scratch::tempdir("dx-depcheck-");
    dx_testing::write(
        &dir.path().join("Gemfile"),
        "source \"https://rubygems.org\"\n\ngem \"rspec\", \"3.13.0\"\n",
    );
    dx_testing::write(
        &dir.path().join("Gemfile.lock"),
        "GEM\n  remote: https://rubygems.org/\n  specs:\n    rspec (3.13.0)\n",
    );
    let mut out = String::new();
    let mut err = String::new();
    let code = exit_code(cmd_consistency(
        Language::Ruby,
        &dir.path().join("Gemfile"),
        &dir.path().join("Gemfile.lock"),
        &mut out,
        &mut err,
    ));
    assert_eq!(code, 0, "{err}");
}

fn workspace_paths(dir: &Path) -> [PathBuf; 14] {
    [
        dir.join("Cargo.toml"),
        dir.join("Cargo.lock"),
        dir.join("pyproject.toml"),
        dir.join("uv.lock"),
        dir.join("package.json"),
        dir.join("pnpm-lock.yaml"),
        dir.join("go.mod"),
        dir.join("go.sum"),
        dir.join("MODULE.bazel"),
        dir.join("maven_install.json"),
        dir.join("paket.dependencies"),
        dir.join("paket.lock"),
        dir.join("Gemfile"),
        dir.join("Gemfile.lock"),
    ]
}

fn write_workspace_locks(dir: &Path, stale_cargo: bool) {
    dx_testing::write(&dir.join("Cargo.toml"), "[dependencies]\nanyhow = \"1\"\n");
    dx_testing::write(
        &dir.join("Cargo.lock"),
        if stale_cargo {
            "[[package]]\nname = \"anyhow\"\nversion = \"0.9.0\"\n"
        } else {
            "[[package]]\nname = \"anyhow\"\nversion = \"1.0.0\"\n"
        },
    );
    dx_testing::write(
        &dir.join("pyproject.toml"),
        "[project]\nname = \"x\"\nversion = \"0.1.0\"\ndependencies = [\"anyhow>=1\"]\n",
    );
    dx_testing::write(
        &dir.join("uv.lock"),
        "version = 1\n\n[[package]]\nname = \"anyhow\"\nversion = \"1.0.0\"\nsource = { registry = \"https://pypi.org/simple\" }\n",
    );
    dx_testing::write(
        &dir.join("package.json"),
        "{\"dependencies\": {\"left-pad\": \"^1.0.0\"}}",
    );
    dx_testing::write(
        &dir.join("pnpm-lock.yaml"),
        "lockfileVersion: '9.0'\nimporters:\n  .:\n    dependencies:\n      left-pad:\n        specifier: ^1.0.0\n        version: 1.0.0\npackages:\n  left-pad@1.0.0:\n    resolution: {integrity: sha512-x}\n",
    );
    dx_testing::write(
        &dir.join("go.mod"),
        "module example.com/x\n\ngo 1.24\n\nrequire github.com/google/go-cmp v0.5.0\n",
    );
    dx_testing::write(
        &dir.join("go.sum"),
        "github.com/google/go-cmp v0.5.0 h1:abc=\ngithub.com/google/go-cmp v0.5.0/go.mod h1:def=\n",
    );
    dx_testing::write(&dir.join("MODULE.bazel"), MODULE_JUNIT);
    dx_testing::write(
        &dir.join("maven_install.json"),
        "{\"artifacts\": {\"junit:junit\": {\"version\": \"4.13.2\"}}}",
    );
    dx_testing::write(
        &dir.join("paket.dependencies"),
        "source https://nuget.org/api/v2\nnuget FSharp.Core 10.1.201\n",
    );
    dx_testing::write(
        &dir.join("paket.lock"),
        "NUGET\n  remote: https://nuget.org/api/v2\n    FSharp.Core (10.1.201)\n",
    );
    dx_testing::write(
        &dir.join("Gemfile"),
        "source \"https://rubygems.org\"\n\ngem \"rspec\", \"~> 3.13\"\n",
    );
    dx_testing::write(
        &dir.join("Gemfile.lock"),
        "GEM\n  remote: https://rubygems.org/\n  specs:\n    rspec (3.13.0)\n",
    );
}

#[test]
fn zig_consistency_flags_stale_hash() {
    let dir = dx_test_scratch::tempdir("dx-depcheck-");
    let zon = dir.path().join("build.zig.zon");
    let lock = dir.path().join("zig.lock.json");
    dx_testing::write(
        &zon,
        ".{ .dependencies = .{ .a = .{ .url = \"u\", .hash = \"new\" } } }\n",
    );
    dx_testing::write(&lock, r#"{"packages": [{"name": "a", "version": "old"}]}"#);
    let mut out = String::new();
    let mut err = String::new();
    let code = exit_code(cmd_consistency(
        Language::Zig,
        &zon,
        &lock,
        &mut out,
        &mut err,
    ));
    assert_eq!(code, 1);
    assert!(err.contains("stale hash for 'a'"), "{err}");
}
