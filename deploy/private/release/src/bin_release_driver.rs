#![deny(clippy::indexing_slicing, clippy::string_slice)]

extern crate alloc;

use alloc::collections::BTreeMap;
use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;

use dx_deploy_tools::Env;
use dx_release_tools::candidate::{self, Candidate, CandidateError, GitError};
use dx_release_tools::ledger::{LedgerError, ReleaseBackend, sync_assets};
use dx_release_tools::{GitState, OpRecord, OpState, ReleaseError, ledger_exit, render_ledger};

const DRY_RUN_TAG: &str = "v0.0.0-dryrun";
const DEFAULT_REPO: &str = "devhusdk/rules_dx";

const GH_TIMEOUT: core::time::Duration = core::time::Duration::from_secs(300);

struct GhBackend {
    program: String,
    repo: String,
    token: Option<String>,
}

impl GhBackend {
    fn call(&self, args: &[&str]) -> Result<String, LedgerError> {
        let mut command = Command::new(&self.program);
        let _unused = command.args(args);
        let output = dx_process_core::capture::run_captured(&mut command, GH_TIMEOUT)
            .map_err(LedgerError::GhRun)?;
        if output.success() {
            return Ok(output.stdout_text());
        }
        Err(LedgerError::GhFailed {
            stderr: scrub(&output.stderr_text(), self.token.as_deref()),
        })
    }
}

impl ReleaseBackend for GhBackend {
    fn upload(&self, tag: &str, path: &str) -> Result<String, LedgerError> {
        self.call(&["release", "upload", tag, path, "--repo", &self.repo])
    }

    fn view(&self, tag: &str) -> Result<String, LedgerError> {
        let filter = format!(".[] | select(.tag_name == \"{tag}\")");
        let url = format!("repos/{}/releases?per_page=100", self.repo);
        let found = self.call(&["api", "--paginate", &url, "--jq", &filter])?;
        if found.trim().is_empty() {
            return Err(LedgerError::GhFailed {
                stderr: format!("no release for {tag}; create the draft first"),
            });
        }
        Ok(found)
    }
}

type StagedAssets = (Vec<(String, String)>, BTreeMap<String, String>);

#[derive(Debug, thiserror::Error)]
enum StageError {
    #[error(
        "release: assets {first} and {second} both upload as {name}; give each release asset its own file name"
    )]
    DuplicateName {
        name: String,
        first: String,
        second: String,
    },
    #[error("release: cannot hash {asset}: {source}")]
    Hash { asset: String, source: io::Error },
    #[error("release: asset path {asset} names no file to upload")]
    InvalidPath { asset: String },
}

fn release_repo(env: &Env) -> &str {
    ["GH_REPO", "GITHUB_REPOSITORY"]
        .into_iter()
        .filter_map(|name| env.var(name))
        .find(|repo| !repo.is_empty())
        .unwrap_or(DEFAULT_REPO)
}

fn release_remote(repo: &str) -> String {
    format!("https://github.com/{repo}.git")
}

fn resolve_assets(argv: &[String]) -> &[String] {
    argv.get(3..).unwrap_or(&[])
}

fn scrub(text: &str, secret: Option<&str>) -> String {
    match secret {
        Some(secret) if !secret.is_empty() => text.replace(secret, "***"),
        _ => text.to_owned(),
    }
}

fn stage_assets(assets: &[String]) -> Result<StagedAssets, StageError> {
    let mut named = Vec::new();
    let mut paths = BTreeMap::new();
    for asset in assets {
        let name = Path::new(asset)
            .file_name()
            .and_then(|name| name.to_str())
            .ok_or_else(|| StageError::InvalidPath {
                asset: asset.clone(),
            })?
            .to_owned();
        if let Some(first) = paths.insert(name.clone(), asset.clone()) {
            return Err(StageError::DuplicateName {
                name,
                first,
                second: asset.clone(),
            });
        }
        named.push((name, asset));
    }
    let mut staged = Vec::new();
    for (name, asset) in named {
        let sha =
            dx_digest::sha256_file_hex(Path::new(asset)).map_err(|source| StageError::Hash {
                asset: asset.clone(),
                source,
            })?;
        staged.push((name, sha));
    }
    Ok((staged, paths))
}

