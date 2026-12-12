use super::{ACCOUNT, SITE, TOKEN, env, launch, site};
use crate::cloudflare::PagesFile;
use crate::cloudflare::deploy::{
    StagedPages, pages_deploy_run, pages_deploy_staged, pages_deploy_with,
};
use crate::test_support::stub_tool;
use std::fs;
use std::io::{self, Error};
use std::path::{Path, PathBuf};

fn run_capture(
    branch: &str,
    files: &[(&str, &str)],
    mode: &str,
    token: &str,
) -> (i32, String, String, String) {
    let tools = dx_test_scratch::tempdir("dx-deploy-");
    let record = tools.path().join("record.txt");
    let wrangler = stub_tool(tools.path(), mode);
    let site = site(files);
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let run_env = env(token);
    let code = pages_deploy_run(
        &launch(branch),
        site.path(),
        &wrangler,
        &run_env,
        &mut out,
        &mut err,
    );
    (
        code,
        String::from_utf8_lossy(&out).into_owned(),
        String::from_utf8_lossy(&err).into_owned(),
        fs::read_to_string(&record).unwrap_or_default(),
    )
}

#[test]
fn preview_deploy_passes_pinned_argv_and_reports_identity() {
    let (code, out, err, record) = run_capture("feature/x", &SITE, "pages-preview", TOKEN);
    assert_eq!(code, 0i32, "{err}");
    let argv = record.lines().next().expect("argv line");
    let words: Vec<&str> = argv.split_whitespace().collect();
    let value = |flag: &str| {
        words
            .iter()
            .position(|word| *word == flag)
            .map(|at| words[at + 1])
    };
    assert_eq!(value("--project-name"), Some("my-site"), "{argv}");
    assert_eq!(value("--branch"), Some("feature/x"), "{argv}");
    assert!(words.contains(&"deploy"), "{argv}");
    assert!(record.contains(&format!("account: {ACCOUNT}")));
    assert!(record.contains("ci: 1"));
    assert!(record.contains("metrics: false"));
    assert!(record.contains("leak: unset"));
    assert!(
        record.contains("cwd: ") && record.contains("cloudflare-pages-"),
        "{record}"
    );
    assert!(out.contains("deployed my-site (branch feature/x, preview, build_mode: release)"));
    assert!(out.contains(&format!("  account: {ACCOUNT}")));
    assert!(out.contains("  project: my-site"));
    assert!(out.contains("  intent: preview"));
    assert!(out.contains("  deployment: dep-123"));
    assert!(out.contains("  url: https://abc.my-site.pages.dev"));
    assert!(out.contains("  files: 3 (21 bytes)"));
    assert!(!out.contains(TOKEN) && !err.contains(TOKEN));
}

#[test]
fn staged_closure_is_exactly_the_declared_site() {
    let (code, _, err, record) = run_capture("main", &SITE, "pages-production", TOKEN);
    assert_eq!(code, 0i32, "{err}");
    let closure = record.split("closure:\n").nth(1).expect("closure");
    assert_eq!(
        closure.lines().collect::<Vec<_>>(),
        vec!["app/app_bg.wasm", "assets/data.txt", "index.html"]
    );
}

#[test]
fn production_branch_reports_production() {
    let (code, out, err, _) = run_capture("main", &SITE, "pages-production", TOKEN);
    assert_eq!(code, 0i32, "{err}");
    assert!(
        out.contains("(branch main, production, build_mode: release)"),
        "{out}"
    );
    assert!(out.contains("  intent: production"));
}

#[test]
fn environment_mismatch_is_refused() {
    let (code, out, err, _) = run_capture("main", &SITE, "pages-preview", TOKEN);
    assert_eq!(code, 1i32);
    assert!(out.is_empty(), "{out}");
    assert!(
        err.contains("landed in preview, expected production"),
        "{err}"
    );
}

#[test]
fn missing_token_runs_nothing() {
    let (code, out, err, record) = run_capture("main", &SITE, "pages-production", "");
    assert_eq!(code, 1i32);
    assert!(out.is_empty(), "{out}");
    assert!(err.contains("CLOUDFLARE_API_TOKEN is not set"), "{err}");
    assert!(record.is_empty(), "wrangler must not run");
}

#[test]
fn malformed_token_runs_nothing() {
    let (code, _, err, record) = run_capture("main", &SITE, "pages-production", "a b");
    assert_eq!(code, 1i32);
    assert!(err.contains("CLOUDFLARE_API_TOKEN is malformed"), "{err}");
    assert!(!err.contains("a b"));
    assert!(record.is_empty(), "wrangler must not run");
}

