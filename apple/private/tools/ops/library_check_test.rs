use dx_apple_ops::library_check::run;
use dx_apple_ops::xcode::{Tools, XCRUN};
use dx_apple_ops_fake::{Fake, args, fail, ok};
use dx_test_scratch::tempdir;
use std::path::PathBuf;

const SIM_LOADS: &str = "libledger.a(ledger.o):
Load command 1
      cmd LC_BUILD_VERSION
  cmdsize 24
 platform 7
    minos 14.0
      sdk 18.5
libledger.a(core.o):
Load command 1
      cmd LC_BUILD_VERSION
 platform 7
    minos 17.0
";

const VERSION_MIN_LOADS: &str = "libledger.a(ledger.o):
Load command 1
      cmd LC_VERSION_MIN_IPHONEOS
  cmdsize 16
  version 10.0
      sdk 17.5
";

const SIM: [&str; 4] = ["ios_sim_arm64", "iphonesimulator", "7", "arm64"];

struct Checked {
    _root: dx_test_scratch::TempDir,
    log: Vec<String>,
    outcome: Result<u8, String>,
    report: PathBuf,
}

fn check(
    kind: &str,
    min_os: &str,
    cell: [&str; 4],
    archs: &str,
    loads: &str,
    inputs: &[&str],
) -> Checked {
    let lipo_archs = archs.to_owned();
    let otool_loads = loads.to_owned();
    let fake = Fake::new(move |cmd| {
        assert_eq!(cmd.program, XCRUN);
        match cmd.args.first().map(String::as_str) {
            Some("lipo") if lipo_archs.is_empty() => fail(1, "not a Mach-O"),
            Some("lipo") => ok(&format!("{lipo_archs}\n")),
            Some("otool") => ok(&otool_loads),
            other => panic!("unexpected {other:?}"),
        }
    });
    let root = tempdir("library-check");
    let report = root.path().join("cell.txt");
    let text = report.to_string_lossy().into_owned();
    let mut argv = vec![kind, text.as_str()];
    argv.extend_from_slice(&cell);
    argv.extend_from_slice(&[min_os, "16.4.0.16F6", "18.5"]);
    argv.extend_from_slice(inputs);
    let tools = Tools {
        developer_dir: None,
        runner: &fake,
    };
    let outcome = run(&tools, &args(&argv)).map_err(|failure| failure.message);
    Checked {
        _root: root,
        log: fake.log(),
        outcome,
        report,
    }
}

fn rejects(checked: &Checked, want: &str) {
    assert_eq!(
        checked.outcome.as_ref().err().map(String::as_str),
        Some(want)
    );
    assert!(
        !checked.report.exists(),
        "{want}: a rejected cell leaves no report"
    );
}

fn written(checked: &Checked) -> String {
    use std::fs;
    assert_eq!(checked.outcome, Ok(0));
    fs::read_to_string(&checked.report).unwrap_or_default()
}

#[test]
fn a_simulator_archive_records_its_cell() {
    let checked = check(
        "apple_ios_app",
        "17.0",
        SIM,
        "arm64",
        SIM_LOADS,
        &["/out/libledger.a"],
    );
    assert_eq!(
        written(&checked),
        "cell=ios_sim_arm64\nsdk=iphonesimulator\nsdk_version=18.5\nmin_os=17.0\nxcode=16.4.0.16F6\narchive=libledger.a arch=arm64 platform=iphonesimulator minos=17.0\n"
    );
    for call in [
        "lipo -archs /out/libledger.a",
        "otool -arch arm64 -l /out/libledger.a",
    ] {
        assert!(
            checked.log.iter().any(|item| item == call),
            "{call}: {:?}",
            checked.log
        );
    }
}

