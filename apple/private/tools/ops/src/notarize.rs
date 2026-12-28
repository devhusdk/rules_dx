use crate::util::Output;
use dx_error::exit_byte;
use dx_error::tool::{Failure, Outcome, reject, usage};
use dx_os_sys_core::process::owner_only_files;
use std::fs;
use std::path::{Path, PathBuf};

use crate::signing::{Flags, describe, hardened, outside_bazel_out, text, value};
use crate::util::{Env, has_extension, scratch};
use crate::xcode::{DITTO, SPCTL, Tools};

pub const PREFIX: &str = "dx-apple-notarize";

const HELP: &str = "usage: bazel run <notarize> -- --app <App.app> (--keychain-profile <name> | --key <AuthKey.p8> --key-id <id> --issuer <uuid>) [--timeout <duration>]";

fn combined(out: &Output) -> String {
    format!("{}{}", out.stdout, out.stderr)
}

fn check_auth(profile: &str, key: &str, key_id: &str, issuer: &str) -> Result<(), Failure> {
    let given = [key, key_id, issuer];
    if !profile.is_empty() {
        if given.iter().any(|value| !value.is_empty()) {
            return Err(usage(format!(
                "pass --keychain-profile or --key with --key-id and --issuer, not both; {HELP}"
            )));
        }
    } else if given.iter().any(|value| !value.is_empty()) {
        if given.iter().any(|value| value.is_empty()) {
            return Err(usage(format!(
                "--key, --key-id and --issuer go together; {HELP}"
            )));
        }
    } else {
        return Err(usage(format!(
            "pass --keychain-profile or --key with --key-id and --issuer; {HELP}"
        )));
    }
    Ok(())
}

fn bundle_path(flags: &Flags, base: &Path) -> Result<(PathBuf, PathBuf), Failure> {
    let requested = base.join(flags.get("app"));
    if !has_extension(&text(&requested), "app") {
        return Err(usage(format!(
            "--app {} must name an .app bundle",
            requested.display()
        )));
    }
    if !requested.is_dir() {
        return Err(usage(format!(
            "--app {} is not a bundle directory",
            requested.display()
        )));
    }
    let parent = requested
        .parent()
        .unwrap_or(base)
        .canonicalize()
        .map_err(|error| usage(error.to_string()))?;
    let app = parent.join(requested.file_name().unwrap_or_default());
    Ok((parent, app))
}

fn check_signed(tools: &Tools<'_>, app: &Path, name: &str, bundle_id: &str) -> Result<(), Failure> {
    let app_id = value(
        tools,
        "CFBundleIdentifier",
        &app.join("Contents/Info.plist"),
    )
    .ok_or_else(|| usage(format!("{name} names no CFBundleIdentifier")))?;
    if app_id != bundle_id {
        return Err(usage(format!(
            "{name} is {app_id}, not the declared {bundle_id}"
        )));
    }
    let details = describe(tools, &["-dv"], app)
        .map_err(|out| {
            usage(out.explain(format!("{name} is not signed; run apple_macos_sign first")))
        })?;
    if details
        .lines()
        .any(|line| line.starts_with("Signature=adhoc"))
    {
        return Err(usage(format!(
            "{name} carries an ad hoc signature; run apple_macos_sign first"
        )));
    }
    if !hardened(&details) {
        return Err(usage(format!(
            "{name} is not signed with the hardened runtime; run apple_macos_sign first"
        )));
    }
    Ok(())
}

fn notarize_submit(
    tools: &Tools<'_>,
    work: &Path,
    zip: &Path,
    auth: &[&str],
    timeout: &str,
) -> Result<(String, String), Failure> {
    let zip_text = text(zip);
    let mut submit = vec!["notarytool", "submit", &zip_text];
    submit.extend(auth);
    submit.extend(["--wait", "--timeout", timeout, "--output-format", "json"]);
    let submitted = tools.xcrun(&submit);
    let json = work.join("submit.json");
    fs::write(&json, &submitted.stdout)
        .map_err(|error| usage(format!("cannot write {}: {error}", json.display())))?;
    let id = value(tools, "id", &json).unwrap_or_default();
    let status = value(tools, "status", &json).unwrap_or_default();
    if id.is_empty() {
        eprint!("{}", submitted.stderr);
        if submitted.stderr.contains("NSURLErrorDomain")
            || submitted.stderr.contains("appears to be offline")
        {
            return Err(Failure {
                code: 3,
                message: "the Apple notary service is not reachable; retry when online".to_owned(),
            });
        }
        let code = match submitted.code {
            Some(0i32) | None => 1,
            code => exit_byte(code),
        };
        return Err(Failure {
            code,
            message: "notarytool submit returned no submission id".to_owned(),
        });
    }
    Ok((id, status))
}

