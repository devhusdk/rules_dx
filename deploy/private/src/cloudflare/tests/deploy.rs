use super::{ACCOUNT, SITE, TOKEN, env, launch, site};
use crate::cloudflare::deploy::{StagedPages, pages_deploy_staged, pages_deploy_with};
use crate::cloudflare::{PagesEnv, PagesFile};
use crate::test_support::stub_tool;
use std::collections::BTreeMap;
use std::fs;
use std::io::{self, Error};
use std::path::{Path, PathBuf};
use std::process::Command;

struct Deploy {
    code: i32,
    out: String,
    err: String,
    record: Option<String>,
    work: PathBuf,
    work_left: bool,
    wrangler: PathBuf,
}

fn deploy(branch: &str, mode: Option<&str>, run_env: &PagesEnv) -> Deploy {
    let tools = dx_test_scratch::tempdir("dx-deploy-");
    let wrangler = mode.map_or_else(
        || tools.path().join("absent"),
        |mode| stub_tool(tools.path(), mode),
    );
    let site = site(&SITE);
    let work = tools.path().join("work");
    let stage_dir = |prefix: &str| {
        assert_eq!(prefix, "cloudflare-pages-");
        fs::create_dir_all(&work)?;
        Ok(work.clone())
    };
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let code = pages_deploy_with(
        &launch(branch),
        site.path(),
        &wrangler,
        run_env,
        &stage_dir,
        &mut out,
        &mut err,
    );
    Deploy {
        code,
        out: String::from_utf8_lossy(&out).into_owned(),
        err: String::from_utf8_lossy(&err).into_owned(),
        record: dx_testing::read_if_present(&tools.path().join("record.txt")),
        work_left: work.exists(),
        work,
        wrangler,
    }
}

fn record_fields(record: &str) -> (BTreeMap<&str, &str>, Vec<&str>) {
    let (header, closure) = record.split_once("closure:\n").expect("closure section");
    let fields = header
        .lines()
        .map(|line| line.split_once(": ").expect("key: value"))
        .collect();
    (fields, closure.lines().collect())
}

fn refusal(message: &str) -> String {
    format!("cloudflare_pages_deploy: pages_demo: {message}\n")
}

#[test]
fn deploys_report_the_identity_wrangler_confirmed() {
    for (branch, mode, intent) in [
        ("feature/x", "pages-preview", "preview"),
        ("main", "pages-production", "production"),
    ] {
        let run = deploy(branch, Some(mode), &env(TOKEN));
        assert_eq!((run.code, run.err.as_str()), (0, ""), "{branch}");
        assert_eq!(
            run.out.lines().collect::<Vec<_>>(),
            [
                format!(
                    "cloudflare_pages_deploy: deployed my-site (branch {branch}, {intent}, build_mode: release)"
                ),
                format!("  account: {ACCOUNT}"),
                "  project: my-site".to_owned(),
                format!("  branch: {branch}"),
                format!("  intent: {intent}"),
                "  files: 3 (21 bytes)".to_owned(),
                "  deployment: dep-123".to_owned(),
                "  url: https://abc.my-site.pages.dev".to_owned(),
            ],
            "{branch}"
        );
        let record = run.record.expect("wrangler ran");
        let (fields, closure) = record_fields(&record);
        let work = run.work.display().to_string();
        let argv = format!(
            "pages deploy {} --project-name my-site --branch {branch} --commit-dirty=true",
            run.work.join("site").display()
        );
        let home = run.work.join("home").display().to_string();
        assert_eq!(
            fields,
            BTreeMap::from([
                ("account", ACCOUNT),
                ("argv", argv.as_str()),
                ("ci", "1"),
                ("cwd", work.as_str()),
                ("home", home.as_str()),
                ("leak", "unset"),
                ("metrics", "false"),
                ("token", TOKEN),
            ]),
            "{branch}"
        );
        assert_eq!(
            closure,
            ["app/app_bg.wasm", "assets/data.txt", "index.html"],
            "{branch}"
        );
        assert!(!run.work_left, "{branch}: work directory kept");
    }
}

#[test]
fn bad_credentials_run_nothing() {
    let mismatched = PagesEnv {
        account_id: Some("f".repeat(32)),
        ..env(TOKEN)
    };
    for (case, run_env, message) in [
        (
            "missing token",
            env(""),
            "CLOUDFLARE_API_TOKEN is not set; publishing nothing",
        ),
        (
            "token with a space",
            env("a b"),
            "CLOUDFLARE_API_TOKEN is malformed; publishing nothing",
        ),
        (
            "oversize token",
            env(&"a".repeat(513)),
            "CLOUDFLARE_API_TOKEN is malformed; publishing nothing",
        ),
        (
            "ambient account differs",
            mismatched,
            "CLOUDFLARE_ACCOUNT_ID does not match the account_id of this target; publishing nothing",
        ),
    ] {
        let run = deploy("main", Some("pages-production"), &run_env);
        assert_eq!(
            (
                run.code,
                run.out.as_str(),
                run.err,
                run.record,
                run.work_left
            ),
            (1, "", refusal(message), None, false),
            "{case}"
        );
    }
}