#[test]
fn mismatched_ambient_account_runs_nothing() {
    let tools = dx_test_scratch::tempdir("dx-deploy-");
    let wrangler = stub_tool(tools.path(), "record-0");
    let site = site(&SITE);
    let mut run_env = env(TOKEN);
    run_env.account_id = Some("f".repeat(32));
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let code = pages_deploy_run(
        &launch("main"),
        site.path(),
        &wrangler,
        &run_env,
        &mut out,
        &mut err,
    );
    assert_eq!(code, 1i32);
    assert!(String::from_utf8_lossy(&err).contains("CLOUDFLARE_ACCOUNT_ID does not match"));
}

#[test]
fn authentication_failure_propagates_exit_and_redacts() {
    let (code, out, err, _) = run_capture("main", &SITE, "pages-auth-fail", TOKEN);
    assert_eq!(code, 7i32);
    assert_eq!(out, "");
    assert!(err.contains("wrangler failed with exit 7"), "{err}");
    assert!(err.contains("[redacted]"), "{err}");
    assert!(
        err.contains("authentication failed: check that CLOUDFLARE_API_TOKEN"),
        "{err}"
    );
    assert!(!err.contains(TOKEN), "{err}");
}

#[test]
fn malformed_wrangler_output_is_unconfirmed() {
    let (code, out, err, _) = run_capture("main", &SITE, "pages-malformed", TOKEN);
    assert_eq!(code, 1i32);
    assert_eq!(out, "");
    assert!(err.contains("malformed output"), "{err}");
}

#[test]
fn missing_output_record_is_unconfirmed() {
    let (code, _, err, _) = run_capture("main", &SITE, "record-0", TOKEN);
    assert_eq!(code, 1i32);
    assert!(err.contains("no pages deployment record"), "{err}");
}

#[test]
fn oversize_token_runs_nothing() {
    let (code, _, err, record) = run_capture("main", &SITE, "pages-production", &"a".repeat(513));
    assert_eq!(code, 1i32);
    assert!(err.contains("CLOUDFLARE_API_TOKEN is malformed"), "{err}");
    assert_eq!(record, "");
}

#[test]
fn work_directory_failure_runs_nothing() {
    let tools = dx_test_scratch::tempdir("dx-deploy-");
    let wrangler = stub_tool(tools.path(), "record-0");
    let site = site(&SITE);
    let fail = |_: &str| -> io::Result<PathBuf> { Err(Error::other("no space")) };
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let code = pages_deploy_with(
        &launch("main"),
        site.path(),
        &wrangler,
        &env(TOKEN),
        &fail,
        &mut out,
        &mut err,
    );
    assert_eq!(code, 1i32);
    assert!(String::from_utf8_lossy(&err).contains("cannot create a work directory"));
}

#[test]
fn staging_failures_run_nothing() {
    let tools = dx_test_scratch::tempdir("dx-deploy-");
    let wrangler = stub_tool(tools.path(), "record-0");
    let run = |work: &Path, files: &[PagesFile]| {
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let code = pages_deploy_staged(
            &launch("main"),
            &StagedPages {
                env: &env(TOKEN),
                files,
                intent: "production",
                work,
                wrangler: &wrangler,
            },
            &mut out,
            &mut err,
        );
        (code, String::from_utf8_lossy(&err).into_owned())
    };
    let work_file = tools.path().join("work-file");
    fs::write(&work_file, "x").expect("file");
    let (code, err) = run(&work_file, &[]);
    assert_eq!(code, 1i32);
    assert!(err.contains("cannot create"), "{err}");

    let missing = PagesFile {
        path: "index.html".to_owned(),
        source: tools.path().join("absent"),
        size: 0,
    };
    let work = dx_test_scratch::tempdir("dx-deploy-");
    let (code_inner, err_inner) = run(work.path(), &[missing]);
    assert_eq!(code_inner, 1i32);
    assert!(err_inner.contains("cannot stage index.html"), "{err_inner}");

    let nested = PagesFile {
        path: "a/b".to_owned(),
        source: wrangler.clone(),
        size: 0,
    };
    let work_checked = dx_test_scratch::tempdir("dx-deploy-");
    fs::create_dir_all(work_checked.path().join("site")).expect("site");
    fs::write(work_checked.path().join("site/a"), "x").expect("blocker");
    let (code_next, err_next) = run(work_checked.path(), &[nested]);
    assert_eq!(code_next, 1i32);
    assert!(err_next.contains("cannot stage a/b"), "{err_next}");
}

#[test]
fn missing_wrangler_is_reported() {
    let tools = dx_test_scratch::tempdir("dx-deploy-");
    let site = site(&SITE);
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let code = pages_deploy_run(
        &launch("main"),
        site.path(),
        &tools.path().join("absent"),
        &env(TOKEN),
        &mut out,
        &mut err,
    );
    assert_eq!(code, 1i32);
    assert!(String::from_utf8_lossy(&err).contains("cannot run wrangler"));
}
