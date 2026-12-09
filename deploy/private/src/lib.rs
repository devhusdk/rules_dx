//! Deploy tools: staging, signing and publishing to package registries.

#![deny(clippy::indexing_slicing, clippy::string_slice)]
#![expect(
    clippy::disallowed_methods,
    reason = "runs local tools that exit on their own"
)]

extern crate alloc;

mod api_compat;
mod archive;
mod cloudflare;
mod conan;
mod config;
mod cpan;
mod crates;
pub mod entry;
mod github;
mod go_api;
mod hackage;
mod helm;
mod hex;
mod homebrew;
pub mod http;
mod imports;
mod luarocks;
mod maven;
mod npm;
mod nuget;
mod oci;
mod oci_scan;
mod octopus;
mod opam;
mod packagist;
mod pub_dev;
mod pypi;
mod registry;
mod rubygems;
mod run;
pub mod signing;
mod stage;
#[cfg(test)]
pub(crate) mod test_support;

pub use archive::*;
pub use cloudflare::*;
pub(crate) use conan::{ConanLaunch, conan_main};
pub use config::*;
pub(crate) use cpan::cpan_main;
pub(crate) use crates::{CratesApiCheck, crates_main_checked};
pub(crate) use hackage::hackage_main;
pub(crate) use helm::{HelmFile, HelmLaunch, helm_main};
pub(crate) use hex::hex_main;
pub(crate) use homebrew::{HomebrewLaunch, homebrew_tap_main};
pub use imports::*;
pub(crate) use luarocks::luarocks_main;
pub(crate) use maven::{MavenLaunch, maven_main};
pub use npm::*;
pub(crate) use nuget::{NugetApiCheck, nuget_main_checked};
pub(crate) use oci::{archive_oci_layout, oci_main};
pub(crate) use oci_scan::{OciChecks, ScanMode};
pub use octopus::*;
pub(crate) use opam::opam_main;
pub(crate) use packagist::packagist_main;
pub(crate) use pub_dev::{PubApiCheck, pub_main_checked};
pub use pypi::*;
pub(crate) use rubygems::rubygems_main;
pub use run::{DeployRun, check_files_size_budget, deploy_build_mode};
pub use stage::*;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::conan::CONAN_GATE;
    use crate::cpan::CPAN_GATE;
    use crate::crates::{CRATES_GATE, crates_main};
    use crate::github::{GITHUB_GATE, github_main, github_release_command};
    #[cfg(unix)]
    use crate::github::{GoApi, Notes, ReleaseBody, Signing, github_main_checked};
    use crate::hackage::HACKAGE_GATE;
    use crate::hex::HEX_GATE;
    use crate::luarocks::LUAROCKS_GATE;
    use crate::maven::MAVEN_GATE;
    use crate::maven::tests::central_pom;
    use crate::nuget::{NUGET_GATE, nuget_main};
    use crate::oci::{OCI_GATE, oci_build_layout};
    use crate::opam::OPAM_GATE;
    use crate::packagist::PACKAGIST_GATE;
    use crate::rubygems::RUBYGEMS_GATE;
    use crate::run::OwnerGate;
    use crate::test_support::*;
    use alloc::collections::BTreeSet;
    use dx_ecosystems::Ecosystem;
    use std::collections::HashMap;
    use std::env;
    use std::fs;
    use std::io;
    use std::path::Path;

    #[test]
    fn command_formatters_cover_optional_segments() {
        assert_eq!(
            github_release_command("v1", &[]),
            "gh release create v1 --draft --verify-tag"
        );
    }

    #[test]
    fn launchers_reject_extra_arguments() {
        let argv = vec!["prog".to_owned(), "out".to_owned(), "extra".to_owned()];
        let spec = OctopusLaunch {
            package_rloc: "demo.tar.gz",
            package: "demo",
            deploy_name: "demo",
            project: "demo",
            channel: "Default",
            version: "1.0.0",
            deploy_to: &[],
            space_default: "",
            url_default: "https://octopus.example.invalid",
        };
        assert_eq!(archive_main("a", "b", "c", &argv), 1i32);
        assert_eq!(
            pypi_main("a", "b", "c", "https://pypi.invalid", &argv),
            1i32
        );
        assert_eq!(
            nuget_main("a", "b", "", "", "https://nuget.invalid", &argv),
            1i32
        );
        assert_eq!(crates_main(&["a".to_owned()], "b", "1.0.0", &argv), 1i32);
        assert_eq!(github_main(&["a".to_owned()], "b", "v1.0.0", &argv), 1i32);
        assert_eq!(
            maven_main(
                &MavenLaunch {
                    jar_rloc: "a",
                    pom_rloc: "b",
                    sources_rloc: "",
                    javadoc_rloc: "",
                    group: "com.example",
                    artifact: "demo",
                    version: "1.0.0",
                    api_compat: "off",
                    api_baseline: "registry",
                    ..Default::default()
                },
                &argv
            ),
            1i32
        );
        assert_eq!(
            oci_main(
                "a",
                "registry.invalid",
                "demo/app",
                "1.0.0",
                "linux/amd64",
                &OciChecks::default(),
                &argv
            ),
            1i32
        );
        assert_eq!(octopus_main(&spec, &argv), 1i32);
        assert_eq!(npm_deploy_main(&argv, "a", "b"), 1i32);
    }

    #[test]
    fn launchers_report_missing_pinned_inputs() {
        if env_test_in_child("tests::launchers_report_missing_pinned_inputs") {
            return;
        }
        let outdir = tempfile_stage_dir("dx-deploy-missing-").expect("outdir");
        let argv = vec!["prog".to_owned(), outdir.to_string_lossy().into_owned()];
        with_env(
            &[
                ("RUNFILES_DIR", Some(outdir.to_string_lossy().as_ref())),
                ("RUNFILES_MANIFEST_FILE", None),
            ],
            || {
                let missing = "dx-absent-pinned-input-xyz";
                assert_eq!(archive_main(missing, missing, missing, &argv), 1i32);
                assert_eq!(
                    pypi_main(missing, missing, "demo", "https://pypi.invalid", &argv),
                    1i32
                );
                assert_eq!(
                    nuget_main(missing, "demo", "", "", "https://nuget.invalid", &argv),
                    1i32
                );
                assert_eq!(
                    crates_main(&[missing.to_owned()], "demo", "1.0.0", &argv),
                    1i32
                );
                assert_eq!(
                    github_main(&[missing.to_owned()], "demo", "v1.0.0", &argv),
                    1i32
                );
                assert_eq!(
                    maven_main(
                        &MavenLaunch {
                            jar_rloc: missing,
                            pom_rloc: missing,
                            sources_rloc: "",
                            javadoc_rloc: "",
                            group: "com.example",
                            artifact: "demo",
                            version: "1.0.0",
                            api_compat: "off",
                            api_baseline: "registry",
                            ..Default::default()
                        },
                        &argv
                    ),
                    1i32
                );
                assert_eq!(
                    oci_main(
                        missing,
                        "registry.invalid",
                        "demo/app",
                        "1.0.0",
                        "linux/amd64",
                        &OciChecks::default(),
                        &argv
                    ),
                    1i32
                );
                let spec = OctopusLaunch {
                    package_rloc: missing,
                    package: "demo",
                    deploy_name: "demo",
                    project: "demo",
                    channel: "Default",
                    version: "1.0.0",
                    deploy_to: &[],
                    space_default: "",
                    url_default: "https://octopus.example.invalid",
                };
                assert_eq!(octopus_main(&spec, &argv), 1i32);
                let mismatch = OctopusLaunch {
                    package_rloc: "octopus_demo.1.0.0.tar.gz",
                    package: "octopus_demo",
                    version: "2.0.0",
                    ..spec
                };
                assert_eq!(octopus_main(&mismatch, &argv), 1i32);
            },
        );
        fs::remove_dir_all(&outdir).expect("cleanup");
    }

    #[test]
    fn owner_gates_accept_only_exact_approval() {
        let gates = [
            &PYPI_GATE,
            &NUGET_GATE,
            &CONAN_GATE,
            &CPAN_GATE,
            &HACKAGE_GATE,
            &LUAROCKS_GATE,
            &OPAM_GATE,
            &PACKAGIST_GATE,
            &CRATES_GATE,
            &HEX_GATE,
            &RUBYGEMS_GATE,
            &GITHUB_GATE,
            &MAVEN_GATE,
            &OCI_GATE,
            &OCTOPUS_GATE,
            &NPM_GATE,
        ];
        let tools: BTreeSet<&str> = gates.iter().map(|gate| gate.tool).collect();
        let approvals: BTreeSet<&str> = gates.iter().map(|gate| gate.approved).collect();
        assert_eq!(tools.len(), gates.len());
        assert_eq!(approvals.len(), gates.len());
        for gate in gates {
            let base: HashMap<&str, &str> =
                gate.credentials.iter().map(|key| (*key, "x")).collect();
            let run = |env: &HashMap<&str, &str>| {
                gate.refusal(|key| env.get(key).copied().unwrap_or_default().to_owned())
            };
            let approval_text = format!("{}=1 (owner approval)", gate.approved);
            let message = run(&base).unwrap_or_default();
            assert!(
                message.starts_with(&format!("{}: ", gate.tool)),
                "{message}"
            );
            assert!(message.contains(&approval_text), "{message}");
            for value in ["", "0", "true", "yes", " 1", "1 "] {
                let mut env = base.clone();
                let _unused1 = env.insert(gate.approved, value);
                let message_inner = run(&env).unwrap_or_default();
                assert!(
                    message_inner.starts_with(&format!("{}: ", gate.tool)),
                    "{value:?}: {message_inner}"
                );
                assert!(
                    message_inner.contains(&approval_text),
                    "{value:?}: {message_inner}"
                );
            }
            let mut env = base.clone();
            let _unused2 = env.insert(gate.approved, "1");
            assert_eq!(run(&env), None, "{}", gate.tool);
            for credential in gate.credentials {
                let mut env_3 = env.clone();
                let _unused3 = env_3.insert(credential, "");
                let message_next = run(&env_3).unwrap_or_default();
                assert!(
                    message_next.starts_with(&format!("{}: ", gate.tool)),
                    "{message_next}"
                );
                assert!(message_next.contains(credential), "{message_next}");
                assert!(
                    message_next.contains(&format!("{}=1", gate.approved)),
                    "{message_next}"
                );
            }
            let lookup = |env_next: &HashMap<&str, &str>, key: &str| {
                env_next.get(key).copied().unwrap_or_default().to_owned()
            };
            for env_owned in [base.clone(), env.clone()] {
                let refusal = run(&env_owned);
                match gate.authorize(|key| lookup(&env_owned, key)) {
                    Ok(secrets) => {
                        assert_eq!(refusal, None, "{}", gate.tool);
                        for credential in gate.credentials {
                            assert_eq!(secrets.get(credential), "x");
                        }
                    }
                    Err(error) => assert_eq!(Some(error), refusal, "{}", gate.tool),
                }
            }
            for value in ["", "0", "true", "yes", " 1", "1 "] {
                let mut env_2 = base.clone();
                let _unused4 = env_2.insert("DX_DEPLOY_LIVE", value);
                assert!(
                    !OwnerGate::requested(|key| lookup(&env_2, key)),
                    "{value:?}"
                );
            }
            let mut env_inner = base.clone();
            let _unused5 = env_inner.insert("DX_DEPLOY_LIVE", "1");
            assert!(
                OwnerGate::requested(|key| lookup(&env_inner, key)),
                "{}",
                gate.tool
            );
        }
    }

    #[test]
    fn launchers_refuse_live_publish_without_owner_approval() {
        if env_test_in_child("tests::launchers_refuse_live_publish_without_owner_approval") {
            return;
        }
        let outdir = tempfile_stage_dir("dx-deploy-live-").expect("outdir");
        let argv = vec!["prog".to_owned(), outdir.to_string_lossy().into_owned()];
        let runfiles = outdir.join("runfiles");
        fs::create_dir_all(&runfiles).expect("runfiles");
        assert!(runfiles.is_dir());
        let missing = "dx-absent-pinned-input-xyz";
        with_env(
            &[
                (
                    "RUNFILES_DIR",
                    Some(outdir.join("runfiles").to_string_lossy().as_ref()),
                ),
                ("RUNFILES_MANIFEST_FILE", None),
                ("DX_DEPLOY_LIVE", Some("1")),
                ("PYPI_API_TOKEN", Some("")),
                ("PYPI_PUBLISH_APPROVED", Some("1")),
            ],
            || {
                assert_eq!(
                    pypi_main(missing, missing, "demo", "https://pypi.invalid", &argv),
                    1i32,
                    "pypi needs a resolvable wheel before the token gate"
                );
            },
        );
        with_env(
            &[
                ("DX_DEPLOY_LIVE", Some("1")),
                ("NUGET_PUBLISH_APPROVED", Some("1")),
            ],
            || {
                assert_eq!(
                    nuget_main(missing, "demo", "", "", "https://nuget.invalid", &argv),
                    1i32
                );
            },
        );
        with_env(
            &[
                ("DX_DEPLOY_LIVE", Some("1")),
                ("GITHUB_PUBLISH_APPROVED", Some("1")),
            ],
            || {
                assert_eq!(
                    github_main(&[missing.to_owned()], "demo", "v0.0.0-dryrun", &argv),
                    1i32
                );
            },
        );
        with_env(
            &[
                ("DX_DEPLOY_LIVE", Some("1")),
                ("MAVEN_PUBLISH_APPROVED", Some("1")),
            ],
            || {
                assert_eq!(
                    maven_main(
                        &MavenLaunch {
                            jar_rloc: missing,
                            pom_rloc: missing,
                            sources_rloc: "",
                            javadoc_rloc: "",
                            group: "com.example",
                            artifact: "demo",
                            version: "0.0.0",
                            api_compat: "off",
                            api_baseline: "registry",
                            ..Default::default()
                        },
                        &argv
                    ),
                    1i32
                );
            },
        );
        with_env(
            &[
                ("DX_DEPLOY_LIVE", Some("1")),
                ("OCI_PUBLISH_APPROVED", Some("1")),
            ],
            || {
                assert_eq!(
                    oci_main(
                        missing,
                        "registry.invalid",
                        "demo/app",
                        "0.0.0",
                        "linux/amd64",
                        &OciChecks::default(),
                        &argv
                    ),
                    1i32
                );
            },
        );
        with_env(
            &[
                ("DX_DEPLOY_LIVE", Some("1")),
                ("CRATES_PUBLISH_APPROVED", Some("1")),
            ],
            || {
                assert_eq!(
                    crates_main(&[missing.to_owned()], "demo", "0.0.0", &argv),
                    1i32
                );
            },
        );
        let crates_runfiles = outdir.join("crates_runfiles");
        stage_runfiles_inputs(&crates_runfiles);
        with_env(
            &[
                (
                    "RUNFILES_DIR",
                    Some(crates_runfiles.to_string_lossy().as_ref()),
                ),
                ("RUNFILES_MANIFEST_FILE", None),
                ("DX_DEPLOY_LIVE", Some("1")),
                ("CRATES_ALLOW_DIRTY", Some("1")),
                ("CRATES_PUBLISH_APPROVED", None),
                ("CRATES_API_TOKEN", None),
            ],
            || {
                assert_eq!(
                    crates_main(
                        &[
                            Ecosystem::Cargo.manifest_name().to_owned(),
                            "lib.rs".to_owned()
                        ],
                        "crates_demo",
                        "1.0.0",
                        &argv
                    ),
                    1i32,
                    "CRATES_ALLOW_DIRTY=1 must refuse a live publish"
                );
            },
        );
        with_env(
            &[
                (
                    "RUNFILES_DIR",
                    Some(outdir.join("runfiles").to_string_lossy().as_ref()),
                ),
                ("RUNFILES_MANIFEST_FILE", None),
                ("DX_DEPLOY_LIVE", Some("1")),
                ("NPM_PUBLISH_APPROVED", Some("1")),
                ("NPM_API_TOKEN", None),
                ("NPM_PUBLISH_DRY_RUN", None),
            ],
            || {
                assert_eq!(npm_deploy_main(&argv, missing, missing), 1i32);
            },
        );
        fs::remove_dir_all(&outdir).expect("cleanup");
    }

    #[cfg(unix)]
    #[test]
    fn breaking_api_change_stops_a_live_publish_before_the_gate() {
        if env_test_in_child("tests::breaking_api_change_stops_a_live_publish_before_the_gate") {
            return;
        }
        let scratch = scratch_dir();
        let repo = scratch.path().join("repo");
        let runfiles = scratch.path().join("runfiles");
        drop(write_crate_file(
            &repo,
            Ecosystem::Cargo.manifest_name(),
            "[package]\nname = \"demo\"\nversion = \"1.2.0\"\n",
        ));
        fs::create_dir_all(&runfiles).expect("runfiles");
        for args in [
            &["init", "-q"][..],
            &["add", "."],
            &["commit", "-q", "-m", "x"],
            &["tag", "v1.2.0"],
        ] {
            drop(dx_test_scratch::git(&repo, &repo, args).unwrap());
        }
        let wheel =
            zip_archive(&[("demo-1.3.0.dist-info/RECORD", &b""[..], 0o644)]).expect("wheel");
        fs::write(runfiles.join("demo-1.3.0-py3-none-any.whl"), wheel).expect("wheel");
        fs::write(
            runfiles.join(Ecosystem::Cargo.manifest_name()),
            "[package]\nname = \"demo\"\nversion = \"1.3.0\"\n",
        )
        .expect("manifest");
        fs::write(runfiles.join("lib.rs"), "\n").expect("lib");
        let marker = |name: &str| scratch.path().join(name);
        for (tool, output) in [
            (
                "griffe",
                "src/pkg/__init__.py:1: pkg.hello: Public object was removed",
            ),
            ("semver", "--- failure pub_fn_missing: pub fn removed ---"),
        ] {
            let fake = runfiles.join(tool);
            dx_testing::executable_script(
                &fake,
                &format!(
                    "#!/bin/sh\ntouch {}\necho '{output}'\nexit 1\n",
                    marker(tool).display()
                ),
            );
        }
        for tool in ["cargo", "rustc", "rustdoc"] {
            dx_testing::executable_script(&runfiles.join(tool), "#!/bin/sh\nexit 0\n");
        }
        let outdir = tempfile_stage_dir("dx-deploy-api-").expect("outdir");
        let argv = vec!["prog".to_owned(), outdir.to_string_lossy().into_owned()];
        let repo_dir = repo.display().to_string();
        with_env(
            &[
                ("RUNFILES_DIR", Some(runfiles.to_string_lossy().as_ref())),
                ("RUNFILES_MANIFEST_FILE", None),
                ("BUILD_WORKSPACE_DIRECTORY", Some(repo_dir.as_str())),
                ("DX_DEPLOY_LIVE", Some("1")),
                ("PYPI_API_TOKEN", None),
                ("CRATES_API_TOKEN", None),
            ],
            || {
                let pypi = PypiApiCheck {
                    mode: "fail",
                    baseline: "git",
                    package: "pkg",
                    src: "src",
                    griffe_rloc: "griffe",
                    attestations_rloc: "",
                };
                assert_eq!(
                    pypi_main_checked(
                        "demo-1.3.0-py3-none-any.whl",
                        "",
                        "demo",
                        "https://pypi.invalid",
                        &pypi,
                        &argv
                    ),
                    1i32
                );
                assert!(marker("griffe").exists(), "pypi live run skipped the check");
                let crates = CratesApiCheck {
                    api_compat: "fail",
                    api_baseline: "git",
                    semver_checks_rloc: "semver",
                    crate_dir: "",
                    cargo_rloc: "cargo",
                    rustc_rloc: "rustc",
                    rustdoc_rloc: "rustdoc",
                };
                assert_eq!(
                    crates_main_checked(
                        &[
                            Ecosystem::Cargo.manifest_name().to_owned(),
                            "lib.rs".to_owned()
                        ],
                        "demo",
                        "1.3.0",
                        &crates,
                        &argv
                    ),
                    1i32
                );
                assert!(
                    marker("semver").exists(),
                    "crates live run skipped the check"
                );
            },
        );
    }

    #[test]
    fn archive_launcher_stages_locally() {
        if env_test_in_child("tests::archive_launcher_stages_locally") {
            return;
        }
        let scratch = scratch_dir();
        let runfiles = scratch.path().join("runfiles");
        fs::create_dir_all(&runfiles).expect("runfiles");
        let app = runfiles.join("app_name.txt");
        fs::write(&app, b"demo_app\n").expect("write app");
        let tarball = runfiles.join("release_demo.tar.gz");
        let tarball_bytes = archive_bytes(b"payload", "release_demo.tar.gz", false).expect("tar");
        fs::write(&tarball, &tarball_bytes).expect("write tarball");
        let digest = dx_digest::sha256_file_hex(&tarball).expect("digest");
        let checksum = runfiles.join("release_demo.tar.gz.sha256");
        fs::write(&checksum, format!("{digest}  release_demo.tar.gz\n")).expect("write sum");

        with_env(
            &[
                ("RUNFILES_DIR", Some(runfiles.to_string_lossy().as_ref())),
                ("RUNFILES_MANIFEST_FILE", None),
                ("DX_BUILD_MODE", Some("dx_build_dev")),
                ("BUILD_WORKSPACE_DIRECTORY", None),
            ],
            || {
                let outdir = tempfile_stage_dir("dx-deploy-archive-").expect("outdir");
                let argv = vec!["prog".to_owned(), outdir.to_string_lossy().into_owned()];
                assert_eq!(
                    archive_main(
                        "app_name.txt",
                        "release_demo.tar.gz",
                        "release_demo.tar.gz.sha256",
                        &argv
                    ),
                    0i32
                );
                assert!(outdir.join("release_demo.tar.gz").is_file());
                fs::remove_dir_all(&outdir).expect("cleanup");
            },
        );
    }

    fn stage_runfiles_inputs(root: &Path) {
        fs::create_dir_all(root).expect("runfiles");
        let maven_pom = central_pom("com.example", "maven_demo", "1.0.0");
        let wheel =
            zip_archive(&[("pypi_demo-0.0.0.dist-info/RECORD", &b""[..], 0o644)]).expect("wheel");
        for (name, body) in [
            ("pypi_demo-0.0.0-py3-none-any.whl", (&*wheel)),
            ("pypi_demo-0.0.0.tar.gz", &b"sdist"[..]),
            ("maven_demo-0.0.0.jar", &b"jar"[..]),
            ("maven_demo-0.0.0.pom", maven_pom.as_bytes()),
            ("release_demo.tar.gz", &b"package"[..]),
            ("octopus_demo.1.0.0.tar.gz", &b"package"[..]),
            (
                Ecosystem::Cargo.manifest_name(),
                &b"[package]\nname = \"crates_demo\"\nversion = \"1.0.0\"\n"[..],
            ),
            (
                "lib.rs",
                &b"pub fn hello() -> &'static str { \"hello\" }\n"[..],
            ),
        ] {
            fs::write(root.join(name), body).expect("write runfile input");
        }
        let layer = root.join("oci_demo_layer.tar");
        fs::write(&layer, oci_test_layer(true)).expect("write oci layer");
        drop(
            archive_image(
                &[layer.as_path()],
                "linux/amd64",
                &["/app/hello"],
                &root.join("oci_demo.tar"),
            )
            .expect("write oci image"),
        );
        write_nupkg(
            &root.join("nuget_demo.0.0.0.nupkg"),
            &[("nuget_demo.nuspec", &nuspec("nuget_demo", "1.0.0"))],
        );
    }

    #[test]
    fn launchers_stage_locally_without_publishing() {
        if env_test_in_child("tests::launchers_stage_locally_without_publishing") {
            return;
        }
        let scratch = scratch_dir();
        let runfiles = scratch.path().join("runfiles");
        stage_runfiles_inputs(&runfiles);
        let outdir = tempfile_stage_dir("dx-deploy-stage-").expect("outdir");
        let argv = vec!["prog".to_owned(), outdir.to_string_lossy().into_owned()];
        with_env(
            &[
                ("RUNFILES_DIR", Some(runfiles.to_string_lossy().as_ref())),
                ("RUNFILES_MANIFEST_FILE", None),
                ("DX_BUILD_MODE", Some("dx_build_dev")),
                ("BUILD_WORKSPACE_DIRECTORY", None),
                ("DX_DEPLOY_LIVE", None),
            ],
            || {
                assert_eq!(
                    pypi_main(
                        "pypi_demo-0.0.0-py3-none-any.whl",
                        "pypi_demo-0.0.0.tar.gz",
                        "pypi_demo",
                        "https://pypi.invalid",
                        &argv
                    ),
                    0i32
                );
                assert_eq!(
                    nuget_main(
                        "nuget_demo.0.0.0.nupkg",
                        "nuget_demo",
                        "",
                        "1.0.0",
                        "https://nuget.invalid",
                        &argv
                    ),
                    0i32
                );
                assert_eq!(
                    crates_main(
                        &[
                            Ecosystem::Cargo.manifest_name().to_owned(),
                            "lib.rs".to_owned()
                        ],
                        "crates_demo",
                        "1.0.0",
                        &argv
                    ),
                    0i32
                );
                assert_eq!(
                    github_main(
                        &["release_demo.tar.gz".to_owned()],
                        "github_demo",
                        "v1.0.0",
                        &argv
                    ),
                    0i32
                );
                assert_eq!(
                    maven_main(
                        &MavenLaunch {
                            jar_rloc: "maven_demo-0.0.0.jar",
                            pom_rloc: "maven_demo-0.0.0.pom",
                            sources_rloc: "",
                            javadoc_rloc: "",
                            group: "com.example",
                            artifact: "maven_demo",
                            version: "1.0.0",
                            api_compat: "off",
                            api_baseline: "registry",
                            ..Default::default()
                        },
                        &argv
                    ),
                    0i32
                );
                assert_eq!(
                    oci_main(
                        "oci_demo.tar",
                        "registry.invalid",
                        "demo/app",
                        "1.0.0",
                        "linux/amd64",
                        &OciChecks::default(),
                        &argv
                    ),
                    0i32
                );
                let spec = OctopusLaunch {
                    package_rloc: "octopus_demo.1.0.0.tar.gz",
                    package: "octopus_demo",
                    deploy_name: "octopus_demo",
                    project: "octopus_demo",
                    channel: "Default",
                    version: "1.0.0",
                    deploy_to: &["Production".to_owned(), "Staging".to_owned()],
                    space_default: "Spaces",
                    url_default: "https://octopus.example.invalid",
                };
                assert_eq!(octopus_main(&spec, &argv), 0i32);
            },
        );
        assert!(outdir.join("pypi_demo-wheelhouse").is_dir());
        assert!(outdir.join("maven_demo-repo").is_dir());
        assert!(outdir.join("github_demo-release").is_dir());
        assert!(outdir.join("crates_demo-vendor").is_dir());
        assert!(outdir.join("nuget_demo-feed").is_dir());
        assert!(outdir.join("octopus_demo-drop").is_dir());
        assert!(outdir.join("app-oci-layout").is_dir());
        fs::remove_dir_all(&outdir).expect("cleanup");
    }

    #[test]
    fn launcher_relative_outdir_resolves_against_invocation_dir() {
        if env_test_in_child("tests::launcher_relative_outdir_resolves_against_invocation_dir") {
            return;
        }
        let scratch = scratch_dir();
        let runfiles = scratch.path().join("runfiles");
        stage_runfiles_inputs(&runfiles);
        let cwd = scratch.path().join("cwd");
        let invocation = scratch.path().join("inv");
        fs::create_dir_all(&cwd).expect("cwd");
        fs::create_dir_all(&invocation).expect("inv");
        env::set_current_dir(&cwd).expect("chdir");
        let argv = vec!["prog".to_owned(), "dist".to_owned()];
        with_env(
            &[
                ("RUNFILES_DIR", Some(runfiles.to_string_lossy().as_ref())),
                ("RUNFILES_MANIFEST_FILE", None),
                (
                    "BUILD_WORKING_DIRECTORY",
                    Some(invocation.to_string_lossy().as_ref()),
                ),
                ("DX_DEPLOY_LIVE", None),
            ],
            || {
                assert_eq!(
                    github_main(&["release_demo.tar.gz".to_owned()], "demo", "v1.0.0", &argv),
                    0i32
                );
            },
        );
        assert!(invocation.join("dist").join("demo-release").is_dir());
        assert!(!cwd.join("dist").exists());
        #[cfg(unix)]
        {
            let workspace = scratch.path().join("ws");
            fs::create_dir_all(&workspace).expect("ws");
            let log = scratch.path().join("gh.log");
            let env_log = scratch.path().join("gh.env");
            dx_testing::executable_script(
                &runfiles.join("gh"),
                &format!(
                    "#!/bin/sh\npwd -P > '{}'\nprintf '%s\\n' \"$@\" >> '{}'\nenv > '{}'\n",
                    log.display(),
                    log.display(),
                    env_log.display()
                ),
            );
            env::set_current_dir(scratch.path()).expect("chdir");
            with_env(
                &[
                    ("RUNFILES_DIR", Some("runfiles")),
                    ("RUNFILES_MANIFEST_FILE", None),
                    (
                        "BUILD_WORKING_DIRECTORY",
                        Some(invocation.to_string_lossy().as_ref()),
                    ),
                    (
                        "BUILD_WORKSPACE_DIRECTORY",
                        Some(workspace.to_string_lossy().as_ref()),
                    ),
                    ("GH_REPO", None),
                    ("DX_DEPLOY_LIVE", Some("1")),
                    ("GITHUB_PUBLISH_APPROVED", Some("1")),
                    ("GH_TOKEN", Some("gh-sekret")),
                    ("DX_LEAK_PROBE", Some("1")),
                ],
                || {
                    assert_eq!(
                        github_main_checked(
                            &["release_demo.tar.gz".to_owned()],
                            "demo",
                            "v1.0.0",
                            &ReleaseBody {
                                notes: &Notes::None,
                                attestations: &[],
                                gh_rloc: "gh",
                            },
                            &GoApi {
                                mode: "off",
                                baseline: "registry",
                                apidiff_rloc: "",
                                go_rloc: "",
                                modules: &[],
                            },
                            &Signing {
                                mode: "off",
                                cosign_rloc: "",
                                cosign_version: "",
                                cosign_sha256: "",
                            },
                            &argv,
                        ),
                        0i32
                    );
                },
            );
            let logged = fs::read_to_string(&log).expect("gh log");
            let lines: Vec<&str> = logged.lines().collect();
            let workspace_real = fs::canonicalize(&workspace).expect("canonical ws");
            assert_eq!(lines[0], workspace_real.to_string_lossy(), "{logged}");
            assert_eq!(&lines[1..4], ["release", "create", "v1.0.0"], "{logged}");
            let asset = lines[4..]
                .iter()
                .find(|arg| arg.ends_with("release_demo.tar.gz"))
                .map_or_else(|| panic!("no asset argument: {logged}"), Path::new);
            assert!(asset.is_absolute(), "{logged}");
            assert_eq!(
                fs::canonicalize(asset).expect("canonical asset"),
                fs::canonicalize(runfiles.join("release_demo.tar.gz")).expect("canonical"),
                "{logged}"
            );
            assert!(lines.contains(&"--draft"), "{logged}");
            assert!(lines.contains(&"--verify-tag"), "{logged}");
            let env = fs::read_to_string(&env_log).expect("gh env");
            assert!(env.lines().any(|line| line == "GH_TOKEN=gh-sekret"));
            assert!(!env.contains("DX_LEAK_PROBE"), "{env}");
            assert!(!logged.contains("gh-sekret"), "{logged}");
        }
    }

    #[test]
    fn build_helpers_reject_unusable_inputs() {
        let scratch = scratch_dir();
        let outdir = scratch.path().join("out");
        fs::create_dir_all(&outdir).expect("outdir");
        let image = scratch.path().join("oci_demo.bin");
        fs::write(&image, b"image").expect("write image");
        let error = oci_build_layout(
            &image,
            &outdir,
            "registry.invalid",
            "demo/app",
            "1.0.0",
            "linux/amd64",
        )
        .expect_err("non-tar image");
        assert_eq!(error.kind(), io::ErrorKind::InvalidInput);

        let package = scratch.path().join("release_demo.zip");
        fs::write(&package, b"package").expect("write package");
        let error_next = octopus_build_drop(
            &package,
            &outdir,
            &OctopusDrop {
                deploy_name: "octopus_demo",
                project: "octopus_demo",
                channel: "Default",
                version: "1.0.0",
                deploy_to: &[],
                space: "",
                server: "https://octopus.example.invalid",
            },
        )
        .expect_err("non-tar.gz package");
        assert_eq!(error_next.kind(), io::ErrorKind::InvalidInput);
    }
}
