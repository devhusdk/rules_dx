use super::{ACCOUNT, SITE, TOKEN, launch, site};
use crate::cloudflare::invoke::{pages_main_with, pages_runfiles_root};
use crate::test_support::stub_tool;
use std::ffi::OsString;
use std::fs;
use std::io::{self, Error, ErrorKind};
use std::path::{Path, PathBuf};

#[test]
fn runfiles_root_prefers_the_environment_then_the_launcher_tree() {
    assert_eq!(
        pages_runfiles_root(Some("/rf".to_owned()), None).as_deref(),
        Some("/rf")
    );
    assert_eq!(pages_runfiles_root(None, None), None);
    let dir = dx_test_scratch::tempdir("dx-deploy-");
    let exe = dir.path().join("prog");
    assert_eq!(
        pages_runfiles_root(Some(String::new()), Some(exe.clone())),
        None
    );
    fs::create_dir_all(dir.path().join("prog.runfiles")).expect("tree");
    let want = fs::canonicalize(dir.path().join("prog.runfiles")).expect("canon");
    assert_eq!(
        pages_runfiles_root(None, Some(exe)).as_deref(),
        want.to_str()
    );
}

fn run_main(
    argv: &[&str],
    vars: &[(&str, &str)],
    site_dir: &Path,
    wrangler: &Path,
) -> (i32, String, String) {
    let argv_owned: Vec<String> = argv.iter().map(|arg| (*arg).to_owned()).collect();
    let vars_next: Vec<(String, String)> = vars
        .iter()
        .map(|key_row| {
            let (key, value) = *key_row;
            (key.to_owned(), value.to_owned())
        })
        .collect();
    let lookup = |key: &str| {
        vars_next
            .iter()
            .find(|name_row| {
                let (ref name, _) = **name_row;
                name == key
            })
            .map(|value_row| {
                let (_, ref value) = *value_row;
                OsString::from(value)
            })
    };
    let resolve = |rloc: &str| match rloc {
        "site" => Ok(site_dir.to_path_buf()),
        "wrangler" => Ok(wrangler.to_path_buf()),
        other => Err(Error::new(
            ErrorKind::NotFound,
            format!("runfile not found for '{other}'"),
        )),
    };
    let mut pinned = launch("feature/x");
    pinned.site_rloc = "site";
    pinned.wrangler_rloc = "wrangler";
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let code = pages_main_with(&pinned, &argv_owned, &lookup, &resolve, &mut out, &mut err);
    (
        code,
        String::from_utf8_lossy(&out).into_owned(),
        String::from_utf8_lossy(&err).into_owned(),
    )
}

#[test]
fn main_refuses_arguments() {
    let tools = dx_test_scratch::tempdir("dx-deploy-");
    let (code, _, err) = run_main(
        &["prog", "--dry-run"],
        &[("CLOUDFLARE_API_TOKEN", TOKEN)],
        tools.path(),
        tools.path(),
    );
    assert_eq!(code, 1i32);
    assert!(err.contains("takes no arguments"), "{err}");
}

fn run_gated(vars: &[(&str, &str)], files: &[(&str, &str)]) -> (i32, String, String, bool) {
    let tools = dx_test_scratch::tempdir("dx-deploy-");
    let record = tools.path().join("record.txt");
    let wrangler = stub_tool(tools.path(), "pages-preview");
    let site = site(files);
    let (code, out, err) = run_main(&["prog"], vars, site.path(), &wrangler);
    (code, out, err, record.exists())
}

#[test]
fn main_without_live_checks_and_uploads_nothing() {
    let (code, out, err, uploaded) = run_gated(
        &[
            ("CLOUDFLARE_API_TOKEN", TOKEN),
            ("DX_BUILD_MODE", "release"),
        ],
        &SITE,
    );
    assert_eq!(code, 0i32, "{err}");
    assert!(
        out.contains("checked my-site (branch feature/x, preview, build_mode: release)"),
        "{out}"
    );
    assert!(out.contains("nothing uploaded"), "{out}");
    assert!(out.contains(&format!("  account: {ACCOUNT}\n")), "{out}");
    assert!(out.contains("  intent: preview\n"), "{out}");
    assert!(out.contains("  files: 3 ("), "{out}");
    assert!(out.contains("CLOUDFLARE_PUBLISH_APPROVED=1"), "{out}");
    assert!(!out.contains("deployment:"), "{out}");
    assert!(!out.contains(TOKEN) && !err.contains(TOKEN));
    assert!(!uploaded, "wrangler must not run");
}

#[test]
fn main_approval_alone_only_checks() {
    let (code, out, err, uploaded) = run_gated(
        &[
            ("CLOUDFLARE_PUBLISH_APPROVED", "1"),
            ("CLOUDFLARE_API_TOKEN", TOKEN),
        ],
        &SITE,
    );
    assert_eq!(code, 0i32, "{err}");
    assert!(out.contains("nothing uploaded"), "{out}");
    assert!(!uploaded, "wrangler must not run");
}

