use core::time::Duration;
use std::env;
use std::fs::{self, File};
use std::io;
use std::net::{Ipv4Addr, TcpListener};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::thread;

use clap::Parser;
use dx_app_run::{AppRun, USAGE, parse};
use dx_error::exit_byte;
use dx_error::stdio::eprint_line;
use dx_error::tool::{Failure, Outcome, missing, reject, usage};
use dx_process_core::capture::run_captured;
use dx_process_core::lifecycle::run_command_streamed;

use crate::util::apks_in;

pub const PREFIX: &str = "dx-android-run";

const BOOT_PAUSES: u32 = 600;
const EMULATOR_PORTS: core::ops::RangeInclusive<u16> = 5554..=5682;
const PAUSE: Duration = Duration::from_secs(1);
const PROCESS_PAUSES: u32 = 10;
const TOOL_TIMEOUT: Duration = Duration::from_mins(10);

#[derive(Debug, Parser)]
#[command(
    no_binary_name = true,
    override_usage = USAGE,
    about = "Install an Android app on a device or emulator and open it"
)]
struct Cli {
    #[arg(
        long,
        value_name = "NAME",
        conflicts_with = "no_open",
        help = "Activity to open [default: the one the home screen opens]"
    )]
    activity: Option<String>,
    #[arg(long, hide = true)]
    adb: Option<String>,
    #[arg(long, hide = true)]
    apk: Option<String>,
    #[arg(long, hide = true)]
    apks: Option<PathBuf>,
    #[arg(long, hide = true)]
    app: Option<String>,
    #[arg(long, hide = true)]
    app_file: Option<PathBuf>,
    #[arg(
        long,
        conflicts_with_all = ["activity", "log", "no_install", "no_open"],
        help = "Print the device log so far and exit, without touching the app"
    )]
    dump_log: bool,
    #[arg(long, hide = true)]
    emulator: Option<String>,
    #[command(flatten)]
    run: AppRun,
}

#[derive(Clone, Debug, Default)]
pub struct Output {
    pub code: Option<i32>,
    pub stderr: String,
    pub stdout: String,
}

impl Output {
    fn text(&self) -> String {
        format!("{}{}", self.stdout, self.stderr)
    }
}

pub trait Boot {
    fn ended(&mut self) -> Option<String>;
}

pub trait Host {
    fn boot(&self, emulator: &Path, args: &[&str]) -> io::Result<Box<dyn Boot>>;
    fn capture(&self, program: &Path, args: &[&str]) -> Output;
    fn env(&self, name: &str) -> Option<String>;
    fn pause(&self);
    fn port_free(&self, port: u16) -> bool;
    fn stream(&self, program: &Path, args: &[&str]) -> io::Result<u8>;
}

#[derive(Clone, Copy, Debug)]
pub struct System;

struct Emulator {
    child: Child,
    log: PathBuf,
}

impl Boot for Emulator {
    fn ended(&mut self) -> Option<String> {
        match self.child.try_wait() {
            Ok(None) => None,
            Ok(Some(status)) => Some(format!(
                "{status}; its output is in {}:\n{}",
                self.log.display(),
                fs::read_to_string(&self.log)
                    .unwrap_or_else(|error| error.to_string())
                    .trim_end()
            )),
            Err(error) => Some(error.to_string()),
        }
    }
}

impl Host for System {
    #[inline]
    fn boot(&self, emulator: &Path, args: &[&str]) -> io::Result<Box<dyn Boot>> {
        let (output, log) = tempfile::Builder::new()
            .prefix("dx-emulator.")
            .suffix(".log")
            .tempfile()?
            .keep()
            .map_err(|error| error.error)?;
        let mut command = Command::new(emulator);
        let _: &mut Command = command
            .args(args)
            .stdin(Stdio::null())
            .stderr(File::try_clone(&output)?)
            .stdout(output);
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt as _;
            let _: &mut Command = command.process_group(0);
        }
        let child = command.spawn()?;
        Ok(Box::new(Emulator { child, log }))
    }

    #[inline]
    fn capture(&self, program: &Path, args: &[&str]) -> Output {
        match run_captured(Command::new(program).args(args), TOOL_TIMEOUT) {
            Ok(output) => Output {
                code: output.code,
                stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
                stdout: output.stdout_text(),
            },
            Err(error) => Output {
                code: None,
                stderr: error.to_string(),
                stdout: String::new(),
            },
        }
    }

    #[inline]
    fn env(&self, name: &str) -> Option<String> {
        env::var(name).ok().filter(|value| !value.is_empty())
    }

    #[inline]
    fn pause(&self) {
        thread::sleep(PAUSE);
    }

    #[inline]
    fn port_free(&self, port: u16) -> bool {
        TcpListener::bind((Ipv4Addr::LOCALHOST, port)).is_ok()
    }

    #[inline]
    fn stream(&self, program: &Path, args: &[&str]) -> io::Result<u8> {
        run_command_streamed(Command::new(program).args(args)).map(|exit| exit.byte())
    }
}

