use std::path::{Path, PathBuf};

use dx_apple_ops::simctl::{cli, device, run};
use dx_apple_ops::util::{Cmd, Output};
use dx_apple_ops::xcode::Tools;
use dx_apple_ops_fake::{Fake, args, env, fail, ok};
use dx_test_scratch::{tempdir, write};

const APP: &str = "com.example.ledger";
const DEVICES: &str = "== Devices ==
-- iOS 18.5 --
    iPhone 16 (6B1E0A62-37C2-4E4D-9E27-0A4C1E2F3B10) (Shutdown)
    iPhone 16 Pro (0F4B8C2D-1A3E-4F5B-8C7D-9E0F1A2B3C4D) (Booted)
-- iOS 18.10 --
    iPad Air (1111AAAA-1E2F-4A5B-8C6D-7E8F9A0B1C2D) (Shutdown)
    iPhone 16 Pro (7A8B9C0D-1E2F-4A5B-8C6D-7E8F9A0B1C2D) (Shutdown)
-- iOS 18.6 --
    iPhone 16e (2222BBBB-1E2F-4A5B-8C6D-7E8F9A0B1C2D) (Shutdown)
-- watchOS 11.5 --
    iPhone Watch (3333CCCC-1E2F-4A5B-8C6D-7E8F9A0B1C2D) (Booted)
";

const UDID: &str = "6B1E0A62-37C2-4E4D-9E27-0A4C1E2F3B10";
const BOOTED: &str = "0F4B8C2D-1A3E-4F5B-8C7D-9E0F1A2B3C4D";
const NEWEST: &str = "7A8B9C0D-1E2F-4A5B-8C6D-7E8F9A0B1C2D";

fn is_list(cmd: &Cmd) -> bool {
    cmd.args.starts_with(&args(&["simctl", "list"]))
}

fn simulator() -> Fake {
    listing(DEVICES.to_owned())
}

fn listing(devices: String) -> Fake {
    Fake::new(move |cmd| if is_list(cmd) { ok(&devices) } else { ok("") })
}

fn run_app(
    fake: &Fake,
    developer_dir: &Path,
    app: &str,
    tmp: &str,
    flags: &[&str],
) -> Result<u8, (u8, String)> {
    let tools = Tools {
        developer_dir: Some(developer_dir.to_owned()),
        runner: fake,
    };
    let mut line = args(&["--app", app, "--bundle-id", APP]);
    line.extend(args(flags));
    cli(&line)
        .and_then(|parsed| {
            parsed.map_or(Ok(0), |parsed| {
                run(&tools, &parsed, &env(&[("TMPDIR", tmp)]))
            })
        })
        .map_err(|failure| (failure.code, failure.message))
}

fn open(fake: &Fake, flags: &[&str]) -> Result<u8, (u8, String)> {
    let flags = [&["--no-install"], flags].concat();
    run_app(fake, Path::new("/x/Developer"), "/none.ipa", "", &flags)
}

fn install(fake: &Fake, app: &Path, tmp: &Path) -> Result<u8, (u8, String)> {
    run_app(
        fake,
        Path::new("/x/Developer"),
        &app.to_string_lossy(),
        &tmp.to_string_lossy(),
        &["--device", UDID, "--no-open"],
    )
}

fn launches(fake: &Fake) -> Vec<String> {
    fake.log()
        .into_iter()
        .filter(|line| !line.starts_with("simctl list"))
        .collect()
}

#[test]
fn devices_parse_by_name_and_udid() {
    assert_eq!(
        device("    iPhone 16 (6B1E0A62-37C2-4E4D-9E27-0A4C1E2F3B10) (Shutdown)"),
        Some(("iPhone 16", UDID))
    );
    assert_eq!(device("-- iOS 18.5 --"), None);
    assert_eq!(device("== Devices =="), None);
    assert_eq!(device("    iPhone 16 (not-hex!) (Shutdown)"), None);
}

