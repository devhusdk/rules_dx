use std::ffi::OsString;
use std::os::unix::ffi::OsStringExt as _;
use std::path::{Path, PathBuf};

use dx_apple_ops::spawn::run;
use dx_apple_ops::util::{Cmd, Output, Runner as _, System};
use dx_apple_ops::xcode::{Tools, XCRUN};
use dx_apple_ops_fake::{Fake, args, fail, ok};
use dx_error::tool::Outcome;

const UDID: &str = "6B1E0A62-37C2-4E4D-9E27-0A4C1E2F3B10";

const BINARY: &str = "/bazel/bin/pkg/unit_test.runfiles/_main/pkg/unit_test";

const DIRECTORY: &str = "/bazel/bin/pkg/unit_test.runfiles/_main";

const ENTER: &str = "/bazel/bin/pkg/unit_test.runfiles/rules_dx/simulator_enter";

fn devices(lines: &[&str]) -> String {
    format!("== Devices ==\n-- iOS 18.5 --\n{}\n", lines.join("\n"))
}

fn simulator(listing: String, spawn: impl Fn() -> Output + 'static) -> Fake {
    Fake::new(move |cmd| {
        if cmd.args == ["simctl", "list", "devices"] {
            ok(&listing)
        } else {
            spawn()
        }
    })
}

fn booted(spawn: impl Fn() -> Output + 'static) -> Fake {
    simulator(
        devices(&[
            "    iPhone 16 (0F4B8C2D-1A3E-4F5B-8C7D-9E0F1A2B3C4D) (Booted)",
            &format!("    dx-template iPhone 16 iOS 18.5 ({UDID}) (Booted)"),
            "    dx-template iPhone 16 iOS 18.6 (7A8B9C0D-1E2F-4A5B-8C6D-7E8F9A0B1C2D) (Booted)",
        ]),
        spawn,
    )
}

fn tools(fake: &Fake) -> Tools<'_> {
    Tools {
        developer_dir: Some(PathBuf::from("/x/Developer")),
        runner: fake,
    }
}

fn request() -> Vec<String> {
    args(&[ENTER, "18.5", "iPhone 16"])
}

fn start(
    fake: &Fake,
    request: &[String],
    vars: impl IntoIterator<Item = (OsString, OsString)>,
) -> Outcome {
    run(
        &tools(fake),
        Path::new(BINARY),
        Path::new(DIRECTORY),
        request,
        vars,
    )
}

#[test]
fn a_test_gets_its_directory_arguments_and_whole_environment_in_the_booted_template() {
    let fake = booted(|| ok(""));
    let vars = [
        ("TEST_TMPDIR", "/tmp/unit_test"),
        ("XML_OUTPUT_FILE", "/bazel/testlogs/pkg/unit_test/test.xml"),
        ("TEST_SRCDIR", "/bazel/bin/pkg/unit_test.runfiles"),
        ("RUNFILES_DIR", "/bazel/bin/pkg/unit_test.runfiles"),
        ("GREETING", "hello = world\nagain"),
        ("EMPTY", ""),
        ("PATH", ".:/usr/bin:/bin"),
    ];
    let outcome = start(
        &fake,
        &args(&[ENTER, "18.5", "iPhone 16", "--exact", "two words", ""]),
        vars.map(|(name, value)| (OsString::from(name), OsString::from(value))),
    );
    assert_eq!(outcome, Ok(0));
    let mut env = vec![("DEVELOPER_DIR".to_owned(), "/x/Developer".to_owned())];
    env.extend(
        [
            ("DYLD_INSERT_LIBRARIES", ENTER),
            ("DX_SIMULATOR_DIRECTORY", DIRECTORY),
            ("DX_SIMULATOR_PATH", ".:/usr/bin:/bin"),
            (
                "DYLD_LIBRARY_PATH",
                "/x/Developer/Platforms/iPhoneSimulator.platform/Developer/usr/lib",
            ),
            (
                "DYLD_FALLBACK_FRAMEWORK_PATH",
                "/x/Developer/Platforms/iPhoneSimulator.platform/Developer/Library/Frameworks:/x/Developer/Platforms/iPhoneSimulator.platform/Developer/Library/PrivateFrameworks",
            ),
        ]
        .into_iter()
        .chain(vars)
        .map(|(name, value)| (format!("SIMCTL_CHILD_{name}"), value.to_owned())),
    );
    assert_eq!(
        fake.calls.borrow().last(),
        Some(&Cmd {
            args: args(&[
                "simctl",
                "spawn",
                "--standalone",
                UDID,
                BINARY,
                "--exact",
                "two words",
                ""
            ]),
            env,
            program: XCRUN.to_owned(),
        })
    );
}

