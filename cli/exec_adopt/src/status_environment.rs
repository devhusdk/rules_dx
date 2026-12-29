use dx_adopt::StatusCheck;
use dx_path::host::Os;
use dx_path_resolve::lookup::find_command_in;
use dx_plan::disk;
use dx_process_core::CA_BUNDLE_ENV;
use dx_worktree::ops::size;
use std::ffi::OsStr;
use std::path::Path;

type EnvGet<'a> = &'a dyn Fn(&str) -> Option<String>;

pub(crate) struct Environment<'a> {
    pub env: EnvGet<'a>,
    pub free_bytes: &'a dyn Fn(&Path) -> Option<u64>,
    pub os: Os,
    pub path: &'a OsStr,
    pub startup_options: &'a [String],
}

fn check(name: &str, status: &str, detail: String, hint: &str) -> StatusCheck {
    StatusCheck {
        detail,
        hint: hint.to_owned(),
        name: name.to_owned(),
        status: status.to_owned(),
    }
}

pub(crate) fn environment_checks(workspace: &Path, host: &Environment<'_>) -> Vec<StatusCheck> {
    let mut checks = Vec::new();
    if host.os != Os::Windows {
        checks.push(git_check(host.path, host.os));
    }
    checks.push(proxy_check(host.env));
    checks.push(ca_check(host.env));
    checks.extend(disk_check(workspace, host));
    checks
}

fn git_check(path: &OsStr, os: Os) -> StatusCheck {
    match find_command_in(path, "git", os) {
        Some(found) => check(
            "git",
            "ok",
            format!("available: {}", found.display()),
            "git --version",
        ),
        None => check(
            "git",
            "warn",
            "unavailable: no git on PATH, so dx cannot tell which files changed".to_owned(),
            "install Git",
        ),
    }
}

fn proxy_check(env: EnvGet<'_>) -> StatusCheck {
    match dx_http::proxy_in_use(env) {
        Ok(None) => check(
            "proxy",
            "ok",
            "no proxy set: downloads go direct".to_owned(),
            "set HTTPS_PROXY when your network needs a proxy",
        ),
        Ok(Some(proxy)) if proxy.variable.eq_ignore_ascii_case("HTTPS_PROXY") => check(
            "proxy",
            "ok",
            format!("{} names {}", proxy.variable, proxy.address),
            "list hosts that need no proxy in NO_PROXY",
        ),
        Ok(Some(proxy)) => check(
            "proxy",
            "warn",
            format!(
                "{} names {}; dx uses it, but Bazel reads only HTTPS_PROXY",
                proxy.variable, proxy.address
            ),
            "set HTTPS_PROXY to the same proxy",
        ),
        Err(error) => check(
            "proxy",
            "error",
            format!("{error}, so dx cannot download"),
            "set it to a URL such as http://proxy.example.com:3128, or unset it",
        ),
    }
}

fn ca_check(env: EnvGet<'_>) -> StatusCheck {
    match dx_http::ca_bundle_in_use(env) {
        Ok(None) => check(
            "ca",
            "ok",
            "dx trusts the certificates of the operating system".to_owned(),
            "install a company CA in the OS trust store",
        ),
        Ok(Some(path)) => check(
            "ca",
            "ok",
            format!("dx trusts only the certificates in {CA_BUNDLE_ENV}={path}"),
            "Bazel does not read this file: add a company CA to its Java trust store",
        ),
        Err(error) => check(
            "ca",
            "error",
            format!("{error}, so dx cannot download"),
            &format!("point {CA_BUNDLE_ENV} at a PEM file of certificates, or unset it"),
        ),
    }
}

fn disk_check(workspace: &Path, host: &Environment<'_>) -> Option<StatusCheck> {
    let below = disk::warn_below((host.env)(dx_env_vars::DISK_WARN_BELOW_BYTES).as_deref());
    let (path, free) = disk::tightest(host.free_bytes, workspace, host.startup_options)?;
    let status = if free < below { "warn" } else { "ok" };
    Some(check(
        "disk",
        status,
        format!(
            "{} free at {}; dx warns below {}",
            size(free),
            path.display(),
            size(below)
        ),
        "dx clean --disk --apply",
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::env;
    use std::fs;

    type Vars<'vars> = &'vars [(&'vars str, &'vars str)];

    fn observed(workspace: &Path, vars: Vars<'_>, path: &OsStr, os: Os) -> Vec<StatusCheck> {
        let get = |name: &str| {
            vars.iter()
                .find(|var| var.0 == name)
                .map(|var| var.1.to_owned())
        };
        environment_checks(
            workspace,
            &Environment {
                env: &get,
                free_bytes: &|_| Some(5u64 << 30u32),
                os,
                path,
                startup_options: &[],
            },
        )
    }

    fn status_of<'a>(checks: &'a [StatusCheck], name: &str) -> &'a str {
        checks
            .iter()
            .find(|check| check.name == name)
            .map_or("absent", |check| check.status.as_str())
    }

    #[test]
    fn git_is_looked_up_on_path_except_where_dx_brings_its_own() {
        let scratch = dx_test_scratch::tempdir("dx-status-git-");
        let empty = scratch.path().join("empty");
        let full = scratch.path().join("full");
        fs::create_dir_all(&empty).expect("empty");
        fs::create_dir_all(&full).expect("full");
        let program = full.join("git");
        fs::write(&program, "").expect("git");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).expect("mode");
        }
        for (dir, os, want) in [
            (&full, Os::Linux, "ok"),
            (&empty, Os::Linux, "warn"),
            (&empty, Os::Windows, "absent"),
        ] {
            let path = env::join_paths([dir]).expect("path");
            let checks = observed(scratch.path(), &[], &path, os);
            assert_eq!(status_of(&checks, "git"), want, "{}", dir.display());
        }
    }

    #[test]
    fn network_settings_are_checked_without_showing_a_password() {
        let scratch = dx_test_scratch::tempdir("dx-status-network-");
        let missing = scratch.path().join("missing.pem").display().to_string();
        let cases: [(Vars<'_>, &str, &str); 6] = [
            (&[], "ok", "ok"),
            (
                &[("HTTPS_PROXY", "http://me:s3cr3t@proxy:3128")],
                "ok",
                "ok",
            ),
            (
                &[("ALL_PROXY", "http://me:s3cr3t@proxy:3128")],
                "warn",
                "ok",
            ),
            (&[("HTTPS_PROXY", "ftp://me:s3cr3t@proxy")], "error", "ok"),
            (&[("HTTPS_PROXY", " "), ("SSL_CERT_FILE", "")], "ok", "ok"),
            (&[("SSL_CERT_FILE", &missing)], "ok", "error"),
        ];
        for (vars, proxy, ca) in cases {
            let checks = observed(scratch.path(), vars, OsStr::new(""), Os::Linux);
            assert_eq!(status_of(&checks, "proxy"), proxy, "{vars:?}");
            assert_eq!(status_of(&checks, "ca"), ca, "{vars:?}");
            let shown = dx_adopt::render_status_text(&checks);
            assert!(!shown.contains("s3cr3t"), "{shown}");
        }
    }

    #[test]
    fn disk_space_is_compared_with_the_configured_limit() {
        let workspace = Path::new("/ws");
        for (limit, want) in [("1024", "ok"), ("99999999999999", "warn")] {
            let vars = [(dx_env_vars::DISK_WARN_BELOW_BYTES, limit)];
            let checks = observed(workspace, &vars, OsStr::new(""), Os::Linux);
            assert_eq!(status_of(&checks, "disk"), want, "{limit}");
        }
    }
}