#[test]
fn the_app_opens_on_the_simulator_the_flags_name() {
    let none_booted = DEVICES.replace("(Booted)", "(Shutdown)");
    let test_booted = format!(
        "{none_booted}-- iOS 26.0 --
    dx-template iPhone 16 iOS 26.0 (4444DDDD-1E2F-4A5B-8C6D-7E8F9A0B1C2D) (Booted)
    dx iPhone 16 iOS 26.0 pgid 7 (5555EEEE-1E2F-4A5B-8C6D-7E8F9A0B1C2D) (Booted)
"
    );
    for (devices, flags, udid) in [
        (DEVICES, &["--device", "iPhone 16"][..], UDID),
        (DEVICES, &["--device", NEWEST], NEWEST),
        (DEVICES, &[], BOOTED),
        (&none_booted, &[], NEWEST),
        (&test_booted, &[], NEWEST),
    ] {
        let fake = listing(devices.to_owned());
        assert_eq!(open(&fake, flags), Ok(0), "{flags:?}");
        assert_eq!(
            launches(&fake),
            [
                format!("simctl bootstatus {udid} -b"),
                format!("simctl launch --terminate-running-process {udid} {APP}"),
            ],
            "{flags:?}"
        );
    }
}

#[test]
fn an_unclear_simulator_starts_nothing_and_says_what_to_choose_from() {
    let two_booted = DEVICES.replace("(Shutdown)", "(Booted)");
    for (devices, flags, code, named) in [
        (DEVICES, &["--device", "Pixel"][..], 2, UDID),
        (DEVICES, &["--device", "iPhone Watch"], 2, "iPhone 16e"),
        (DEVICES, &["--device", "iPhone 16 Pro"], 2, NEWEST),
        (&two_booted, &[], 2, "--device"),
        ("== Devices ==", &[], 127, "no iPhone simulator"),
    ] {
        let fake = listing(devices.to_owned());
        let (got, message) = open(&fake, flags).unwrap_err();
        assert_eq!(got, code, "{message}");
        assert!(message.contains(named), "{message}");
        assert_eq!(launches(&fake), [""; 0]);
    }
}

#[test]
fn the_log_follows_the_app_and_its_own_arguments_reach_it() {
    let fake = simulator();
    assert_eq!(
        open(&fake, &["--log", "--device", UDID, "--", "--reset", "x"]),
        Ok(0)
    );
    let calls = fake.calls.borrow();
    let launch = calls.last().unwrap();
    assert_eq!(
        launch.args.join(" "),
        format!("simctl launch --terminate-running-process --console-pty {UDID} {APP} --reset x")
    );
    assert!(launch.env.contains(&(
        "SIMCTL_CHILD_OS_ACTIVITY_DT_MODE".to_owned(),
        "enable".to_owned()
    )));
}

#[test]
fn the_window_of_the_installed_xcode_shows_the_simulator() {
    for (window, arguments) in [
        (
            "Contents/Developer/Applications/Simulator.app",
            format!(" --args -CurrentDeviceUDID {BOOTED}"),
        ),
        ("Contents/Applications/DeviceHub.app", String::new()),
    ] {
        let xcode = tempdir("simctl-window");
        let app = xcode.path().join(window);
        std::fs::create_dir_all(&app).unwrap();
        let fake = simulator();
        let developer_dir = xcode.path().join("Contents/Developer");
        assert_eq!(
            run_app(&fake, &developer_dir, "/none.ipa", "", &["--no-install"]),
            Ok(0)
        );
        let shown = format!("-a {}{arguments}", app.display());
        assert!(fake.log().contains(&shown), "{:?}", fake.log());
    }
}

#[test]
fn simctl_failures_keep_their_exit_code_and_stop_the_run() {
    let broken = Fake::new(|_| fail(69, "no service"));
    let (code, message) = open(&broken, &[]).unwrap_err();
    assert_eq!(code, 69);
    assert!(message.contains("cannot list simulators: no service"));
    let root = tempdir("simctl-failures");
    write(root.path(), "Ledger.app/Info.plist", "x").unwrap();
    let app = root.path().join("Ledger.app");
    for (step, steps) in [("bootstatus", 1), ("install", 2), ("launch", 3)] {
        let fake = Fake::new(move |cmd| {
            if is_list(cmd) {
                ok(DEVICES)
            } else if cmd.args.iter().any(|arg| arg == step) {
                fail(3, "")
            } else {
                ok("")
            }
        });
        let outcome = run_app(
            &fake,
            Path::new("/x/Developer"),
            &app.to_string_lossy(),
            "",
            &[],
        );
        assert_eq!(outcome, Ok(3), "{step}");
        assert_eq!(launches(&fake).len(), steps, "{step}");
    }
}