fn asset_records(
    backend: &dyn ReleaseBackend,
    tag: &str,
    assets: &[String],
    approved: bool,
) -> Vec<OpRecord> {
    let mut records = match stage_assets(assets) {
        Ok((staged, paths)) => sync_assets(backend, tag, &staged, &paths, approved),
        Err(err) => vec![OpRecord::new(
            "asset-stage",
            tag,
            OpState::Failed,
            &err.to_string(),
        )],
    };
    records.push(OpRecord::new(
        "publish",
        tag,
        OpState::NotAuthorized,
        "the owner publishes the draft release by hand",
    ));
    records
}

#[cfg(test)]
fn ledger_with(
    backend: &dyn ReleaseBackend,
    tag: &str,
    assets: &[String],
    approved: bool,
) -> (String, i32) {
    let records = asset_records(backend, tag, assets, approved);
    (render_ledger(&records), ledger_exit(&records))
}

fn resolve_tag(argv: &[String]) -> &str {
    argv.get(1).map_or(DRY_RUN_TAG, String::as_str)
}

fn resolve_commit(argv: &[String]) -> Option<&str> {
    argv.get(2).map(String::as_str)
}

fn approve_of(value: Option<String>) -> String {
    value.unwrap_or_else(|| "0".to_owned())
}

fn dry_of(value: Option<&str>) -> bool {
    value.unwrap_or("1") != "0"
}

fn workspace_dir_of(value: Option<OsString>) -> Option<PathBuf> {
    value
        .map(PathBuf::from)
        .filter(|path| !path.as_os_str().is_empty() && path.is_absolute())
}

fn live_with(
    tag: &str,
    commit: Option<&str>,
    approve: &str,
    git_state: impl FnOnce() -> Result<GitState, CandidateError>,
    (remote, ls_remote): (
        &str,
        impl FnOnce(&str, &Candidate) -> Result<String, GitError>,
    ),
    backend: &dyn ReleaseBackend,
    assets: &[String],
) -> Result<(String, i32), ReleaseError> {
    let mut records = dx_release_tools::release_live_records(tag, commit, approve, git_state)?;
    if ledger_exit(&records) == 0i32 {
        let candidate = dx_release_tools::release_candidate(tag, commit)?;
        let output = ls_remote(remote, &candidate);
        records.push(dx_release_tools::release_remote_record(
            &candidate, remote, output,
        ));
    }
    if ledger_exit(&records) == 0i32 && !assets.is_empty() {
        records.extend(asset_records(backend, tag, assets, approve == "1"));
    }
    Ok((render_ledger(&records), ledger_exit(&records)))
}

fn run(argv: &[String], env: &Env) -> i32 {
    let tag = resolve_tag(argv);
    let approve = approve_of(env.var("RELEASE_APPROVE").map(str::to_owned));
    if !dry_of(env.var("RELEASE_DRY_RUN")) {
        // LCOV_EXCL_START - reason: publishes with the caller's GitHub token, so no test may run it, issue: 1055
        return publish(argv, env, tag, &approve);
        // LCOV_EXCL_STOP - reason: end publishes with the caller's GitHub token, issue: 1055
    }
    print!(
        "{}",
        dx_release_tools::render_release_dry_run(tag, &approve)
    );
    0
}

// LCOV_EXCL_START - reason: publishes with the caller's GitHub token, so no test may run it, issue: 1055
fn publish(argv: &[String], env: &Env, tag: &str, approve: &str) -> i32 {
    let commit = resolve_commit(argv);
    let dir = workspace_dir_of(env.var_os("BUILD_WORKSPACE_DIRECTORY").map(OsString::from));
    let dir = dir.as_deref();
    let backend = GhBackend {
        program: "gh".to_owned(),
        token: dx_process::github_token(),
        repo: release_repo(env).to_owned(),
    };
    let remote = release_remote(&backend.repo);
    let result = live_with(
        tag,
        commit,
        approve,
        || candidate::read_git_state(dir, tag),
        (&remote, |asked: &str, candidate: &Candidate| {
            candidate::ls_remote_output(dir, asked, candidate)
        }),
        &backend,
        resolve_assets(argv),
    );
    match result {
        Ok((text, code)) => {
            print!("{text}");
            code
        }
        Err(diagnostic) => dx_release_tools::bin_error(diagnostic),
    }
}
// LCOV_EXCL_STOP - reason: end publishes with the caller's GitHub token, issue: 1055

