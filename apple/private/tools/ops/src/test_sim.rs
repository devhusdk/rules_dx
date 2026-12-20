use crate::simctl::{device, list};
use crate::util::{Env, Failure, Outcome, exit_code, usage};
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

fn template(
    tools: &Tools<'_>,
    device_type: &str,
    runtime: &str,
    name: &str,
    group: i32,
) -> Option<String> {
    let listing = list(tools, &["devices", "available"], "simulators").ok()?;
    let building = format!("{name} pgid ");
    let mut in_progress = false;
    for line in listing.lines() {
        let Some((found, udid)) = device(line) else {
            continue;
        };
        if found == name && line.trim_end().ends_with("(Shutdown)") {
            return Some(udid.to_owned());
        }
        in_progress |= found.starts_with(&building);
    }
    if in_progress {
        return None;
    }
    let created = tools.xcrun(&[
        "simctl",
        "create",
        &format!("{building}{group}"),
        device_type,
        runtime,
    ]);
    if !created.success() {
        return None;
    }
    let udid = created.stdout.trim().to_owned();
    let booted = tools.xcrun(&["simctl", "bootstatus", &udid, "-b"]);
    eprint!("{}{}", booted.stdout, booted.stderr);
    let ready = booted.success()
        && tools.xcrun(&["simctl", "shutdown", &udid]).success()
        && tools.xcrun(&["simctl", "rename", &udid, name]).success();
    if ready {
        Some(udid)
    } else {
        quiet(tools, &["simctl", "shutdown", &udid]);
        quiet(tools, &["simctl", "delete", &udid]);
        None
    }
}

fn clone(tools: &Tools<'_>, template: &str, name: &str) -> Option<String> {
    let cloned = tools.xcrun(&["simctl", "clone", template, name]);
    let udid = cloned.stdout.trim();
    if cloned.success() && !udid.is_empty() {
        eprintln!("{PREFIX}: cloned {name} ({udid}) from template {template}");
        Some(udid.to_owned())
    } else {
        eprint!("{}{}", cloned.stdout, cloned.stderr);
        None
    }
}

fn fresh(
    tools: &Tools<'_>,
    name: &str,
    device_type: &str,
    runtime: &str,
) -> Result<String, Failure> {
    let created = tools.xcrun(&["simctl", "create", name, device_type, runtime]);
    if !created.success() {
        return Err(Failure {
            code: exit_code(created.code),
            message: format!(
                "xcrun simctl create failed: {}{}",
                created.stdout, created.stderr
            ),
        });
    }
    Ok(created.stdout.trim().to_owned())
}

#[inline]
pub fn create(
    tools: &Tools<'_>,
    env: Env<'_>,
    group: i32,
    alive: &dyn Fn(i32) -> bool,
) -> Result<String, Failure> {
    let (Some(device_type), Some(os)) = (env("SIMULATOR_DEVICE_TYPE"), env("SIMULATOR_OS_VERSION"))
    else {
        return Err(usage(
            "SIMULATOR_DEVICE_TYPE and SIMULATOR_OS_VERSION name the simulator to create",
        ));
    };
    if env("SIMULATOR_REUSE_SIMULATOR").as_deref() == Some("1") {
        return Err(usage(
            "test simulators are never reused; SIMULATOR_REUSE_SIMULATOR must be unset",
        ));
    }
    let runtime = format!(
        "com.apple.CoreSimulator.SimRuntime.iOS-{}",
        os.replace('.', "-")
    );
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
    let template_name = format!("dx template {device_type} iOS {os}");
    let udid = match template(tools, &device_type, &runtime, &template_name, group)
        .and_then(|source| clone(tools, &source, &name))
    {
        Some(udid) => udid,
        None => fresh(tools, &name, &device_type, &runtime)?,
    };
    let booted = tools.xcrun(&["simctl", "bootstatus", &udid, "-b"]);
    eprint!("{}{}", booted.stdout, booted.stderr);
    if !booted.success() {
        quiet(tools, &["simctl", "delete", &udid]);
        return Err(Failure {
            code: exit_code(booted.code),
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
