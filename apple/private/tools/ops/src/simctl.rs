use std::path::Path;

use clap::Parser;
use dx_app_run::{AppRun, parse};
use dx_error::exit_byte;
use dx_error::stdio::eprint_line;
use dx_error::tool::{Failure, Outcome, missing, reject, usage};

use crate::signing::app_bundles;
use crate::util::{Env, has_extension, scratch, unzip};
use crate::xcode::{Tools, XCRUN, components};

pub const PREFIX: &str = "dx-ios-run";

const OPEN: &str = "/usr/bin/open";
const TEST_SIMULATORS: [&str; 2] = ["dx ", "dx-"];

#[derive(Debug, Parser)]
#[command(
    no_binary_name = true,
    override_usage = "dx run <APP> -- [OPTIONS] [-- <APP_ARGS>...]",
    about = "Install an iOS app on a simulator and open it"
)]
pub struct Cli {
    #[arg(long, hide = true)]
    app: String,
    #[arg(
        last = true,
        conflicts_with = "no_open",
        help = "Arguments for the app itself"
    )]
    app_args: Vec<String>,
    #[arg(long, hide = true)]
    bundle_id: String,
    #[command(flatten)]
    run: AppRun,
}

#[inline]
pub fn cli(args: &[String]) -> Result<Option<Cli>, Failure> {
    parse(args)
}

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

#[derive(Debug)]
pub struct Template {
    pub booted: bool,
    pub udid: String,
}

#[inline]
pub fn template(tools: &Tools<'_>, device_type: &str, runtime: &str) -> Result<String, Failure> {
    let found = created_template(tools, device_type, runtime)?;
    if found.booted {
        return Ok(found.udid);
    }
    let udid = found.udid;
    Err(usage(format!(
        "the simulator \"dx-template {device_type} iOS {runtime}\" ({udid}) is not booted; boot it with xcrun simctl bootstatus {udid} -b"
    )))
}

#[inline]
pub fn created_template(
    tools: &Tools<'_>,
    device_type: &str,
    runtime: &str,
) -> Result<Template, Failure> {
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
        [(udid, booted)] => Ok(Template {
            booted: *booted,
            udid: (*udid).to_owned(),
        }),
        [] => Err(usage(format!(
            "no simulator named {name:?} on {runtime_id}; create it with xcrun simctl create {name:?} {device_type:?} {runtime_id}"
        ))),
        _ => Err(usage(format!(
            "more than one simulator is named {name:?} on {runtime_id}"
        ))),
    }
}

struct Simulator<'a> {
    booted: bool,
    name: &'a str,
    udid: &'a str,
    version: &'a str,
}

fn simulators(listing: &str) -> Vec<Simulator<'_>> {
    let mut version = None;
    let mut found = Vec::new();
    for line in listing.lines() {
        if let Some(section) = line.strip_prefix("-- ") {
            version = section
                .strip_prefix("iOS ")
                .and_then(|rest| rest.strip_suffix(" --"));
        } else if let Some((version, (name, udid))) = version.zip(device(line)) {
            found.push(Simulator {
                booted: line.trim_end().ends_with("(Booted)"),
                name,
                udid,
                version,
            });
        }
    }
    found
}

fn listed(found: &[&Simulator<'_>]) -> String {
    if found.is_empty() {
        return "none".to_owned();
    }
    let lines: Vec<String> = found
        .iter()
        .map(|simulator| {
            format!(
                "{} (iOS {}, {})",
                simulator.name, simulator.version, simulator.udid
            )
        })
        .collect();
    lines.join(", ")
}

fn selected<'a>(
    simulators: &'a [Simulator<'a>],
    want: Option<&str>,
) -> Result<&'a Simulator<'a>, Failure> {
    if let Some(want) = want {
        let named: Vec<&Simulator<'_>> = simulators
            .iter()
            .filter(|simulator| simulator.name == want || simulator.udid == want)
            .collect();
        return match named.as_slice() {
            [simulator] => Ok(simulator),
            [] => Err(usage(format!(
                "no iOS simulator is named {want:?}; available: {}",
                listed(&simulators.iter().collect::<Vec<_>>())
            ))),
            several => Err(usage(format!(
                "{want:?} names several simulators; pass one UDID with --device: {}",
                listed(several)
            ))),
        };
    }
    let own = || {
        simulators.iter().filter(|simulator| {
            !TEST_SIMULATORS
                .iter()
                .any(|prefix| simulator.name.starts_with(prefix))
        })
    };
    let booted: Vec<&Simulator<'_>> = own().filter(|simulator| simulator.booted).collect();
    match booted.as_slice() {
        [simulator] => Ok(simulator),
        [] => own()
            .filter(|simulator| simulator.name.starts_with("iPhone"))
            .reduce(|best, next| {
                if components(next.version) > components(best.version) {
                    next
                } else {
                    best
                }
            })
            .ok_or_else(|| {
                missing(
                    "there is no iPhone simulator to start; add one in Xcode under Window > Devices and Simulators",
                )
            }),
        several => Err(usage(format!(
            "several simulators are running; name one with --device: {}",
            listed(several)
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
    let mut bundles = app_bundles(&work.path().join("Payload"))?;
    bundles.retain(|path| path.is_dir());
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

fn show(tools: &Tools<'_>, udid: &str) {
    let window = tools.developer_dir.as_deref().and_then(|developer_dir| {
        let simulator = developer_dir.join("Applications/Simulator.app");
        if simulator.exists() {
            return Some((simulator, vec!["--args", "-CurrentDeviceUDID", udid]));
        }
        let hub = developer_dir.parent()?.join("Applications/DeviceHub.app");
        hub.exists().then_some((hub, Vec::new()))
    });
    let shown = window.is_some_and(|(app, rest)| {
        let app = app.to_string_lossy();
        let mut args = vec!["-a", &app];
        args.extend(rest);
        tools.run_program(OPEN, &args) == Some(0)
    });
    if !shown {
        eprint_line(format_args!(
            "{PREFIX}: warning: the simulator runs without a window, because its window could not be opened"
        ));
    }
}

fn launch(tools: &Tools<'_>, udid: &str, cli: &Cli) -> Outcome {
    let mut args = vec!["simctl", "launch", "--terminate-running-process"];
    let mut env = Vec::new();
    if cli.run.log {
        args.push("--console-pty");
        env.push((
            "SIMCTL_CHILD_OS_ACTIVITY_DT_MODE".to_owned(),
            "enable".to_owned(),
        ));
    }
    args.extend([udid, &cli.bundle_id]);
    args.extend(cli.app_args.iter().map(String::as_str));
    Ok(exit_byte(tools.xcrun_inherit_with(&args, env)))
}

#[inline]
pub fn run(tools: &Tools<'_>, cli: &Cli, env: Env<'_>) -> Outcome {
    let listing = list(tools, &["devices", "available"], "simulators")?;
    let known = simulators(&listing);
    let simulator = selected(&known, cli.run.device.as_deref())?;
    let udid = simulator.udid;
    eprint_line(format_args!(
        "{PREFIX}: using {} (iOS {}, {udid})",
        simulator.name, simulator.version
    ));
    let booted = exit_byte(tools.xcrun_inherit(&["simctl", "bootstatus", udid, "-b"]));
    if booted != 0 {
        return Ok(booted);
    }
    if !cli.run.no_install {
        let installed = install(tools, env, udid, &cli.app)?;
        if installed != 0 {
            return Ok(installed);
        }
    }
    if cli.run.no_open {
        return Ok(0);
    }
    show(tools, udid);
    launch(tools, udid, cli)
}