fn main() {
    std::process::exit(run(&std::env::args().collect::<Vec<_>>(), &Env::process()));
}

#[cfg(test)]
mod tests {
    use super::*;
    use dx_release_tools::{RELEASE_REMOTE, TagError};

    const SHA: &str = "a948904f2f0f479b8f8197694b30184b0d2ed1c1";

    const OTHER: &str = "b948904f2f0f479b8f8197694b30184b0d2ed1c1";
    #[test]
    fn the_release_repo_defaults_and_follows_the_fork() {
        let cases: [(&[(&str, &str)], &str); 4] = [
            (&[], DEFAULT_REPO),
            (&[("GH_REPO", ""), ("GITHUB_REPOSITORY", "")], DEFAULT_REPO),
            (
                &[("GH_REPO", ""), ("GITHUB_REPOSITORY", "me/fork")],
                "me/fork",
            ),
            (
                &[("GH_REPO", "me/fork"), ("GITHUB_REPOSITORY", "org/other")],
                "me/fork",
            ),
        ];
        for (vars, want) in cases {
            let env: Env = vars.iter().copied().collect();
            assert_eq!(release_repo(&env), want, "{vars:?}");
        }
        assert_eq!(release_remote(DEFAULT_REPO), RELEASE_REMOTE);
    }

    #[test]
    fn missing_tag_arg_falls_back_to_the_dry_run_placeholder() {
        assert_eq!(resolve_tag(&[]), DRY_RUN_TAG);
        assert_eq!(resolve_tag(&["release_driver".to_owned()]), DRY_RUN_TAG);
        assert_eq!(resolve_commit(&["release_driver".to_owned()]), None);
    }

    #[test]
    fn explicit_tag_and_commit_args_reach_release_dispatch() {
        let argv = [
            "release_driver".to_owned(),
            "v1.2.3".to_owned(),
            SHA.to_owned(),
        ];
        assert_eq!(resolve_tag(&argv), "v1.2.3");
        assert_eq!(resolve_commit(&argv), Some(SHA));
    }

    #[test]
    fn approval_defaults_to_unapproved() {
        assert_eq!(approve_of(None), "0");
        assert_eq!(approve_of(Some("1".to_owned())), "1");
    }

    #[test]
    fn dry_run_defaults_to_dry() {
        assert!(dry_of(None));
        assert!(dry_of(Some("1")));
        assert!(!dry_of(Some("0")));
    }

    fn git_read_forbidden() -> ! {
        panic!("git state read before the dry-run, approval, or placeholder gate")
    }

    fn git_unread() -> Result<GitState, CandidateError> {
        git_read_forbidden()
    }

    #[test]
    #[should_panic(expected = "git state read")]
    fn live_dispatch_reads_git_after_the_gates() {
        drop(live("v1.2.3", Some(SHA), "1", git_unread));
    }

    fn git_ok(tree_dirty: bool, head: &str, tag: Option<&str>) -> Result<GitState, CandidateError> {
        Ok(GitState {
            tree_dirty,
            head: head.to_owned(),
            tag_commit: tag.map(str::to_owned),
        })
    }

    #[test]
    fn a_dry_run_publishes_nothing_and_exits_zero() {
        let argv = ["release_driver".to_owned(), "v0.0.0-dryrun".to_owned()];
        assert_eq!(run(&argv, &Env::default()), 0i32);
        assert_eq!(run(&argv, &Env::from([("RELEASE_DRY_RUN", "1")])), 0i32);
    }

    fn unused_backend() -> GhBackend {
        GhBackend {
            program: "/nonexistent/gh".to_owned(),
            token: None,
            repo: DEFAULT_REPO.to_owned(),
        }
    }

    fn live(
        tag: &str,
        commit: Option<&str>,
        approve: &str,
        git: impl FnOnce() -> Result<GitState, CandidateError>,
    ) -> Result<(String, i32), ReleaseError> {
        live_with(
            tag,
            commit,
            approve,
            git,
            (RELEASE_REMOTE, |_: &str, _: &Candidate| {
                Ok(format!("{SHA}\trefs/tags/v1.2.3\n"))
            }),
            &unused_backend(),
            &[],
        )
    }