struct Device {
    serial: String,
    state: String,
}

impl Device {
    fn emulator(&self) -> bool {
        self.serial.starts_with("emulator-")
    }
}

struct Adb<'a> {
    host: &'a dyn Host,
    program: PathBuf,
}

impl Adb<'_> {
    fn ask(&self, args: &[&str]) -> Result<String, Failure> {
        let output = self.host.capture(&self.program, args);
        match output.code {
            Some(0) => Ok(output.stdout),
            code => Err(Failure {
                code: if code.is_some() { exit_byte(code) } else { 127 },
                message: format!("adb {} failed: {}", args.join(" "), output.text().trim()),
            }),
        }
    }

    fn avd_of(&self, device: &Device) -> Option<String> {
        self.ask(&["-s", &device.serial, "emu", "avd", "name"])
            .ok()?
            .lines()
            .next()
            .map(|name| name.trim().to_owned())
    }

    fn devices(&self) -> Result<Vec<Device>, Failure> {
        Ok(self
            .ask(&["devices"])?
            .lines()
            .filter_map(|line| line.trim_end().split_once('\t'))
            .map(|(serial, state)| Device {
                serial: serial.to_owned(),
                state: state.to_owned(),
            })
            .collect())
    }

    fn stream(&self, args: &[&str]) -> Outcome {
        self.host
            .stream(&self.program, args)
            .map_err(|error| missing(format!("cannot run {}: {error}", self.program.display())))
    }
}

fn sdk_tool(
    host: &dyn Host,
    pinned: Option<&str>,
    name: &str,
    package: &str,
) -> Result<Option<PathBuf>, Failure> {
    let variable = name.to_uppercase();
    let named = host
        .env(&variable)
        .or_else(|| pinned.map(str::to_owned))
        .map(PathBuf::from);
    if let Some(path) = named {
        return if path.is_file() {
            Ok(Some(path))
        } else {
            Err(missing(format!(
                "no {name} executable at {}",
                path.display()
            )))
        };
    }
    Ok(host.env("ANDROID_HOME").and_then(|sdk| {
        ["", ".exe"]
            .map(|suffix| {
                Path::new(&sdk)
                    .join(package)
                    .join(format!("{name}{suffix}"))
            })
            .into_iter()
            .find(|path| path.is_file())
    }))
}

fn await_boot(
    adb: &Adb<'_>,
    serial: &str,
    mut started: Option<Box<dyn Boot>>,
) -> Result<(), Failure> {
    for _ in 0..BOOT_PAUSES {
        let output = adb.host.capture(
            &adb.program,
            &["-s", serial, "shell", "getprop", "sys.boot_completed"],
        );
        if output.code == Some(0) && output.stdout.trim() == "1" {
            return Ok(());
        }
        if let Some(ended) = started.as_mut().and_then(|emulator| emulator.ended()) {
            return Err(reject(format!(
                "the emulator stopped before it was ready: {ended}"
            )));
        }
        adb.host.pause();
    }
    Err(reject(format!(
        "{serial} did not finish starting in {} minutes",
        BOOT_PAUSES / 60
    )))
}

struct Emulators {
    names: Vec<String>,
    program: Option<PathBuf>,
}

fn emulators(host: &dyn Host, pinned: Option<&str>) -> Result<Emulators, Failure> {
    let Some(program) = sdk_tool(host, pinned, "emulator", "emulator")? else {
        return Ok(Emulators {
            names: Vec::new(),
            program: None,
        });
    };
    let listed = host.capture(&program, &["-list-avds"]);
    if listed.code != Some(0) {
        return Err(reject(format!(
            "the emulator cannot list its virtual devices: {}",
            listed.text().trim()
        )));
    }
    let names = listed
        .stdout
        .lines()
        .map(str::trim)
        .filter(|name| !name.is_empty() && !name.contains([' ', '|']))
        .map(str::to_owned)
        .collect();
    Ok(Emulators {
        names,
        program: Some(program),
    })
}

