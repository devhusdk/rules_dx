use std::fs;
use std::path::Path;

use dx_error::exit_byte;
use dx_error::tool::{Failure, Outcome, missing, reject, usage};

use crate::util::{Env, has_extension, scratch, unzip};
use crate::xcode::{Tools, XCRUN};

pub const PREFIX: &str = "dx-apple-simctl";

#[must_use]
#[inline]
pub fn device(line: &str) -> Option<(&str, &str)> {
    let first = line.strip_prefix(' ')?.trim_start().chars().next()?;
    if matches!(first, '=' | '-') {
        return None;
    }
    let (rest, state) = line.trim().strip_suffix(')')?.rsplit_once(" (")?;
    if state.contains(['(', ')']) {
        return None;
    }
    let (name, udid) = rest.strip_suffix(')')?.rsplit_once(" (")?;
    let hex = !udid.is_empty() && udid.chars().all(|ch| ch.is_ascii_hexdigit() || ch == '-');
    hex.then_some((name, udid))
}

#[inline]
pub fn list(tools: &Tools<'_>, what: &[&str], noun: &str) -> Result<String, Failure> {
    let mut args = vec!["simctl", "list"];
    args.extend_from_slice(what);
    let listed = tools.xcrun(&args);
    match listed.code {
        Some(0) => Ok(listed.stdout),
        None => Err(missing(format!(
            "cannot start {XCRUN}: {}; simulator operations need a macOS host with Xcode",
            listed.stderr.trim()
        ))),
        Some(code) => Err(Failure {
            code: exit_byte(Some(code)),
            message: format!(
                "xcrun simctl cannot list {noun}: {}{}",
                listed.stdout, listed.stderr
            ),
        }),
    }
}

#[must_use]
#[inline]
pub fn runtime_id(version: &str) -> String {
    format!(
        "com.apple.CoreSimulator.SimRuntime.iOS-{}",
        version.replace('.', "-")
    )
}

#[inline]
pub fn template(tools: &Tools<'_>, device_type: &str, runtime: &str) -> Result<String, Failure> {
    let name = format!("dx-template {device_type} iOS {runtime}");
    let runtime_id = runtime_id(runtime);
    let listing = list(tools, &["devices"], "simulators")?;
    let found: Vec<(&str, bool)> = listing
        .lines()
        .filter_map(|line| {
            let (device_name, udid) = device(line)?;
            (device_name == name).then(|| (udid, line.trim_end().ends_with("(Booted)")))
        })
        .collect();
    match found.as_slice() {
        [(udid, true)] => Ok((*udid).to_owned()),
        [(udid, false)] => Err(usage(format!(
            "the simulator {name:?} ({udid}) is not booted; boot it with xcrun simctl bootstatus {udid} -b"
        ))),
        [] => Err(usage(format!(
            "no simulator named {name:?} on {runtime_id}; create it with udid=$(xcrun simctl create {name:?} {device_type:?} {runtime_id}) && xcrun simctl bootstatus \"$udid\" -b"
        ))),
        _ => Err(usage(format!(
            "more than one simulator is named {name:?} on {runtime_id}"
        ))),
    }
}

fn udid(tools: &Tools<'_>, env: Env<'_>) -> Result<String, Failure> {
    let want = env("DX_SIMCTL_DEVICE")
        .ok_or_else(|| usage("DX_SIMCTL_DEVICE names the simulator by name or UDID"))?;
    let listing = list(tools, &["devices", "available"], "simulators")?;
    let mut found: Vec<&str> = listing
        .lines()
        .filter_map(device)
        .filter(|&(name, udid)| name == want || udid == want)
        .map(|(_, udid)| udid)
        .collect();
    match found.len() {
        0 => Err(usage(format!(
            "no available simulator named '{want}'; create one with xcrun simctl create"
        ))),
        1 => Ok(found.remove(0).to_owned()),
        count => Err(usage(format!(
            "'{want}' names {count} simulators; pass one UDID"
        ))),
    }
}

fn install(tools: &Tools<'_>, env: Env<'_>, udid: &str, app: &str) -> Outcome {
    let app_path = Path::new(app);
    if !app_path.exists() {
        return Err(usage("the built .ipa or .app is missing"));
    }
    if has_extension(app, "app") {
        return Ok(exit_byte(
            tools.xcrun_inherit(&["simctl", "install", udid, app]),
        ));
    }
    if !has_extension(app, "ipa") {
        return Err(usage(format!("{app} is neither an .ipa nor an .app")));
    }
    let work = scratch(env, "simctl")?;
    unzip(app_path, work.path())
        .map_err(|error| reject(format!("{app} does not unpack: {error}")))?;
    let mut bundles: Vec<_> = fs::read_dir(work.path().join("Payload"))
        .map(|entries| {
            entries
                .filter_map(Result::ok)
                .map(|entry| entry.path())
                .filter(|path| path.extension().is_some_and(|end| end == "app") && path.is_dir())
                .collect()
        })
        .unwrap_or_default();
    bundles.sort();
    let Some(bundle) = bundles.first() else {
        return Err(usage(format!("{app} holds no Payload/*.app bundle")));
    };
    let bundle_text = bundle.to_string_lossy();
    Ok(exit_byte(tools.xcrun_inherit(&[
        "simctl",
        "install",
        udid,
        &bundle_text,
    ])))
}

#[inline]
pub fn run(tools: &Tools<'_>, args: &[String], env: Env<'_>) -> Outcome {
    let Some((op, rest)) = args.split_first() else {
        return Err(usage("usage: apple_ops simctl <boot|install|launch> [app]"));
    };
    let udid = udid(tools, env)?;
    match (op.as_str(), rest) {
        ("boot", &[]) => Ok(exit_byte(tools.xcrun_inherit(&[
            "simctl",
            "bootstatus",
            &udid,
            "-b",
        ]))),
        ("install", [app]) => install(tools, env, &udid, app),
        ("launch", &[]) => {
            let bundle_id = env("DX_SIMCTL_BUNDLE_ID")
                .ok_or_else(|| usage("DX_SIMCTL_BUNDLE_ID names the installed app"))?;
            Ok(exit_byte(tools.xcrun_inherit(&[
                "simctl",
                "launch",
                "--terminate-running-process",
                &udid,
                &bundle_id,
            ])))
        }
        ("boot" | "install" | "launch", _) => {
            Err(usage(format!("unexpected arguments for simctl {op}")))
        }
        _ => Err(usage(format!("unknown op '{op}'"))),
    }
}