#[test]
fn wrong_library_slices_fail_without_a_report() {
    let cases = [
        (
            "x86_64",
            SIM_LOADS.to_owned(),
            "library archive libledger.a carries x86_64, want arm64 for ios_sim_arm64",
        ),
        (
            "arm64",
            SIM_LOADS.replace("platform 7\n    minos 17.0", "platform 2\n    minos 17.0"),
            "library archive libledger.a is built for iphoneos, want iphonesimulator for ios_sim_arm64",
        ),
        (
            "arm64",
            SIM_LOADS.replace("platform 7", "platform 1"),
            "library archive libledger.a is built for macosx, want iphonesimulator for ios_sim_arm64",
        ),
        (
            "arm64",
            SIM_LOADS.replace("minos 17.0", "minos 18.2"),
            "library archive libledger.a needs iOS 18.2, above the app min_os 17.0",
        ),
        (
            "arm64",
            "libledger.a(ledger.o):\n".to_owned(),
            "library archive libledger.a declares no build platform; rebuild it for iphonesimulator",
        ),
        (
            "",
            SIM_LOADS.to_owned(),
            "library archive libledger.a is not a Mach-O file: not a Mach-O",
        ),
    ];
    for (archs, loads, want) in cases {
        let checked = check(
            "apple_ios_app",
            "17.0",
            SIM,
            archs,
            &loads,
            &["/out/libledger.a"],
        );
        rejects(&checked, want);
    }
}

#[test]
fn an_imported_framework_binary_records_its_cell() {
    let checked = check(
        "apple_ios_app",
        "17.0",
        SIM,
        "x86_64 arm64",
        SIM_LOADS,
        &["/out/libledger.a", "/vendor/Share.framework/Share"],
    );
    assert_eq!(
        written(&checked),
        "cell=ios_sim_arm64\nsdk=iphonesimulator\nsdk_version=18.5\nmin_os=17.0\nxcode=16.4.0.16F6\narchive=libledger.a arch=arm64 platform=iphonesimulator minos=17.0\nframework=Share arch=arm64 platform=iphonesimulator minos=17.0\n"
    );
    for call in [
        "lipo -archs /vendor/Share.framework/Share",
        "otool -arch arm64 -l /vendor/Share.framework/Share",
    ] {
        assert!(
            checked.log.iter().any(|item| item == call),
            "{call}: {:?}",
            checked.log
        );
    }
}

#[test]
fn a_newer_framework_binary_fails_the_app_min_os() {
    let checked = check(
        "apple_ios_app",
        "17.0",
        SIM,
        "arm64",
        &SIM_LOADS.replace("minos 17.0", "minos 18.0"),
        &["/vendor/Share.framework/Share"],
    );
    rejects(
        &checked,
        "framework binary Share needs iOS 18.0, above the app min_os 17.0",
    );
}

#[test]
fn a_macos_archive_records_its_cell_and_names_macos() {
    let loads = SIM_LOADS
        .replace("platform 7", "platform 1")
        .replace("minos 17.0", "minos 14.0");
    let cell = ["macos_arm64", "macosx", "1", "arm64"];
    let mut checked = check(
        "apple_macos_app",
        "14.0",
        cell,
        "arm64",
        &loads,
        &["/out/libledger.a"],
    );
    assert!(
        written(&checked).ends_with("archive=libledger.a arch=arm64 platform=macosx minos=14.0\n")
    );

    checked = check(
        "apple_macos_app",
        "14.0",
        cell,
        "arm64",
        &loads.replace("minos 14.0", "minos 15.0"),
        &["/out/libledger.a"],
    );
    rejects(
        &checked,
        "library archive libledger.a needs macOS 15.0, above the app min_os 14.0",
    );
}

#[test]
fn version_min_archives_resolve_by_arch() {
    let device = ["ios_arm64", "iphoneos", "2", "arm64"];
    let mut checked = check(
        "apple_ios_app",
        "17.0",
        device,
        "arm64",
        VERSION_MIN_LOADS,
        &["/out/libledger.a"],
    );
    assert!(
        written(&checked)
            .ends_with("archive=libledger.a arch=arm64 platform=iphoneos minos=10.0\n")
    );

    let x86 = ["ios_sim_x86_64", "iphonesimulator", "7", "x86_64"];
    checked = check(
        "apple_ios_app",
        "17.0",
        x86,
        "x86_64",
        VERSION_MIN_LOADS,
        &["/out/libledger.a"],
    );
    assert!(
        written(&checked)
            .ends_with("archive=libledger.a arch=x86_64 platform=iphonesimulator minos=10.0\n")
    );

    checked = check(
        "apple_ios_app",
        "17.0",
        SIM,
        "arm64",
        VERSION_MIN_LOADS,
        &["/out/libledger.a"],
    );
    rejects(
        &checked,
        "library archive libledger.a is built for iphoneos, want iphonesimulator for ios_sim_arm64",
    );

    checked = check(
        "apple_ios_app",
        "17.0",
        SIM,
        "arm64",
        &VERSION_MIN_LOADS.replace("LC_VERSION_MIN_IPHONEOS", "LC_VERSION_MIN_MACOSX"),
        &["/out/libledger.a"],
    );
    rejects(
        &checked,
        "library archive libledger.a is built for macosx, want iphonesimulator for ios_sim_arm64",
    );
}