    fn states(text: &str) -> Vec<(String, String)> {
        let value: serde_json::Value = serde_json::from_str(text).expect("ledger json");
        assert_eq!(value["schema"], "release-ledger/v1");
        value["records"]
            .as_array()
            .expect("records")
            .iter()
            .map(|item| {
                (
                    item["operation"].as_str().unwrap().to_owned(),
                    item["state"].as_str().unwrap().to_owned(),
                )
            })
            .collect()
    }

    #[test]
    fn live_dispatch_input_gates_are_errors() {
        let error = live("v1.2.3", Some(SHA), "0", git_unread).expect_err("approve");
        assert!(matches!(error, ReleaseError::Tag(TagError::NotApproved)));
        assert!(error.to_string().contains("RELEASE_APPROVE=1"), "{error}");
        let placeholder_error =
            live("v0.0.0-dryrun", Some(SHA), "1", git_unread).expect_err("placeholder");
        assert!(matches!(
            placeholder_error,
            ReleaseError::Tag(TagError::PlaceholderTag)
        ));
        let commit_error = live("v1.2.3", None, "1", git_unread).expect_err("no commit");
        assert!(matches!(
            commit_error,
            ReleaseError::Tag(TagError::NoCommit { .. })
        ));
        assert!(
            commit_error
                .to_string()
                .starts_with("release: live release of v1.2.3"),
            "{commit_error}"
        );
    }

    #[test]
    fn live_dispatch_tag_failures_are_failed_records() {
        let cases = [
            git_ok(true, SHA, Some(SHA)),
            git_ok(false, OTHER, Some(SHA)),
            git_ok(false, SHA, None),
            git_ok(false, SHA, Some(OTHER)),
            Err(CandidateError::BadHead {
                head: "x".to_owned(),
            }),
        ];
        for case in cases {
            let (text, code) = live("v1.2.3", Some(SHA), "1", || case).expect("ledger");
            assert_eq!(code, 1i32);
            assert_eq!(states(&text), [("tag-local".into(), "failed".into())]);
        }
    }

    #[test]
    fn live_dispatch_with_pushed_tag_validates_both_checks() {
        let (text, code) =
            live("v1.2.3", Some(SHA), "1", || git_ok(false, SHA, Some(SHA))).expect("ledger");
        assert_eq!(code, 0i32);
        assert_eq!(
            states(&text),
            [
                ("tag-local".into(), "validated".into()),
                ("tag-remote".into(), "validated".into())
            ]
        );
    }

    #[test]
    fn live_dispatch_remote_mismatch_and_error_fail() {
        let remote = release_remote("me/fork");
        for output in [
            Ok(format!("{OTHER}\trefs/tags/v1.2.3\n")),
            Ok(String::new()),
            Err(GitError::Exit {
                command: "git ls-remote".to_owned(),
                detail: "fatal: offline".to_owned(),
            }),
        ] {
            let (text, code) = live_with(
                "v1.2.3",
                Some(SHA),
                "1",
                || git_ok(false, SHA, Some(SHA)),
                (&remote, |asked: &str, _: &Candidate| {
                    assert_eq!(asked, "https://github.com/me/fork.git");
                    output
                }),
                &unused_backend(),
                &[],
            )
            .expect("ledger");
            assert_eq!(code, 1i32);
            assert_eq!(states(&text)[1], ("tag-remote".into(), "failed".into()));
            assert!(text.contains(&remote), "{text}");
        }
    }

    #[test]
    fn failed_tag_check_uploads_nothing() {
        let scratch = dx_test_scratch::tempdir("rd-noup");
        let dir = scratch.path();
        let program = fake_gh(&dir.join("bin"), "", "", 0);
        let asset = dir.join("a.bin");
        std::fs::write(&asset, b"x").expect("asset");
        let backend = GhBackend {
            program: program.clone(),
            token: None,
            repo: DEFAULT_REPO.to_owned(),
        };
        let (text, code) = live_with(
            "v1.2.3",
            Some(SHA),
            "1",
            || git_ok(true, SHA, Some(SHA)),
            (RELEASE_REMOTE, |_: &str, _: &Candidate| Ok(String::new())),
            &backend,
            &[asset.to_string_lossy().into_owned()],
        )
        .expect("ledger");
        assert_eq!(code, 1i32);
        assert_eq!(states(&text), [("tag-local".into(), "failed".into())]);
        assert!(!fake_gh_args(&program).exists());
    }

