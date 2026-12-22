use dx_apple_ops::notarize::run;
use dx_apple_ops::util::{Cmd, Output};
use dx_apple_ops::xcode::{CODESIGN, DITTO, PLUTIL, SPCTL, Tools, XCRUN};
use dx_apple_ops_fake::{Fake, args, env, fail, ok};
use dx_error::tool::{Outcome, reject, usage};
use dx_test_scratch::{tempdir, write};
use std::path::{Path, PathBuf};

const HELP: &str = "usage: bazel run <notarize> -- --app <App.app> (--keychain-profile <name> | --key <AuthKey.p8> --key-id <id> --issuer <uuid>) [--timeout <duration>]";

const PROFILE: [&str; 2] = ["--keychain-profile", "ci"];

const DETAILS: &str =
    "CodeDirectory v=20500 flags=0x10000(runtime) hashes=1\nSignature size=9000\n";

struct Setup {
    root: dx_test_scratch::TempDir,
    tmp: String,
}

fn setup(prefix: &str) -> Setup {
    let root = tempdir(prefix);
    write(root.path(), "dist/Ledger.app/Contents/Info.plist", "plist").unwrap();
    write(root.path(), "tmp/keep", "").unwrap();
    let tmp = root.path().join("tmp").to_string_lossy().into_owned();
    Setup { root, tmp }
}

fn notary(status: &'static str, details: &'static str, submit_stderr: &'static str) -> Fake {
    Fake::new(move |cmd: &Cmd| {
        let arg = |i: usize| cmd.args.get(i).cloned().unwrap_or_default();
        match cmd.program.as_str() {
            PLUTIL => match arg(1).as_str() {
                "CFBundleIdentifier" => ok("com.example.ledger\n"),
                "id" if !submit_stderr.is_empty() => fail(1, "none"),
                "id" => ok("sub-1\n"),
                "status" => ok(&format!("{status}\n")),
                _ => fail(1, ""),
            },
            CODESIGN => Output {
                code: Some(0i32),
                stderr: details.to_owned(),
                stdout: String::new(),
            },
            XCRUN if arg(0) == "notarytool" && arg(1) == "submit" => Output {
                code: Some(i32::from(!submit_stderr.is_empty())),
                stderr: submit_stderr.to_owned(),
                stdout: "{}".to_owned(),
            },
            _ => ok(""),
        }
    })
}

fn app(set: &Setup) -> PathBuf {
    set.root
        .path()
        .join("dist")
        .canonicalize()
        .expect("dist resolves")
        .join("Ledger.app")
}

fn calls(fake: &Fake) -> Vec<(String, Vec<String>)> {
    fake.calls
        .borrow()
        .iter()
        .map(|cmd| (cmd.program.clone(), cmd.args.clone()))
        .collect()
}

fn step(program: &str, args: &[&str]) -> (String, Vec<String>) {
    (
        program.to_owned(),
        args.iter().map(|&arg| arg.to_owned()).collect(),
    )
}

fn submitted(fake: &Fake, set: &Setup, auth: &[&str], timeout: &str) -> Vec<(String, Vec<String>)> {
    let app = app(set).to_string_lossy().into_owned();
    let made = calls(fake);
    let zip = made
        .iter()
        .find(|call| call.0 == DITTO)
        .and_then(|call| call.1.last().cloned())
        .expect("the app is zipped");
    let json = Path::new(&zip)
        .with_file_name("submit.json")
        .to_string_lossy()
        .into_owned();
    let log = format!("{app}.notary.json");
    let plist = format!("{app}/Contents/Info.plist");
    let mut submit = vec!["notarytool", "submit", zip.as_str()];
    submit.extend(auth);
    submit.extend(["--wait", "--timeout", timeout, "--output-format", "json"]);
    let mut fetch = vec!["notarytool", "log", "sub-1", log.as_str()];
    fetch.extend(auth);
    vec![
        step(
            PLUTIL,
            &["-extract", "CFBundleIdentifier", "raw", "-o", "-", &plist],
        ),
        step(CODESIGN, &["-dv", &app]),
        step(DITTO, &["-c", "-k", "--keepParent", &app, &zip]),
        step(XCRUN, &submit),
        step(PLUTIL, &["-extract", "id", "raw", "-o", "-", &json]),
        step(PLUTIL, &["-extract", "status", "raw", "-o", "-", &json]),
        step(XCRUN, &fetch),
    ]
}

fn stapled(set: &Setup) -> Vec<(String, Vec<String>)> {
    let app = app(set).to_string_lossy().into_owned();
    vec![
        step(XCRUN, &["stapler", "staple", &app]),
        step(XCRUN, &["stapler", "validate", &app]),
        step(SPCTL, &["--assess", "--type", "execute", "-vv", &app]),
    ]
}

