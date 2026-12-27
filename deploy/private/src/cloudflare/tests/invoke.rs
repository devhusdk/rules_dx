use super::{ACCOUNT, SITE, TOKEN, launch, site};
use crate::Env;
use crate::cloudflare::invoke::{cloudflare_pages_main, pages_main_with, pages_runfiles_root};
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
    assert_eq!(
        (code, err.as_str()),
        (
            1i32,
            "cloudflare_pages_deploy: pages_demo: this deploy target takes no arguments; the site, project and branch are pinned at analysis time\n"
        )
    );
}

type Pairs<'a> = &'a [(&'a str, &'a str)];

fn run_gated(vars: &[(&str, &str)], files: &[(&str, &str)]) -> (i32, String, String, bool) {
    let tools = dx_test_scratch::tempdir("dx-deploy-");
    let record = tools.path().join("record.txt");
    let wrangler = stub_tool(tools.path(), "pages-preview");
    let site = site(files);
    let (code, out, err) = run_main(&["prog"], vars, site.path(), &wrangler);
    let err_named = err.replace(&site.path().display().to_string(), "<site>");
    (code, out, err_named, record.exists())
}

#[test]
fn main_gates_the_upload_on_live_approval_and_token() {
    let other = "f".repeat(32);
    let checked = |mode: &str| {
        format!(
            "cloudflare_pages_deploy: checked my-site (branch feature/x, preview, build_mode: {mode}); nothing uploaded\n  \
             account: {ACCOUNT}\n  project: my-site\n  branch: feature/x\n  intent: preview\n  files: 3 (21 bytes)\n  \
             publish: CLOUDFLARE_PUBLISH_APPROVED=1 with CLOUDFLARE_API_TOKEN, then dx deploy --apply\n"
        )
    };
    let cases: [(Pairs<'_>, Pairs<'_>, i32, String, &str); 8] = [
        (
            &[
                ("CLOUDFLARE_API_TOKEN", TOKEN),
                ("DX_BUILD_MODE", "release"),
            ],
            &SITE,
            0,
            checked("release"),
            "",
        ),
        (
            &[
                ("CLOUDFLARE_PUBLISH_APPROVED", "1"),
                ("CLOUDFLARE_API_TOKEN", TOKEN),
            ],
            &SITE,
            0,
            checked("<unset>"),
            "",
        ),
        (
            &[("DX_DEPLOY_LIVE", "1"), ("CLOUDFLARE_API_TOKEN", TOKEN)],
            &SITE,
            1,
            String::new(),
            "cloudflare_pages_deploy: live upload needs CLOUDFLARE_PUBLISH_APPROVED=1 (owner approval); refusing\n",
        ),
        (
            &[
                ("DX_DEPLOY_LIVE", "1"),
                ("CLOUDFLARE_PUBLISH_APPROVED", "1"),
            ],
            &SITE,
            1,
            String::new(),
            concat!(
                "cloudflare_pages_deploy: live upload needs CLOUDFLARE_API_TOKEN ",
                "plus explicit owner approval (CLOUDFLARE_PUBLISH_APPROVED=1); refusing\n",
            ),
        ),
        (
            &[
                ("DX_DEPLOY_LIVE", "true"),
                ("CLOUDFLARE_PUBLISH_APPROVED", "1"),
                ("CLOUDFLARE_API_TOKEN", TOKEN),
            ],
            &SITE,
            0,
            checked("<unset>"),
            "",
        ),
        (&[], &SITE, 0, checked("<unset>"), ""),
        (
            &[],
            &[("about.html", "x")],
            1,
            String::new(),
            "cloudflare_pages_deploy: pages_demo: site <site> has no index.html at its root\n",
        ),
        (
            &[("CLOUDFLARE_ACCOUNT_ID", other.as_str())],
            &SITE,
            1,
            String::new(),
            "cloudflare_pages_deploy: pages_demo: CLOUDFLARE_ACCOUNT_ID does not match the account_id of this target; publishing nothing\n",
        ),
    ];
    for (vars, files, code, out, err) in cases {
        assert_eq!(
            run_gated(vars, files),
            (code, out, err.to_owned(), false),
            "{vars:?} {files:?}"
        );
    }
}