#[test]
fn a_device_cell_records_its_cell() {
    let loads = SIM_LOADS.replace("platform 7", "platform 2");
    let cell = ["ios_arm64", "iphoneos", "2", "arm64"];
    let mut checked = check(
        "apple_ios_app",
        "17.0",
        cell,
        "arm64",
        &loads,
        &["/out/libshare.a"],
    );
    assert_eq!(
        written(&checked),
        "cell=ios_arm64\nsdk=iphoneos\nsdk_version=18.5\nmin_os=17.0\nxcode=16.4.0.16F6\narchive=libshare.a arch=arm64 platform=iphoneos minos=17.0\n"
    );

    checked = check(
        "apple_ios_app",
        "17.0",
        cell,
        "arm64",
        &loads.replace("minos 17.0", "minos 18.0"),
        &["/out/libshare.a"],
    );
    rejects(
        &checked,
        "library archive libshare.a needs iOS 18.0, above the app min_os 17.0",
    );
}

#[test]
fn a_linked_program_is_checked_under_its_own_name() {
    let program = |loads: &str| check("ios_binary", "17.0", SIM, "arm64", loads, &["/out/hello.a"]);
    assert!(
        written(&program(SIM_LOADS))
            .ends_with("\nbinary=hello.a arch=arm64 platform=iphonesimulator minos=17.0\n")
    );
    for (from, to, want) in [
        (
            "minos 17.0",
            "minos 18.5",
            "binary hello.a needs iOS 18.5, above the binary min_os 17.0",
        ),
        (
            "platform 7",
            "platform 2",
            "binary hello.a is built for iphoneos, want iphonesimulator for ios_sim_arm64",
        ),
    ] {
        rejects(&program(&SIM_LOADS.replace(from, to)), want);
    }
}

#[test]
fn a_broken_tool_is_not_blamed_on_the_library() {
    let root = tempdir("library-broken");
    dx_test_scratch::write(root.path(), "libledger.a", "!<arch>\n").unwrap();
    let archive = root
        .path()
        .join("libledger.a")
        .to_string_lossy()
        .into_owned();
    let report = root.path().join("cell.txt").to_string_lossy().into_owned();
    for (broken, code, want) in [
        (
            "lipo",
            Some(1),
            "cannot read the architectures of library archive libledger.a: license not accepted",
        ),
        (
            "lipo",
            None,
            "cannot run xcrun lipo on library archive libledger.a: license not accepted",
        ),
        (
            "otool",
            Some(1),
            "cannot read the load commands of library archive libledger.a: license not accepted",
        ),
    ] {
        let fake = Fake::new(move |cmd| {
            let tool = cmd.args.first().map(String::as_str);
            if tool == Some(broken) {
                dx_apple_ops::util::Output {
                    code,
                    ..fail(1, "license not accepted\n")
                }
            } else {
                ok("arm64\n")
            }
        });
        let tools = Tools {
            developer_dir: None,
            runner: &fake,
        };
        let mut argv = vec!["apple_ios_app", report.as_str()];
        argv.extend_from_slice(&SIM);
        argv.extend_from_slice(&["17.0", "16.4.0.16F6", "18.5", &archive]);
        let failure = run(&tools, &args(&argv)).unwrap_err();
        assert_eq!(failure.message, want);
        assert_eq!(failure.code, if code.is_none() { 127 } else { 1 });
    }
}