    #[test]
    fn workspace_dir_must_be_absolute() {
        assert_eq!(workspace_dir_of(None), None);
        assert_eq!(workspace_dir_of(Some(OsString::new())), None);
        assert_eq!(workspace_dir_of(Some(OsString::from("repo"))), None);
        let scratch = dx_test_scratch::tempdir("dx-release-");
        let absolute = scratch.path().to_path_buf();
        assert_eq!(
            workspace_dir_of(Some(absolute.clone().into_os_string())),
            Some(absolute)
        );
    }

    #[test]
    fn assets_are_the_args_after_the_commit() {
        let argv: Vec<String> = ["d", "v1", SHA, "/o/a", "/o/b"].map(String::from).to_vec();
        assert_eq!(resolve_assets(&argv), ["/o/a", "/o/b"]);
        assert_eq!(resolve_assets(&argv[..3]), Vec::<String>::new());
        assert_eq!(resolve_assets(&argv[..1]), Vec::<String>::new());
    }

    fn fake_gh(dir: &Path, stdout: &str, stderr: &str, exit: i32) -> String {
        dx_testing::sidecar_tool(dir, stdout, stderr, exit)
            .to_string_lossy()
            .into_owned()
    }

    fn fake_gh_args(program: &str) -> PathBuf {
        Path::new(program).with_extension("args")
    }

    #[test]
    fn gh_failure_output_never_leaks_the_token() {
        let scratch = dx_test_scratch::tempdir("rd-leak");
        let dir = scratch.path();
        let asset = dir.join("a.bin");
        std::fs::write(&asset, b"x").expect("asset");
        let backend = GhBackend {
            program: fake_gh(&dir.join("bin"), "", "token s3cret-token\n", 1),
            token: Some("s3cret-token".to_owned()),
            repo: DEFAULT_REPO.to_owned(),
        };
        let (text, code) = ledger_with(
            &backend,
            "v1.2.3",
            &[asset.to_string_lossy().into_owned()],
            true,
        );
        assert_eq!(code, 1i32);
        assert!(!text.contains("s3cret-token"));
        assert!(text.contains("***"));
    }

    #[test]
    fn matching_draft_release_validates_and_publish_stays_unauthorized() {
        let scratch = dx_test_scratch::tempdir("rd-ok");
        let dir = scratch.path();
        let asset = dir.join("a.bin");
        std::fs::write(&asset, b"x").expect("asset");
        let sha = dx_digest::sha256_file_hex(&asset).expect("sha");
        let json = format!(
            "{{\"draft\":true,\"assets\":[{{\"name\":\"a.bin\",\"digest\":\"sha256:{sha}\"}}]}}"
        );
        let backend = GhBackend {
            program: fake_gh(&dir.join("bin"), &format!("{json}\n"), "", 0),
            token: None,
            repo: DEFAULT_REPO.to_owned(),
        };
        let (text, code) = ledger_with(
            &backend,
            "v1.2.3",
            &[asset.to_string_lossy().into_owned()],
            true,
        );
        assert_eq!(code, 0i32);
        assert!(text.contains("\"state\": \"validated\""));
        assert!(text.contains("\"operation\": \"publish\""));
    }

    #[cfg(unix)]
    #[test]
    fn an_upload_goes_to_the_checked_repository_and_is_checked_again() {
        let scratch = dx_test_scratch::tempdir("rd-upload");
        let dir = scratch.path();
        let asset = dx_testing::path_text(&dx_testing::write_at(dir, "a.bin", "x"));
        let sha = dx_digest::sha256_file_hex(Path::new(&asset)).expect("sha");
        for (name, listed, state, exit) in [
            ("intact", sha.as_str(), "validated", 0),
            ("damaged", "00", "failed", 1),
        ] {
            let gh = dir.join(name);
            dx_testing::executable_script(
                &gh,
                &format!(
                    r#"#!/bin/sh
printf '%s\n' "$*" >> "$0.calls"
[ "$1" = release ] && exec touch "$0.uploaded"
[ -e "$0.uploaded" ] || exec echo '{{"draft":true,"assets":[]}}'
echo '{{"draft":true,"assets":[{{"name":"a.bin","digest":"sha256:{listed}"}}]}}'
"#
                ),
            );
            let backend = GhBackend {
                program: dx_testing::path_text(&gh),
                token: None,
                repo: "me/fork".to_owned(),
            };
            let (text, code) = ledger_with(&backend, "v1.2.3", core::slice::from_ref(&asset), true);
            assert_eq!(code, exit, "{name}: {text}");
            assert_eq!(
                states(&text),
                [
                    ("asset-upload".to_owned(), state.to_owned()),
                    ("publish".to_owned(), "not-authorized".to_owned()),
                ],
                "{name}"
            );
            let calls = std::fs::read_to_string(gh.with_extension("calls")).expect("calls");
            let view = "api --paginate repos/me/fork/releases?per_page=100 \
                        --jq .[] | select(.tag_name == \"v1.2.3\")";
            let upload = format!("release upload v1.2.3 {asset} --repo me/fork");
            assert_eq!(calls.lines().collect::<Vec<_>>(), [view, &upload, view]);
        }
    }

