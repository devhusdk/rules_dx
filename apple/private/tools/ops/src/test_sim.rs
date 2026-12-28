use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};

use dx_error::exit_byte;
use dx_error::tool::{Failure, Outcome, reject, usage};

use crate::sim_lock;
use crate::simctl::{device, list, runtime_id, template};
use crate::util::Env;
use crate::xcode::Tools;

pub const PREFIX: &str = "dx-apple-test-simulator";

pub const LOCK_DESCRIPTOR: i32 = 9;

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

fn simctl(tools: &Tools<'_>, args: &[&str]) -> Result<String, Failure> {
    let args = [&["simctl"], args].concat();
    let done = tools.xcrun(&args);
    if !done.success() {
        return Err(Failure {
            code: exit_byte(done.code),
            message: format!(
                "xcrun {} failed: {}{}",
                args.join(" "),
                done.stdout,
                done.stderr
            ),
        });
    }
    Ok(done.stdout)
}

fn clean(tools: &Tools<'_>, udid: &str) -> Result<(), Failure> {
    let listing = simctl(tools, &["listapps", udid])?;
    for app in user_apps(&listing)? {
        let _removed = simctl(tools, &["uninstall", udid, app])?;
    }
    // Why: the keychain outlives the app that wrote to it.
    let _emptied = simctl(tools, &["keychain", udid, "reset"])?;
    Ok(())
}

#[inline]
pub fn lock_file(tools: &Tools<'_>, env: Env<'_>) -> Result<PathBuf, Failure> {
    let (device_type, os) = wanted(env)?;
    sim_lock::path(tools, &template(tools, &device_type, &os)?.udid)
}

#[inline]
pub fn claim(tools: &Tools<'_>, env: Env<'_>, lock: io::Result<File>) -> Result<String, Failure> {
    let (device_type, os) = wanted(env)?;
    let found = template(tools, &device_type, &os)?;
    let udid = found.udid;
    let file = lock.map_err(|error| {
        usage(format!(
            "the test runner opened no simulator lock on descriptor {LOCK_DESCRIPTOR}: {error}"
        ))
    })?;
    let runner = env("XCTESTRUN_RUNNER_PID")
        .ok_or_else(|| usage("XCTESTRUN_RUNNER_PID names the test runner"))?;
    let path = sim_lock::path(tools, &udid)?;
    sim_lock::take(&file, &path, &udid, &sim_lock::holder(env, &runner))?;
    if !found.booted {
        boot(tools, &udid, &path.with_extension("booted"))?;
    }
    clean(tools, &udid)?;
    Ok(udid)
}

fn boot(tools: &Tools<'_>, udid: &str, marker: &Path) -> Result<(), Failure> {
    fs::write(marker, "").map_err(|error| {
        reject(format!(
            "cannot record the boot of simulator {udid} in {}: {error}",
            marker.display()
        ))
    })?;
    let _booted = simctl(tools, &["bootstatus", udid, "-b"])?;
    Ok(())
}

fn shut_down_if_booted_here(tools: &Tools<'_>, udid: &str) -> Result<(), Failure> {
    let marker = sim_lock::path(tools, udid)?.with_extension("booted");
    let failed = |error: io::Error| {
        reject(format!(
            "cannot use the boot record {}: {error}",
            marker.display()
        ))
    };
    if !marker.try_exists().map_err(failed)? {
        return Ok(());
    }
    let _down = simctl(tools, &["shutdown", udid])?;
    fs::remove_file(&marker).map_err(failed)
}

#[inline]
pub fn release(tools: &Tools<'_>, env: Env<'_>) -> Outcome {
    let udid = env("SIMULATOR_UDID")
        .ok_or_else(|| usage("SIMULATOR_UDID names the simulator to release"))?;
    if let Err(failure) = clean(tools, &udid) {
        eprintln!(
            "{PREFIX}: warning: {}; the next app test on simulator {udid} cleans it",
            failure.message
        );
    }
    if let Err(failure) = shut_down_if_booted_here(tools, &udid) {
        eprintln!(
            "{PREFIX}: warning: {}; simulator {udid} stays booted",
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
