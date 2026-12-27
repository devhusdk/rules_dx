use super::deploy::{pages_check_run, pages_deploy_run, pages_fail};
use super::{PagesEnv, PagesLaunch};
use crate::Env;
use crate::run::OwnerGate;
use std::ffi::{OsStr, OsString};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

const PASSTHROUGH_ENV: [&str; 11] = [
    "PATH",
    "TMPDIR",
    "TMP",
    "TEMP",
    "SystemRoot",
    "RUNFILES_DIR",
    "RUNFILES_MANIFEST_FILE",
    "RUNFILES_MANIFEST_ONLY",
    "JAVA_RUNFILES",
    "LANG",
    "LC_ALL",
];

const CLOUDFLARE_GATE: OwnerGate = OwnerGate {
    tool: "cloudflare_pages_deploy",
    action: "upload",
    credentials: &["CLOUDFLARE_API_TOKEN"],
    approved: "CLOUDFLARE_PUBLISH_APPROVED",
};

pub(crate) fn cloudflare_pages_main(env: &Env, launch: &PagesLaunch<'_>, argv: &[String]) -> i32 {
    pages_main_with(
        launch,
        argv,
        &|key| env.var_os(key).map(OsStr::to_os_string),
        &|rloc: &str| crate::resolve_runfile(env, rloc),
        &mut io::stdout(),
        &mut io::stderr(),
    )
}

fn pages_site(
    launch: &PagesLaunch<'_>,
    args: &[String],
    vars: &dyn Fn(&str) -> Option<OsString>,
    resolve: &dyn Fn(&str) -> io::Result<PathBuf>,
) -> io::Result<PathBuf> {
    match (launch.site_rloc, args) {
        ("", [folder]) if !folder.is_empty() && !folder.starts_with('-') => {
            Ok(dx_host_env::caller_dir(vars).join(folder))
        }
        ("", _) => Err(io::Error::other(
            "this deploy target sets no site, so it takes one argument, the folder to publish: dx deploy <target> -- <folder>",
        )),
        (rloc, []) => resolve(rloc),
        _ => Err(io::Error::other(
            "this deploy target takes no arguments; the site, project and branch are pinned at analysis time",
        )),
    }
}

pub(super) fn pages_main_with(
    launch: &PagesLaunch<'_>,
    argv: &[String],
    vars: &dyn Fn(&str) -> Option<OsString>,
    resolve: &dyn Fn(&str) -> io::Result<PathBuf>,
    out: &mut dyn io::Write,
    err: &mut dyn io::Write,
) -> i32 {
    let name = launch.deploy_name;
    let site = match pages_site(launch, argv.get(1..).unwrap_or_default(), vars, resolve) {
        Ok(site) => site,
        Err(error) => return pages_fail(err, name, &error.to_string()),
    };
    let text = |key: &str| {
        let value = vars(key)?;
        value.into_string().ok()
    };
    let build_mode = text("DX_BUILD_MODE").unwrap_or_else(|| "<unset>".to_owned());
    let var = |key: &str| text(key).unwrap_or_default();
    if OwnerGate::requested(var) {
        if let Some(message) = CLOUDFLARE_GATE.refusal(var) {
            dx_output::write_stderr(err, format_args!("{message}\n"));
            return 1;
        }
    } else {
        let account_id = text("CLOUDFLARE_ACCOUNT_ID");
        return pages_check_run(launch, &site, account_id.as_deref(), &build_mode, out, err);
    }
    let wrangler = match resolve(launch.wrangler_rloc) {
        Ok(wrangler) => wrangler,
        Err(error) => return pages_fail(err, name, &error.to_string()),
    };
    let mut passthrough: Vec<(String, String)> = PASSTHROUGH_ENV
        .iter()
        .filter_map(|key| text(key).map(|value| ((*key).to_owned(), value)))
        .collect();
    let mut wrangler_next = wrangler;
    if let Some(root) = pages_runfiles_root(text("RUNFILES_DIR"), argv.first().map(PathBuf::from)) {
        let inside = Path::new(&root).join(launch.wrangler_rloc);
        if inside.exists() {
            wrangler_next = inside;
        }
        passthrough.retain(|key_row| {
            let (ref key, _) = *key_row;
            key != "RUNFILES_DIR"
        });
        passthrough.push(("RUNFILES_DIR".to_owned(), root));
    }
    let env = PagesEnv {
        token: text("CLOUDFLARE_API_TOKEN").unwrap_or_default(),
        account_id: text("CLOUDFLARE_ACCOUNT_ID"),
        passthrough,
        build_mode,
    };
    pages_deploy_run(launch, &site, &wrangler_next, &env, out, err)
}

pub(super) fn pages_runfiles_root(dir: Option<String>, exe: Option<PathBuf>) -> Option<String> {
    if let Some(dir_inner) = dir.filter(|dir_next| !dir_next.is_empty()) {
        return Some(dir_inner);
    }
    let mut tree = exe?.into_os_string();
    tree.push(".runfiles");
    let tree_checked = fs::canonicalize(tree).ok()?;
    tree_checked
        .is_dir()
        .then(|| tree_checked.to_string_lossy().into_owned())
}