fn call(set: &Setup, fake: &Fake, flags: &[&str]) -> Outcome {
    let mut all = vec!["com.example.ledger"];
    all.extend(flags);
    let tools = Tools {
        developer_dir: None,
        runner: fake,
    };
    run(
        &tools,
        &args(&all),
        &env(&[
            ("TMPDIR", &set.tmp),
            (
                "BUILD_WORKING_DIRECTORY",
                &set.root.path().to_string_lossy(),
            ),
        ]),
    )
}

#[test]
fn an_accepted_submission_is_stapled_and_assessed() {
    let set = setup("notarize-ok");
    write(set.root.path(), "AuthKey.p8", "key").unwrap();
    let key = set
        .root
        .path()
        .join("AuthKey.p8")
        .to_string_lossy()
        .into_owned();
    let key_auth = ["--key", key.as_str(), "--key-id", "K1", "--issuer", "I1"];
    let key_flags = [
        "--key",
        "AuthKey.p8",
        "--key-id",
        "K1",
        "--issuer",
        "I1",
        "--timeout",
        "5m",
    ];
    for (flags, auth, timeout) in [
        (&PROFILE[..], &PROFILE[..], "2h"),
        (&key_flags[..], &key_auth[..], "5m"),
    ] {
        let fake = notary("Accepted", DETAILS, "");
        let mut all = vec!["--app", "dist/Ledger.app"];
        all.extend(flags);
        assert_eq!(call(&set, &fake, &all), Ok(0), "{flags:?}");
        let mut expected = submitted(&fake, &set, auth, timeout);
        expected.extend(stapled(&set));
        assert_eq!(calls(&fake), expected, "{flags:?}");
    }
}

#[test]
fn a_rejected_submission_exits_with_one_and_names_the_log() {
    let set = setup("notarize-rejected");
    let fake = notary("Invalid", DETAILS, "");
    let mut flags = vec!["--app", "dist/Ledger.app"];
    flags.extend(PROFILE);
    assert_eq!(
        call(&set, &fake, &flags),
        Err(reject(format!(
            "submission sub-1 of Ledger.app is Invalid; see the notary log {}.notary.json",
            app(&set).display()
        )))
    );
    assert_eq!(calls(&fake), submitted(&fake, &set, &PROFILE, "2h"));
}

#[test]
fn a_submission_still_in_progress_exits_with_three() {
    let set = setup("notarize-progress");
    let failure = call(
        &set,
        &notary("In Progress", DETAILS, ""),
        &["--app", "dist/Ledger.app", "--keychain-profile", "ci"],
    )
    .unwrap_err();
    assert_eq!(failure.code, 3);
}

#[test]
fn an_unreachable_notary_service_exits_with_three() {
    let set = setup("notarize-offline");
    let fake = notary("", DETAILS, "NSURLErrorDomain code=-1009");
    let failure = call(
        &set,
        &fake,
        &["--app", "dist/Ledger.app", "--keychain-profile", "ci"],
    )
    .unwrap_err();
    assert_eq!(failure.code, 3);
}

#[test]
fn an_app_without_the_hardened_runtime_is_refused() {
    let set = setup("notarize-plain");
    for (details, refusal) in [
        (
            "Signature size=9000\n",
            "Ledger.app is not signed with the hardened runtime; run apple_macos_sign first",
        ),
        (
            "Signature=adhoc\n",
            "Ledger.app carries an ad hoc signature; run apple_macos_sign first",
        ),
    ] {
        let fake = notary("Accepted", details, "");
        assert_eq!(
            call(
                &set,
                &fake,
                &["--app", "dist/Ledger.app", "--keychain-profile", "ci"],
            ),
            Err(usage(refusal))
        );
    }
}

#[test]
fn credentials_must_be_given_once_and_whole() {
    let set = setup("notarize-flags");
    let fake = notary("Accepted", DETAILS, "");
    let other = set.root.path().join("dist/Other.app");
    for (flags, message) in [
        (
            vec!["--app", "dist/Ledger.app"],
            format!("pass --keychain-profile or --key with --key-id and --issuer; {HELP}"),
        ),
        (
            vec!["--app", "dist/Ledger.app", "--key", "k"],
            format!("--key, --key-id and --issuer go together; {HELP}"),
        ),
        (
            vec![
                "--app",
                "dist/Ledger.app",
                "--keychain-profile",
                "p",
                "--key-id",
                "k",
            ],
            format!(
                "pass --keychain-profile or --key with --key-id and --issuer, not both; {HELP}"
            ),
        ),
        (
            vec!["--app", "dist/Other.app", "--keychain-profile", "p"],
            format!("--app {} is not a bundle directory", other.display()),
        ),
    ] {
        assert_eq!(call(&set, &fake, &flags), Err(usage(message)), "{flags:?}");
    }
    assert!(fake.calls.borrow().is_empty());
}