fn boot(adb: &Adb<'_>, emulator: &Path, avd: &str, running: &[Device]) -> Result<String, Failure> {
    let port = EMULATOR_PORTS
        .step_by(2)
        .find(|&port| {
            !running
                .iter()
                .any(|device| device.serial == format!("emulator-{port}"))
                && adb.host.port_free(port)
                && adb.host.port_free(port.saturating_add(1))
        })
        .ok_or_else(|| reject("no free port for another emulator"))?;
    eprint_line(format_args!("{PREFIX}: starting the emulator {avd}"));
    let started = adb
        .host
        .boot(emulator, &["-avd", avd, "-port", &port.to_string()])
        .map_err(|error| missing(format!("cannot run {}: {error}", emulator.display())))?;
    let serial = format!("emulator-{port}");
    await_boot(adb, &serial, Some(started))?;
    Ok(serial)
}

fn online(adb: &Adb<'_>, device: &Device) -> Result<String, Failure> {
    if device.state == "unauthorized" {
        return Err(reject(format!(
            "{} does not trust this computer; accept the USB debugging prompt on its screen",
            device.serial
        )));
    }
    if device.state != "device" && !device.emulator() {
        return Err(reject(format!("{} is {}", device.serial, device.state)));
    }
    await_boot(adb, &device.serial, None)?;
    Ok(device.serial.clone())
}

fn listed<'a>(names: impl Iterator<Item = &'a str>) -> String {
    let found: Vec<&str> = names.collect();
    if found.is_empty() {
        "none".to_owned()
    } else {
        found.join(", ")
    }
}

fn named_device(
    adb: &Adb<'_>,
    pinned: Option<&str>,
    want: &str,
    running: &[Device],
) -> Result<String, Failure> {
    if let Some(device) = running.iter().find(|device| device.serial == want) {
        return online(adb, device);
    }
    if let Some(device) = running
        .iter()
        .filter(|device| device.emulator())
        .find(|device| adb.avd_of(device).as_deref() == Some(want))
    {
        return online(adb, device);
    }
    let known = emulators(adb.host, pinned)?;
    match known.program {
        Some(program) if known.names.iter().any(|name| name == want) => {
            boot(adb, &program, want, running)
        }
        _ => Err(usage(format!(
            "no device or emulator is named {want:?}; connected: {}; emulators you can start: {}",
            listed(running.iter().map(|device| device.serial.as_str())),
            listed(known.names.iter().map(String::as_str))
        ))),
    }
}

fn any_device(adb: &Adb<'_>, pinned: Option<&str>, running: &[Device]) -> Result<String, Failure> {
    let ready: Vec<&Device> = running
        .iter()
        .filter(|device| device.state == "device")
        .collect();
    match ready.as_slice() {
        [] => {}
        [device] => return online(adb, device),
        several => {
            return Err(usage(format!(
                "several devices are connected; name one with --device: {}",
                listed(several.iter().map(|device| device.serial.as_str()))
            )));
        }
    }
    if let Some(device) = running.first() {
        return online(adb, device);
    }
    let known = emulators(adb.host, pinned)?;
    match (known.program, known.names.as_slice()) {
        (Some(program), [avd]) => boot(adb, &program, avd, running),
        (Some(_), [_, ..]) => Err(usage(format!(
            "no device is connected; name the emulator to start with --device: {}",
            listed(known.names.iter().map(String::as_str))
        ))),
        (Some(_), []) => Err(missing(
            "no device is connected and there is no emulator to start; connect a device with USB debugging on, or create an emulator in Android Studio",
        )),
        (None, _) => Err(missing(
            "no device is connected; connect one with USB debugging on, or add emulator to extra_packages of the android extension so dx can start one",
        )),
    }
}

fn install(adb: &Adb<'_>, serial: &str, cli: &Cli) -> Outcome {
    if let Some(apk) = cli.apk.as_deref() {
        return adb.stream(&["-s", serial, "install", "-r", apk]);
    }
    let dir = cli
        .apks
        .as_deref()
        .ok_or_else(|| usage("--apk or --apks names the app to install"))?;
    let apks: Vec<String> = apks_in(dir)
        .iter()
        .map(|apk| apk.to_string_lossy().into_owned())
        .collect();
    if apks.is_empty() {
        return Err(reject(format!("{} holds no APK", dir.display())));
    }
    let mut args = vec!["-s", serial, "install-multiple", "-r"];
    args.extend(apks.iter().map(String::as_str));
    adb.stream(&args)
}