    #[test]
    fn view_lists_releases_and_filters_by_tag() {
        let scratch = dx_test_scratch::tempdir("rd-view");
        let dir = scratch.path();
        let program = fake_gh(&dir.join("bin"), "{\"draft\":true}\n", "", 0);
        let args = fake_gh_args(&program);
        let backend = GhBackend {
            program,
            token: None,
            repo: DEFAULT_REPO.to_owned(),
        };
        assert_eq!(
            backend.view("v1.2.3").expect("view").trim(),
            "{\"draft\":true}"
        );
        let seen = std::fs::read_to_string(&args).expect("args");
        let seen: Vec<&str> = seen.lines().collect();
        assert_eq!(seen.first(), Some(&"api"));
        assert!(seen.contains(&"--paginate"), "{seen:?}");
        assert!(
            seen.iter()
                .any(|arg| arg.starts_with("repos/devhusdk/rules_dx/releases")),
            "{seen:?}"
        );
        assert!(seen.iter().any(|arg| arg.contains("v1.2.3")), "{seen:?}");
    }

    #[test]
    fn view_without_a_matching_release_fails_naming_the_tag() {
        let scratch = dx_test_scratch::tempdir("rd-none");
        let dir = scratch.path();
        let asset = dir.join("a.bin");
        std::fs::write(&asset, b"x").expect("asset");
        let backend = GhBackend {
            program: fake_gh(&dir.join("bin"), "", "", 0),
            token: None,
            repo: DEFAULT_REPO.to_owned(),
        };
        let error = backend.view("v1.2.3").unwrap_err();
        assert_eq!(
            error.to_string(),
            "no release for v1.2.3; create the draft first"
        );
        let (text, code) = ledger_with(
            &backend,
            "v1.2.3",
            &[asset.to_string_lossy().into_owned()],
            true,
        );
        assert_eq!(code, 1i32);
        assert!(text.contains("no release for v1.2.3"), "{text}");
    }

    #[test]
    fn missing_asset_file_fails() {
        let (text, code) = ledger_with(
            &GhBackend {
                program: "gh".to_owned(),
                token: None,
                repo: DEFAULT_REPO.to_owned(),
            },
            "v1",
            &["/nonexistent/a.bin".to_owned()],
            true,
        );
        assert_eq!(code, 1i32);
        assert!(text.contains("asset-stage"));
        assert!(text.contains("release: cannot hash"), "{text}");
    }

    #[test]
    fn stage_errors_keep_their_text() {
        let error = stage_assets(&["..".to_owned()]).unwrap_err();
        assert!(matches!(error, StageError::InvalidPath { .. }));
        assert_eq!(
            error.to_string(),
            "release: asset path .. names no file to upload"
        );
        let hash_error = stage_assets(&["/nonexistent/a.bin".to_owned()]).unwrap_err();
        assert!(matches!(hash_error, StageError::Hash { .. }));
        assert!(
            hash_error
                .to_string()
                .starts_with("release: cannot hash /nonexistent/a.bin: "),
            "{hash_error}"
        );
    }

    #[test]
    fn two_assets_with_one_file_name_are_refused_before_hashing() {
        let error = stage_assets(&[
            "/nonexistent/linux/dx.tar.gz".to_owned(),
            "/nonexistent/macos/dx.tar.gz".to_owned(),
        ])
        .unwrap_err();
        assert!(matches!(error, StageError::DuplicateName { .. }));
        assert_eq!(
            error.to_string(),
            "release: assets /nonexistent/linux/dx.tar.gz and /nonexistent/macos/dx.tar.gz both upload as dx.tar.gz; give each release asset its own file name"
        );
    }
}