fn check_status(
    status: &str,
    id: &str,
    name: &str,
    timeout: &str,
    log_text: &str,
) -> Result<(), Failure> {
    match status {
        "Accepted" => Ok(()),
        "In Progress" => Err(Failure {
            code: 3,
            message: format!(
                "submission {id} is still In Progress after --timeout {timeout}; check it with xcrun notarytool info {id}"
            ),
        }),
        "Invalid" | "Rejected" => Err(reject(format!(
            "submission {id} of {name} is {status}; see the notary log {log_text}"
        ))),
        _ => Err(reject(format!(
            "submission {id} of {name} ended with status '{status}'; see the notary log {log_text}"
        ))),
    }
}

fn staple_and_assess(tools: &Tools<'_>, app: &str, name: &str) -> Result<(), Failure> {
    let staple = tools.xcrun(&["stapler", "staple", app]);
    if !staple.success() {
        eprint!("{}", combined(&staple));
        return Err(reject(format!(
            "cannot staple the notarization ticket to {name}"
        )));
    }
    let validate = tools.xcrun(&["stapler", "validate", app]);
    if !validate.success() {
        eprint!("{}", combined(&validate));
        return Err(reject(format!("stapled {name} fails stapler validate")));
    }
    let assess = tools.tool(SPCTL, &["--assess", "--type", "execute", "-vv", app]);
    if !assess.success() {
        eprint!("{}", combined(&assess));
        return Err(reject(format!(
            "stapled {name} fails spctl --assess --type execute"
        )));
    }
    Ok(())
}

#[inline]
pub fn run(tools: &Tools<'_>, args: &[String], env: Env<'_>) -> Outcome {
    owner_only_files();
    let Some((bundle_id, flag_args)) = args.split_first() else {
        return Err(usage("run the notarize launcher with bazel run"));
    };
    let flags = Flags::parse(
        flag_args,
        &[
            "app",
            "keychain-profile",
            "key",
            "key-id",
            "issuer",
            "timeout",
        ],
        HELP,
    )?;
    let (profile, key, key_id, issuer) = (
        flags.get("keychain-profile"),
        flags.get("key"),
        flags.get("key-id"),
        flags.get("issuer"),
    );
    let timeout = if flag_args.iter().any(|arg| arg.starts_with("--timeout")) {
        flags.get("timeout")
    } else {
        "2h"
    };
    if flags.get("app").is_empty() {
        return Err(usage(format!(
            "--app names the signed .app to notarize; {HELP}"
        )));
    }
    if timeout.is_empty() {
        return Err(usage(format!("--timeout needs a duration like 2h; {HELP}")));
    }
    check_auth(profile, key, key_id, issuer)?;

    let caller = dx_host_env::caller_dir(env);
    let (parent, app) = bundle_path(&flags, &caller)?;
    let key_file = if key.is_empty() {
        PathBuf::new()
    } else {
        caller.join(key)
    };
    if !key_file.as_os_str().is_empty() && !key_file.is_file() {
        return Err(usage(format!("--key {} is not a file", key_file.display())));
    }
    outside_bazel_out(
        &parent,
        &app,
        env,
        &format!("--app {}", app.display()),
        "sign it to a path",
    )?;

    if bundle_id.is_empty() {
        return Err(usage("the launcher names no bundle_id"));
    }
    let name = app
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    check_signed(tools, &app, &name, bundle_id)?;

    let work = scratch(env, "notarize")?;
    let zip = work
        .path()
        .join(format!("{}.zip", name.trim_end_matches(".app")));
    let app_text = text(&app);
    let zipped = tools.tool(DITTO, &["-c", "-k", "--keepParent", &app_text, &text(&zip)]);
    if !zipped.success() {
        return Err(usage(format!("cannot zip {}", app.display())));
    }
    let key_text = text(&key_file);
    let auth: Vec<&str> = if profile.is_empty() {
        vec!["--key", &key_text, "--key-id", key_id, "--issuer", issuer]
    } else {
        vec!["--keychain-profile", profile]
    };

    let (id, status) = notarize_submit(tools, work.path(), &zip, &auth, timeout)?;
    let log = PathBuf::from(format!("{}.notary.json", app.display()));
    dx_atomic_fs::discard_file(&log);
    let log_text = text(&log);
    let mut fetch = vec!["notarytool", "log", &id, &log_text];
    fetch.extend(&auth);
    if !tools.xcrun(&fetch).success() {
        eprintln!("{PREFIX}: cannot fetch the notary log of submission {id}");
    }

    check_status(&status, &id, &name, timeout, &log_text)?;
    staple_and_assess(tools, &app_text, &name)?;
    println!(
        "{PREFIX}: notarized and stapled {app_text} (submission {id}); notary log at {log_text}"
    );
    Ok(0)
}