fn app_id(cli: &Cli) -> Result<String, Failure> {
    match (cli.app.as_ref(), cli.app_file.as_ref()) {
        (Some(app), _) => Ok(app.clone()),
        (None, Some(path)) => fs::read_to_string(path)
            .map(|text| text.trim().to_owned())
            .map_err(|error| reject(format!("cannot read {}: {error}", path.display()))),
        (None, None) => Err(usage("--app or --app-file names the application id")),
    }
}

fn component(
    adb: &Adb<'_>,
    serial: &str,
    app: &str,
    activity: Option<&str>,
) -> Result<String, Failure> {
    if let Some(named) = activity {
        return Ok(if named.contains('/') {
            named.to_owned()
        } else {
            format!("{app}/{named}")
        });
    }
    let answer = adb.ask(&[
        "-s",
        serial,
        "shell",
        "cmd",
        "package",
        "resolve-activity",
        "--brief",
        "-c",
        "android.intent.category.LAUNCHER",
        app,
    ])?;
    answer
        .lines()
        .map(str::trim)
        .rfind(|line| {
            line.strip_prefix(app)
                .is_some_and(|rest| rest.starts_with('/'))
        })
        .map(str::to_owned)
        .ok_or_else(|| {
            reject(format!(
                "{serial} has no {app} with one activity on the home screen; install it first, or name the activity with --activity"
            ))
        })
}

fn open(adb: &Adb<'_>, serial: &str, component: &str) -> Result<(), Failure> {
    let quoted = format!("'{}'", component.replace('\'', "'\\''"));
    let answer = adb.host.capture(
        &adb.program,
        &["-s", serial, "shell", "am", "start", "-n", &quoted],
    );
    let text = answer.text();
    if answer.code == Some(0) && !text.lines().any(|line| line.starts_with("Error")) {
        eprint_line(format_args!("{PREFIX}: opened {component} on {serial}"));
        return Ok(());
    }
    Err(reject(format!(
        "{serial} cannot open {component}: {}",
        text.trim()
    )))
}

fn follow_log(adb: &Adb<'_>, serial: &str, app: &str) -> Outcome {
    for _ in 0..PROCESS_PAUSES {
        let answer = adb
            .host
            .capture(&adb.program, &["-s", serial, "shell", "pidof", "-s", app]);
        let pid = answer.stdout.trim();
        if answer.code == Some(0) && !pid.is_empty() {
            return adb.stream(&["-s", serial, "logcat", &format!("--pid={pid}")]);
        }
        adb.host.pause();
    }
    Err(reject(format!(
        "{app} stopped before its log could be read; --dump-log prints the whole device log"
    )))
}

#[inline]
pub fn run(host: &dyn Host, args: &[String]) -> Outcome {
    let Some(cli) = parse::<Cli>(args)? else {
        return Ok(0);
    };
    let program = sdk_tool(host, cli.adb.as_deref(), "adb", "platform-tools")?.ok_or_else(|| {
        missing(
            "no adb: add platform-tools to extra_packages of the android extension, or set ANDROID_HOME to an Android SDK",
        )
    })?;
    let adb = Adb { host, program };
    let running = adb.devices()?;
    if cli.dump_log && running.is_empty() {
        return Err(reject(
            "no device is connected, so there is no log to print",
        ));
    }
    let pinned = cli.emulator.as_deref();
    let serial = match cli.run.device.as_deref() {
        Some(want) => named_device(&adb, pinned, want, &running)?,
        None => any_device(&adb, pinned, &running)?,
    };
    if cli.dump_log {
        return adb.stream(&["-s", &serial, "logcat", "-d"]);
    }
    if !cli.run.no_install {
        let code = install(&adb, &serial, &cli)?;
        if code != 0 {
            return Ok(code);
        }
    }
    if cli.run.no_open {
        return Ok(0);
    }
    let app = app_id(&cli)?;
    let opened = component(&adb, &serial, &app, cli.activity.as_deref())?;
    open(&adb, &serial, &opened)?;
    if cli.run.log {
        follow_log(&adb, &serial, &app)
    } else {
        Ok(0)
    }
}