#[test]
fn a_host_without_xcrun_fails_with_127() {
    let fake = Fake::new(|_| Output {
        code: None,
        stderr: "No such file or directory".to_owned(),
        stdout: String::new(),
    });
    let (code, message) = open(&fake, &[]).unwrap_err();
    assert_eq!(code, 127);
    assert!(message.contains("need a macOS host with Xcode"));
}

#[test]
fn help_needs_no_simulator() {
    let fake = simulator();
    assert_eq!(open(&fake, &["--help"]), Ok(0));
    assert_eq!(fake.log(), [""; 0]);
}

#[test]
fn install_passes_an_app_bundle_through() {
    let root = tempdir("simctl-app");
    write(root.path(), "Ledger.app/Info.plist", "x").unwrap();
    let app = root.path().join("Ledger.app");
    let fake = simulator();
    assert_eq!(install(&fake, &app, root.path()), Ok(0));
    assert_eq!(
        launches(&fake),
        [
            format!("simctl bootstatus {UDID} -b"),
            format!("simctl install {UDID} {}", app.display()),
        ]
    );
}

#[test]
fn install_unpacks_the_ipa_and_installs_its_app_bundle() {
    let root = tempdir("simctl-ipa");
    let ipa = root.path().join("Ledger.ipa");
    let mut writer = dx_archive::ZipWriter::new();
    writer
        .add_file("Payload/Ledger.app/Info.plist", b"plist", 0o644)
        .unwrap();
    std::fs::write(&ipa, writer.finish().unwrap()).unwrap();
    let tmp = root.path().join("tmp");
    std::fs::create_dir_all(&tmp).unwrap();
    let seen = std::rc::Rc::new(core::cell::RefCell::new(String::new()));
    let record = std::rc::Rc::clone(&seen);
    let fake = Fake::new(move |cmd| {
        if is_list(cmd) {
            return ok(DEVICES);
        }
        if cmd.args[1] != "install" {
            return ok("");
        }
        let bundle = PathBuf::from(&cmd.args[3]);
        *record.borrow_mut() = std::fs::read_to_string(bundle.join("Info.plist")).unwrap();
        ok("")
    });
    assert_eq!(install(&fake, &ipa, &tmp), Ok(0));
    assert_eq!(*seen.borrow(), "plist");
    assert_eq!(std::fs::read_dir(&tmp).unwrap().count(), 0);
}

#[test]
fn install_refuses_an_ipa_with_an_escaping_symlink() {
    let root = tempdir("simctl-escape");
    let ipa = root.path().join("Ledger.ipa");
    let mut writer = dx_archive_testing::RawZip::new();
    writer
        .add_file("Payload/Ledger.app/Info.plist", b"plist")
        .unwrap();
    writer
        .add_symlink("Payload/Ledger.app/escape", "../../../outside")
        .unwrap();
    std::fs::write(&ipa, writer.finish().unwrap()).unwrap();
    let tmp = root.path().join("tmp");
    std::fs::create_dir_all(&tmp).unwrap();
    let fake = simulator();
    let (_, message) = install(&fake, &ipa, &tmp).unwrap_err();
    assert!(message.contains("does not unpack"), "{message}");
    assert!(
        !fake
            .log()
            .iter()
            .any(|line| line.starts_with("simctl install"))
    );
}

#[test]
fn install_rejects_a_missing_or_foreign_app() {
    let root = tempdir("simctl-bad");
    write(root.path(), "notes.txt", "x").unwrap();
    let notes = root.path().join("notes.txt");
    let fake = simulator();
    let (code, _) = install(&fake, Path::new("/nope.ipa"), root.path()).unwrap_err();
    assert_eq!(code, 2);
    let (_, message) = install(&fake, &notes, root.path()).unwrap_err();
    assert_eq!(
        message,
        format!("{} is neither an .ipa nor an .app", notes.display())
    );
}