#[test]
fn unconfirmed_deploys_fail_and_redact_the_token() {
    let malformed = serde_json::from_str::<serde_json::Value>("not json").expect_err("not json");
    let absent = deploy("main", None, &env(TOKEN));
    let probe = dx_test_scratch::tempdir("dx-deploy-");
    let spawn = Command::new(probe.path().join("absent"))
        .spawn()
        .expect_err("absent");
    let cases = [
        (
            "environment differs",
            "main",
            Some("pages-preview"),
            1,
            refusal(
                "deployment dep-123 landed in preview, expected production; check the project's production branch",
            ),
        ),
        (
            "authentication fails",
            "main",
            Some("pages-auth-fail"),
            7,
            [
                "cloudflare_pages_deploy: pages_demo: wrangler failed with exit 7; nothing is confirmed published",
                "Authentication error [code: 10000] for token [redacted]",
                "authentication failed: check that CLOUDFLARE_API_TOKEN is valid and can edit Cloudflare Pages for this account\n",
            ]
            .join("\n"),
        ),
        (
            "output is not json",
            "main",
            Some("pages-malformed"),
            1,
            refusal(&format!(
                "wrangler wrote malformed output; the deployment is unconfirmed: {malformed}"
            )),
        ),
        (
            "output has no record",
            "main",
            Some("record-0"),
            1,
            refusal(
                "wrangler output holds no pages deployment record; the deployment is unconfirmed",
            ),
        ),
    ];
    for (case, branch, mode, code, err) in cases {
        let run = deploy(branch, mode, &env(TOKEN));
        assert_eq!(
            (run.code, run.out.as_str(), run.err, run.work_left),
            (code, "", err, false),
            "{case}"
        );
    }
    assert_eq!(
        (
            absent.code,
            absent.out.as_str(),
            absent.err,
            absent.work_left
        ),
        (
            1,
            "",
            refusal(&format!(
                "cannot run wrangler {}: {spawn}",
                absent.wrangler.display()
            )),
            false
        ),
        "wrangler is missing"
    );
}

#[test]
fn work_directory_failure_runs_nothing() {
    let tools = dx_test_scratch::tempdir("dx-deploy-");
    let wrangler = stub_tool(tools.path(), "pages-production");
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
    assert_eq!(
        (code, String::from_utf8_lossy(&err).into_owned()),
        (1, refusal("cannot create a work directory: no space"))
    );
    assert_eq!(String::from_utf8_lossy(&out), "");
    assert!(!tools.path().join("record.txt").exists(), "wrangler ran");
}

#[test]
fn staging_failures_name_the_file_and_the_cause() {
    let tools = dx_test_scratch::tempdir("dx-deploy-");
    let wrangler = stub_tool(tools.path(), "pages-production");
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
        assert_eq!(String::from_utf8_lossy(&out), "");
        (code, String::from_utf8_lossy(&err).into_owned())
    };

    let work_file = tools.path().join("work-file");
    fs::write(&work_file, "x").expect("file");
    let site_under_file = work_file.join("site");
    let not_a_dir = fs::create_dir_all(&site_under_file).expect_err("under a file");
    assert_eq!(
        run(&work_file, &[]),
        (
            1,
            refusal(&format!(
                "cannot create {}: {not_a_dir}",
                site_under_file.display()
            ))
        ),
        "work directory is a file"
    );

    let absent = tools.path().join("absent");
    let missing = PagesFile {
        path: "index.html".to_owned(),
        source: absent.clone(),
        size: 0,
    };
    let work = dx_test_scratch::tempdir("dx-deploy-");
    assert_eq!(
        run(work.path(), &[missing]),
        (
            1,
            refusal(&format!(
                "cannot stage index.html: cannot open {}: {}",
                absent.display(),
                fs::File::open(&absent).expect_err("absent")
            ))
        ),
        "source is missing"
    );

    let nested = PagesFile {
        path: "a/b".to_owned(),
        source: wrangler.clone(),
        size: 0,
    };
    let nested_work = dx_test_scratch::tempdir("dx-deploy-");
    let blocker = nested_work.path().join("site").join("a");
    fs::create_dir_all(nested_work.path().join("site")).expect("site");
    fs::write(&blocker, "x").expect("blocker");
    assert_eq!(
        run(nested_work.path(), &[nested]),
        (
            1,
            refusal(&format!(
                "cannot stage a/b: {} is not a directory",
                blocker.display()
            ))
        ),
        "staged parent is a file"
    );
    assert!(!tools.path().join("record.txt").exists(), "wrangler ran");
}
