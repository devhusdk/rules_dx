use dx_error::exit_byte;
use dx_error::tool::{Failure, Outcome, reject, usage};

use crate::simctl::{device, list, runtime_id, template};
use crate::util::Env;
use crate::xcode::Tools;

pub const PREFIX: &str = "dx-apple-test-simulator";

#[must_use]
#[inline]
pub fn owner(name: &str) -> Option<i32> {
    let (head, group) = name.strip_prefix("dx ")?.rsplit_once(" pgid ")?;
    if group.is_empty() || !group.chars().all(|ch| ch.is_ascii_digit()) {
        return None;
    }
    let (kind, version) = head.rsplit_once(" iOS ")?;
    let numeric = !version.is_empty() && version.chars().all(|ch| ch.is_ascii_digit() || ch == '.');
    if kind.is_empty() || !numeric {
        return None;
    }
    group.parse().ok()
}

fn wanted(env: Env<'_>) -> Result<(String, String), Failure> {
    env("SIMULATOR_DEVICE_TYPE")
        .zip(env("SIMULATOR_OS_VERSION"))
        .ok_or_else(|| {
            usage("SIMULATOR_DEVICE_TYPE and SIMULATOR_OS_VERSION name the simulator to test on")
        })
}

fn user_apps(listing: &str) -> Result<Vec<&str>, Failure> {
    let mut depth = 0_usize;
    let mut app = "";
    let mut typed = false;
    let mut found = Vec::new();
    for line in listing.lines().map(str::trim) {
        if line.starts_with(['}', ')']) {
            depth = depth.saturating_sub(1);
        }
        if let Some((key, value)) = line.split_once(" = ") {
            if depth == 1 {
                app = key.trim_matches('"');
            } else if depth == 2 && key == "ApplicationType" {
                typed = true;
                if value == "User;" {
                    found.push(app);
                }
            }
        }
        if line.ends_with(['{', '(']) {
            depth = depth.saturating_add(1);
        }
    }
    // Why: every booted simulator has system apps, so a list without one is a format this does not read.
    typed.then_some(found).ok_or_else(|| {
        reject("xcrun simctl listapps names no application, so the installed apps are unknown")
    })
}

fn uninstall_user_apps(tools: &Tools<'_>, udid: &str) -> Result<(), Failure> {
    let listed = tools.xcrun(&["simctl", "listapps", udid]);
    if !listed.success() {
        return Err(Failure {
            code: exit_byte(listed.code),
            message: format!(
                "xcrun simctl listapps failed: {}{}",
                listed.stdout, listed.stderr
            ),
        });
    }
    for app in user_apps(&listed.stdout)? {
        let removed = tools.xcrun(&["simctl", "uninstall", udid, app]);
        if !removed.success() {
            return Err(Failure {
                code: exit_byte(removed.code),
                message: format!(
                    "xcrun simctl uninstall {app} failed: {}{}",
                    removed.stdout, removed.stderr
                ),
            });
        }
    }
    Ok(())
}

#[inline]
pub fn claim(tools: &Tools<'_>, env: Env<'_>) -> Result<String, Failure> {
    let (device_type, os) = wanted(env)?;
    let udid = template(tools, &device_type, &os)?;
    uninstall_user_apps(tools, &udid)?;
    Ok(udid)
}

#[inline]
pub fn release(tools: &Tools<'_>, env: Env<'_>) -> Outcome {
    let udid = env("SIMULATOR_UDID")
        .ok_or_else(|| usage("SIMULATOR_UDID names the simulator to release"))?;
    if let Err(failure) = uninstall_user_apps(tools, &udid) {
        eprintln!(
            "{PREFIX}: warning: {}; the next test on simulator {udid} removes the app",
            failure.message
        );
    }
    Ok(0)
}

fn quiet(tools: &Tools<'_>, args: &[&str]) {
    drop(tools.xcrun(args));
}

fn sweep(tools: &Tools<'_>, alive: &dyn Fn(i32) -> bool) {
    let Ok(listing) = list(tools, &["devices", "available"], "simulators") else {
        return;
    };
    for (name, udid) in listing.lines().filter_map(device) {
        if owner(name).is_some_and(|group| !alive(group)) {
            quiet(tools, &["simctl", "shutdown", udid]);
            quiet(tools, &["simctl", "delete", udid]);
        }
    }
}

#[inline]
pub fn create(
    tools: &Tools<'_>,
    env: Env<'_>,
    group: i32,
    alive: &dyn Fn(i32) -> bool,
) -> Result<String, Failure> {
    let (device_type, os) = wanted(env)?;
    if env("SIMULATOR_REUSE_SIMULATOR").as_deref() == Some("1") {
        return Err(usage(
            "test simulators are never reused; SIMULATOR_REUSE_SIMULATOR must be unset",
        ));
    }
    let runtime = runtime_id(&os);
    let runtimes = list(tools, &["runtimes", "available"], "runtimes")?;
    if !runtimes
        .lines()
        .any(|line| line.split_whitespace().last() == Some(runtime.as_str()))
    {
        return Err(usage(format!(
            "no available iOS {os} simulator runtime {runtime}; install it with xcodebuild -downloadPlatform iOS -buildVersion {os}"
        )));
    }
    sweep(tools, alive);
    let name = format!("dx {device_type} iOS {os} pgid {group}");
    let created = tools.xcrun(&["simctl", "create", &name, &device_type, &runtime]);
    if !created.success() {
        return Err(Failure {
            code: exit_byte(created.code),
            message: format!(
                "xcrun simctl create failed: {}{}",
                created.stdout, created.stderr
            ),
        });
    }
    let udid = created.stdout.trim().to_owned();
    let booted = tools.xcrun(&["simctl", "bootstatus", &udid, "-b"]);
    eprint!("{}{}", booted.stdout, booted.stderr);
    if !booted.success() {
        quiet(tools, &["simctl", "delete", &udid]);
        return Err(Failure {
            code: exit_byte(booted.code),
            message: format!("simulator {udid} did not boot"),
        });
    }
    Ok(udid)
}

#[inline]
pub fn delete(tools: &Tools<'_>, env: Env<'_>) -> Outcome {
    let udid = env("SIMULATOR_UDID")
        .ok_or_else(|| usage("SIMULATOR_UDID names the simulator to delete"))?;
    quiet(tools, &["simctl", "shutdown", &udid]);
    let deleted = tools.xcrun(&["simctl", "delete", &udid]);
    if !deleted.success() {
        eprint!("{}{}", deleted.stdout, deleted.stderr);
        eprintln!(
            "{PREFIX}: warning: could not delete simulator {udid}; the next test run on this host sweeps it"
        );
    }
    Ok(0)
}