#[test]
fn the_exit_code_of_the_test_is_returned() {
    for code in [0u8, 1, 101, 139, 255] {
        let fake = booted(move || fail(i32::from(code), ""));
        assert_eq!(start(&fake, &request(), []), Ok(code));
    }
}

#[test]
fn a_spawn_killed_by_a_signal_fails() {
    let fake = booted(|| Output {
        code: System.inherit(&Cmd {
            args: args(&["-c", "kill -KILL $$"]),
            env: Vec::new(),
            program: "/bin/sh".to_owned(),
        }),
        ..Output::default()
    });
    let failure = start(&fake, &request(), []).unwrap_err();
    assert_eq!(failure.code, 1);
    assert!(failure.message.contains(BINARY), "{}", failure.message);
}

#[test]
fn a_test_never_runs_without_one_template() {
    let shut_down = format!("    dx-template iPhone 16 iOS 18.5 ({UDID}) (Shutdown)");
    let twin = "    dx-template iPhone 16 iOS 18.5 (0F4B8C2D-1A3E-4F5B-8C7D-9E0F1A2B3C4D) (Booted)";
    let user = "    iPhone 16 (0F4B8C2D-1A3E-4F5B-8C7D-9E0F1A2B3C4D) (Booted)";
    for (lines, wanted) in [
        (
            vec![user],
            "no simulator named \"dx-template iPhone 16 iOS 18.5\"",
        ),
        (
            vec![shut_down.as_str(), twin],
            "more than one simulator is named",
        ),
    ] {
        let fake = simulator(devices(&lines), || ok(""));
        let failure = start(&fake, &request(), []).unwrap_err();
        assert_eq!(failure.code, 2);
        assert!(failure.message.contains(wanted), "{}", failure.message);
        assert_eq!(fake.log(), ["simctl list devices"]);
    }
}

#[test]
fn a_test_runs_in_a_template_that_is_shut_down() {
    let shut_down = format!("    dx-template iPhone 16 iOS 18.5 ({UDID}) (Shutdown)");
    let fake = simulator(devices(&[&shut_down]), || ok(""));
    assert_eq!(start(&fake, &request(), []).unwrap(), 0);
    assert_eq!(fake.log().len(), 2);
}

#[test]
fn a_variable_that_is_not_utf8_is_named_instead_of_dropped() {
    let fake = booted(|| ok(""));
    let failure = start(
        &fake,
        &request(),
        [(OsString::from("RAW"), OsString::from_vec(vec![0xff]))],
    )
    .unwrap_err();
    assert_eq!(failure.code, 2);
    assert!(failure.message.contains("RAW"), "{}", failure.message);
    assert_eq!(fake.log(), Vec::<String>::new());
}

#[test]
fn a_request_names_the_entry_library_the_runtime_and_the_device_type() {
    let fake = booted(|| ok(""));
    for partial in [args(&[]), args(&[ENTER]), args(&[ENTER, "18.5"])] {
        let failure = start(&fake, &partial, []).unwrap_err();
        assert_eq!(failure.code, 2);
    }
    assert_eq!(fake.log(), Vec::<String>::new());
}