#[test]
fn the_entry_reads_the_site_and_the_account_from_its_environment() {
    let runfiles = site(&[("demo/site/index.html", "<html></html>")]);
    let other = "f".repeat(32);
    let cases = [
        ("demo/site", ACCOUNT, 0i32),
        ("demo/site", other.as_str(), 1i32),
        ("demo/gone", ACCOUNT, 1i32),
    ];
    for (site_rloc, account, want) in cases {
        let env = Env::from([
            ("CLOUDFLARE_ACCOUNT_ID", OsString::from(account)),
            ("RUNFILES_DIR", runfiles.path().as_os_str().to_owned()),
        ]);
        let mut pinned = launch("feature/x");
        pinned.site_rloc = site_rloc;
        assert_eq!(
            cloudflare_pages_main(&env, &pinned, &["prog".to_owned()]),
            want,
            "{site_rloc} {account}"
        );
    }
}

#[test]
fn a_target_without_a_site_takes_the_folder_as_its_argument() {
    let caller = site(&[("out/index.html", "<html></html>"), ("bare/a.txt", "a")]);
    let absolute = caller.path().join("out").display().to_string();
    let usage = "takes one argument, the folder to publish: dx deploy <target> -- <folder>";
    let cases: [(&[&str], i32, &str); 8] = [
        (&["prog", "out"], 0i32, "  files: 1 (13 bytes)"),
        (&["prog", &absolute], 0i32, "  files: 1 (13 bytes)"),
        (&["prog", "bare"], 1i32, "index.html"),
        (&["prog", "gone"], 1i32, "gone"),
        (&["prog"], 1i32, usage),
        (&["prog", ""], 1i32, usage),
        (&["prog", "--dry-run"], 1i32, usage),
        (&["prog", "out", "bare"], 1i32, usage),
    ];
    let mut pinned = launch("feature/x");
    pinned.site_rloc = "";
    for (argv, want, text) in cases {
        let argv_owned: Vec<String> = argv.iter().map(|arg| (*arg).to_owned()).collect();
        let vars = |key: &str| {
            (key == "BUILD_WORKING_DIRECTORY").then(|| caller.path().as_os_str().to_owned())
        };
        let resolve = |_: &str| -> io::Result<PathBuf> { Err(Error::other("unused")) };
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let code = pages_main_with(&pinned, &argv_owned, &vars, &resolve, &mut out, &mut err);
        let printed = [out, err].concat();
        let shown = String::from_utf8_lossy(&printed);
        assert_eq!(code, want, "{argv:?}\n{shown}");
        assert!(shown.contains(text), "{argv:?}\n{shown}");
    }
}

#[test]
fn main_reports_unresolved_runfiles() {
    let mut bare = launch("main");
    bare.site_rloc = "gone";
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
    assert_eq!(
        (code, String::from_utf8_lossy(&err)),
        (1i32, "cloudflare_pages_deploy: pages_demo: gone\n".into())
    );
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
    assert_eq!(
        out,
        concat!(
            "cloudflare_pages_deploy: deployed my-site (branch feature/x, preview, build_mode: debug)\n",
            "  account: 0123456789abcdef0123456789abcdef\n  project: my-site\n  branch: feature/x\n",
            "  intent: preview\n  files: 3 (21 bytes)\n",
            "  deployment: dep-123\n  url: https://abc.my-site.pages.dev\n",
        )
    );
    let record_checked = fs::read_to_string(&record).expect("record");
    let leak = record_checked
        .lines()
        .filter_map(|line| line.strip_prefix("leak: "))
        .collect::<Vec<_>>();
    assert_eq!(leak, ["unset"]);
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
    assert_eq!(
        out,
        concat!(
            "cloudflare_pages_deploy: deployed my-site (branch feature/x, preview, build_mode: <unset>)\n",
            "  account: 0123456789abcdef0123456789abcdef\n  project: my-site\n  branch: feature/x\n",
            "  intent: preview\n  files: 3 (21 bytes)\n",
            "  deployment: dep-123\n  url: https://abc.my-site.pages.dev\n",
        )
    );
}