#[test]
fn main_live_without_approval_refuses() {
    let (code, out, err, uploaded) = run_gated(
        &[("DX_DEPLOY_LIVE", "1"), ("CLOUDFLARE_API_TOKEN", TOKEN)],
        &SITE,
    );
    assert_eq!(code, 1i32);
    assert!(err.contains("CLOUDFLARE_PUBLISH_APPROVED=1"), "{err}");
    assert!(out.is_empty(), "{out}");
    assert!(!uploaded, "wrangler must not run");
}

#[test]
fn main_live_without_token_refuses() {
    let (code, out, err, uploaded) = run_gated(
        &[
            ("DX_DEPLOY_LIVE", "1"),
            ("CLOUDFLARE_PUBLISH_APPROVED", "1"),
        ],
        &SITE,
    );
    assert_eq!(code, 1i32);
    assert!(
        err.contains("live upload needs CLOUDFLARE_API_TOKEN"),
        "{err}"
    );
    assert!(out.is_empty(), "{out}");
    assert!(!uploaded, "wrangler must not run");
}

#[test]
fn main_live_needs_exactly_one() {
    let (code, out, err, uploaded) = run_gated(
        &[
            ("DX_DEPLOY_LIVE", "true"),
            ("CLOUDFLARE_PUBLISH_APPROVED", "1"),
            ("CLOUDFLARE_API_TOKEN", TOKEN),
        ],
        &SITE,
    );
    assert_eq!(code, 0i32, "{err}");
    assert!(out.contains("nothing uploaded"), "{out}");
    assert!(!uploaded, "wrangler must not run");
}

#[test]
fn main_check_runs_without_a_token() {
    let (code, out, err, uploaded) = run_gated(&[], &SITE);
    assert_eq!(code, 0i32, "{err}");
    assert!(
        out.contains("build_mode: <unset>); nothing uploaded"),
        "{out}"
    );
    assert!(!uploaded);
}

#[test]
fn main_check_rejects_a_bad_site() {
    let (code, out, err, uploaded) = run_gated(&[], &[("about.html", "x")]);
    assert_eq!(code, 1i32);
    assert!(out.is_empty(), "{out}");
    assert!(err.contains("index.html"), "{err}");
    assert!(!uploaded);
}

#[test]
fn main_check_rejects_a_mismatched_account() {
    let other = "f".repeat(32);
    let (code, out, err, uploaded) = run_gated(&[("CLOUDFLARE_ACCOUNT_ID", other.as_str())], &SITE);
    assert_eq!(code, 1i32);
    assert!(out.is_empty(), "{out}");
    assert!(
        err.contains("CLOUDFLARE_ACCOUNT_ID does not match"),
        "{err}"
    );
    assert!(!uploaded);
}

#[test]
fn main_reports_unresolved_runfiles() {
    let mut bare = launch("main");
    bare.site_rloc = "";
    let resolve = |_: &str| -> io::Result<PathBuf> { Err(Error::new(ErrorKind::NotFound, "gone")) };
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let code = pages_main_with(
        &bare,
        &["prog".to_owned()],
        &|_| None,
        &resolve,
        &mut out,
        &mut err,
    );
    assert_eq!(code, 1i32);
    assert!(String::from_utf8_lossy(&err).ends_with(": gone\n"));
}

#[test]
fn main_deploys_with_the_process_environment() {
    let tools = dx_test_scratch::tempdir("dx-deploy-");
    let record = tools.path().join("record.txt");
    let wrangler = stub_tool(tools.path(), "pages-preview");
    let site = site(&SITE);
    let (code, out, err) = run_main(
        &["prog"],
        &[
            ("DX_DEPLOY_LIVE", "1"),
            ("CLOUDFLARE_PUBLISH_APPROVED", "1"),
            ("CLOUDFLARE_API_TOKEN", TOKEN),
            ("CLOUDFLARE_ACCOUNT_ID", ACCOUNT),
            ("PATH", "/dx-fake/bin"),
            ("DX_BUILD_MODE", "debug"),
            ("AMBIENT_SECRET", "ambient"),
        ],
        site.path(),
        &wrangler,
    );
    assert_eq!(code, 0i32, "{err}");
    assert!(out.contains("build_mode: debug)"), "{out}");
    let record_checked = fs::read_to_string(&record).expect("record");
    assert!(record_checked.contains("leak: unset"), "{record_checked}");
}

#[test]
fn main_defaults_the_build_mode_label() {
    let tools = dx_test_scratch::tempdir("dx-deploy-");
    let wrangler = stub_tool(tools.path(), "pages-preview");
    let site = site(&SITE);
    let (code, out, err) = run_main(
        &["prog"],
        &[
            ("DX_DEPLOY_LIVE", "1"),
            ("CLOUDFLARE_PUBLISH_APPROVED", "1"),
            ("CLOUDFLARE_API_TOKEN", TOKEN),
            ("PATH", "/dx-fake/bin"),
        ],
        site.path(),
        &wrangler,
    );
    assert_eq!(code, 0i32, "{err}");
    assert!(out.contains("build_mode: <unset>)"), "{out}");
}
