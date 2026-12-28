use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use dx_apple_ops::codesign::run;
use dx_apple_ops::signing::Identity;
use dx_apple_ops::util::{Cmd, Output};
use dx_apple_ops::xcode::{CODESIGN, DITTO, OPENSSL, PLUTIL, SECURITY, Tools};
use dx_apple_ops_fake::{Fake, args, env, fail, ok};
use dx_error::tool::{Outcome, usage};
use dx_test_scratch::{tempdir, write};

const MACHO: &[u8] = &[0xcf, 0xfa, 0xed, 0xfe, 0, 0, 0, 0];
const DETAILS: &str = "CodeDirectory v=20500 size=1 flags=0x10000(runtime) hashes=1\nAuthority=Developer ID Application: Ledger (TEAM123456)\nTeamIdentifier=TEAM123456\nTimestamp=Jan 1, 2027 at 10:00:00\n";
const SHA1: &str = "0A1B2C3D4E5F60718293A4B5C6D7E8F901234567";
const HELP: &str = "usage: bazel run <sign> -- (--certificate <identity.p12> --password-file <file> | --identity <SHA-1 or name> [--keychain <keychain>]) --out <App.app>";
const IDENTITIES: &str = "  1) 0A1B2C3D4E5F60718293A4B5C6D7E8F901234567 \"Developer ID Application: Ledger (TEAM123456)\"\n     1 valid identities found\n";

struct Setup {
    archive: String,
    out: String,
    root: dx_test_scratch::TempDir,
    tmp: String,
}

fn setup(prefix: &str) -> Setup {
    let root = tempdir(prefix);
    write(root.path(), "Ledger.zip", "PK").unwrap();
    write(root.path(), "out/keep", "").unwrap();
    write(root.path(), "tmp/keep", "").unwrap();
    let tmp = root.path().join("tmp").to_string_lossy().into_owned();
    let out = root
        .path()
        .join("out/Ledger.app")
        .to_string_lossy()
        .into_owned();
    let archive = root
        .path()
        .join("Ledger.zip")
        .to_string_lossy()
        .into_owned();
    Setup {
        archive,
        out,
        root,
        tmp,
    }
}

fn tree(target: &Path, extra: &dyn Fn(&Path)) {
    let contents = target.join("Ledger.app/Contents");
    std::fs::create_dir_all(contents.join("MacOS")).unwrap();
    std::fs::write(contents.join("Info.plist"), "plist").unwrap();
    std::fs::write(contents.join("MacOS/Ledger"), MACHO).unwrap();
    extra(&contents);
}

fn tools_fake(extra: impl Fn(&Path) + 'static, sign_error: &'static str) -> Fake {
    Fake::new(move |cmd: &Cmd| {
        let arg = |i: usize| cmd.args.get(i).cloned().unwrap_or_default();
        match cmd.program.as_str() {
            DITTO if arg(0) == "-x" => {
                tree(Path::new(&arg(3)), &extra);
                ok("")
            }
            DITTO => {
                std::fs::create_dir_all(arg(1)).unwrap();
                ok("")
            }
            PLUTIL if arg(0) == "-extract" => match arg(1).as_str() {
                "CFBundleExecutable" => ok("Ledger\n"),
                _ => fail(1, "missing"),
            },
            OPENSSL if arg(0) == "rand" => ok("aabbcc\n"),
            OPENSSL if arg(0) == "pkcs12" => {
                if let Some(at) = cmd.args.iter().position(|candidate| candidate == "-out") {
                    std::fs::write(&cmd.args[at + 1], "data").unwrap();
                }
                ok("")
            }
            OPENSSL => {
                ok("SHA1 Fingerprint=0A:1B:2C:3D:4E:5F:60:71:82:93:A4:B5:C6:D7:E8:F9:01:23:45:67\n")
            }
            SECURITY if arg(0) == "find-identity" => ok(IDENTITIES),
            CODESIGN if arg(0) == "-dvv" => Output {
                code: Some(0i32),
                stderr: DETAILS.to_owned(),
                stdout: String::new(),
            },
            CODESIGN if arg(0) == "-d" => ok(""),
            CODESIGN if !sign_error.is_empty() && arg(0) == "--force" => fail(1, sign_error),
            SECURITY | CODESIGN => ok(""),
            _ => ok("arm64\n"),
        }
    })
}

fn tools(fake: &Fake) -> Tools<'_> {
    Tools {
        developer_dir: None,
        runner: fake,
    }
}

fn call(set: &Setup, fake: &Fake, flags: &[&str]) -> Outcome {
    let mut all = vec!["com.example.ledger", set.archive.as_str(), ""];
    all.extend(flags);
    run(
        &tools(fake),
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

fn program_calls(fake: &Fake, program: &str) -> Vec<Vec<String>> {
    fake.calls
        .borrow()
        .iter()
        .filter(|item| item.program == program)
        .map(|item| item.args.clone())
        .collect()
}

fn work(fake: &Fake) -> PathBuf {
    let unpack = program_calls(fake, DITTO)
        .into_iter()
        .find(|args| args[0] == "-x")
        .expect("the archive is unpacked");
    Path::new(&unpack[3])
        .parent()
        .expect("work dir")
        .to_path_buf()
}

fn sign(keychain: &[&str], tail: &[&str], target: &Path) -> Vec<String> {
    let mut args = vec!["--force", "--options", "runtime", "--timestamp"];
    args.extend(keychain);
    args.extend(["--sign", SHA1]);
    args.extend(tail);
    let mut owned: Vec<String> = args.into_iter().map(str::to_owned).collect();
    owned.push(target.to_string_lossy().into_owned());
    owned
}

fn signs(fake: &Fake) -> Vec<Vec<String>> {
    fake.calls
        .borrow()
        .iter()
        .filter(|item| item.program == CODESIGN && item.args[0] == "--force")
        .map(|item| item.args.clone())
        .collect()
}

#[test]
fn an_identity_signs_the_app_with_the_hardened_runtime_and_writes_the_report() {
    let set = setup("sign-identity");
    let fake = tools_fake(|_| {}, "");
    let outcome = call(&set, &fake, &["--identity", "Ledger", "--out", &set.out]);
    assert_eq!(outcome, Ok(0));
    let app = work(&fake).join("unpacked/Ledger.app");
    assert_eq!(signs(&fake), [sign(&[], &[], &app)]);
    assert_eq!(
        std::fs::read_to_string(format!("{}.txt", set.out)).unwrap(),
        format!(
            "bundle_id=com.example.ledger\nteam=TEAM123456\nauthority=Developer ID Application: Ledger (TEAM123456)\ncertificate_sha1={SHA1}\ntimestamp=Jan 1, 2027 at 10:00:00\nentitlements=\narchs=arm64\nruntime=yes\n"
        )
    );
    assert_eq!(
        program_calls(&fake, SECURITY),
        [["find-identity", "-v", "-p", "codesigning"]]
    );
}

#[test]
fn a_certificate_signs_from_a_throwaway_keychain_that_is_removed() {
    let set = setup("sign-certificate");
    write(set.root.path(), "id.p12", "p12").unwrap();
    write(set.root.path(), "pass", "secret").unwrap();
    let fake = tools_fake(|_| {}, "");
    let outcome = call(
        &set,
        &fake,
        &[
            "--certificate",
            "id.p12",
            "--password-file",
            "pass",
            "--out",
            &set.out,
        ],
    );
    assert_eq!(outcome, Ok(0));
    let work = work(&fake);
    let keychain = work
        .join("signing.keychain-db")
        .to_string_lossy()
        .into_owned();
    let p12 = work.join("identity.p12").to_string_lossy().into_owned();
    let k = keychain.as_str();
    let secret = "aabbcc";
    let expected: [&[&str]; 10] = [
        &["list-keychains", "-d", "user"],
        &["create-keychain", "-p", secret, k],
        &["set-keychain-settings", k],
        &["unlock-keychain", "-p", secret, k],
        &[
            "import", &p12, "-k", k, "-f", "pkcs12", "-P", secret, "-T", CODESIGN,
        ],
        &[
            "set-key-partition-list",
            "-S",
            "apple-tool:,apple:",
            "-s",
            "-k",
            secret,
            k,
        ],
        &["list-keychains", "-d", "user", "-s", k],
        &["find-identity", "-v", "-p", "codesigning", k],
        &["list-keychains", "-d", "user", "-s"],
        &["delete-keychain", k],
    ];
    assert_eq!(program_calls(&fake, SECURITY), expected);
    assert_eq!(
        signs(&fake),
        [sign(
            &["--keychain", k],
            &[],
            &work.join("unpacked/Ledger.app")
        )]
    );
    assert!(
        !PathBuf::from(&set.tmp)
            .read_dir()
            .unwrap()
            .any(|item| item.unwrap().file_name() != "keep")
    );
}

#[test]
fn nested_code_is_signed_before_the_app_and_keeps_its_entitlements() {
    let set = setup("sign-nested");
    let fake = tools_fake(
        |contents| {
            std::fs::create_dir_all(contents.join("Frameworks/Kit.framework")).unwrap();
            std::fs::write(contents.join("Frameworks/Kit.framework/Kit"), MACHO).unwrap();
            std::fs::create_dir_all(contents.join("Helpers")).unwrap();
            std::fs::write(contents.join("Helpers/tool"), MACHO).unwrap();
        },
        "",
    );
    let outcome = call(&set, &fake, &["--identity", "Ledger", "--out", &set.out]);
    assert_eq!(outcome, Ok(0));
    let app = work(&fake).join("unpacked/Ledger.app");
    assert_eq!(
        signs(&fake),
        [
            sign(&[], &[], &app.join("Contents/Frameworks/Kit.framework")),
            sign(
                &[],
                &["--preserve-metadata=entitlements"],
                &app.join("Contents/Helpers/tool")
            ),
            sign(&[], &[], &app),
        ]
    );
}

#[test]
fn code_outside_the_signed_places_is_refused() {
    let set = setup("sign-stray");
    let fake = tools_fake(
        |contents| {
            std::fs::create_dir_all(contents.join("Resources")).unwrap();
            std::fs::write(contents.join("Resources/stray"), MACHO).unwrap();
        },
        "",
    );
    let outcome = call(&set, &fake, &["--identity", "Ledger", "--out", &set.out]);
    assert_eq!(
        outcome,
        Err(usage(
            "Ledger.app carries code at Contents/Resources/stray outside the places this launcher signs; move it into Contents/Frameworks, PlugIns, XPCServices, Helpers, MacOS, or Library/LoginItems, SystemExtensions, QuickLook or Spotlight"
        ))
    );
    assert_eq!(signs(&fake), Vec::<Vec<String>>::new());
}

#[test]
fn a_debuggable_helper_is_refused() {
    let set = setup("sign-debuggable");
    let fake = Fake::new(|cmd: &Cmd| match cmd.program.as_str() {
        CODESIGN
            if cmd.args[0] == "-d"
                && Path::new(cmd.args.last().unwrap()).file_name() == Some("tool".as_ref()) =>
        {
            ok("<key>com.apple.security.get-task-allow</key>\n<true/>")
        }
        DITTO => {
            tree(Path::new(&cmd.args[3]), &|contents| {
                std::fs::create_dir_all(contents.join("Helpers")).unwrap();
                std::fs::write(contents.join("Helpers/tool"), MACHO).unwrap();
            });
            ok("")
        }
        PLUTIL => ok("Ledger\n"),
        _ => ok(""),
    });
    assert_eq!(
        call(&set, &fake, &["--identity", "Ledger", "--out", &set.out]),
        Err(usage(
            "Contents/Helpers/tool sets entitlement 'com.apple.security.get-task-allow'; notarization rejects debuggable code"
        ))
    );
}

#[test]
fn an_ambiguous_identity_asks_for_the_sha1() {
    let set = setup("sign-ambiguous");
    let two = format!(
        "{IDENTITIES}  2) FFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFF \"Developer ID Application: Ledger Two (TEAM123456)\"\n"
    );
    let fake = Fake::new(move |cmd: &Cmd| match cmd.program.as_str() {
        SECURITY => ok(&two),
        DITTO => {
            tree(Path::new(&cmd.args[3]), &|_| {});
            ok("")
        }
        PLUTIL => ok("Ledger\n"),
        _ => ok(""),
    });
    assert_eq!(
        call(&set, &fake, &["--identity", "Ledger", "--out", &set.out]),
        Err(usage(
            "--identity Ledger matches more than one code signing identity; pass its SHA-1"
        ))
    );
}

#[test]
fn a_missing_timestamp_service_exits_with_code_three() {
    let set = setup("sign-offline");
    let fake = tools_fake(|_| {}, "The timestamp service is not available.");
    let failure = call(&set, &fake, &["--identity", "Ledger", "--out", &set.out]).unwrap_err();
    assert_eq!(failure.code, 3);
}

#[test]
fn bad_flags_are_refused_before_any_tool_runs() {
    let set = setup("sign-flags");
    let fake = tools_fake(|_| {}, "");
    let unsuffixed = set.root.path().join("out/Ledger");
    for (flags, message) in [
        (
            vec!["--identity", "x", "--certificate", "c", "--out", &set.out],
            format!("pass --identity or --certificate with --password-file, not both; {HELP}"),
        ),
        (
            vec!["--identity", "x", "--out", "out/Ledger"],
            format!("--out {} must name an .app bundle", unsuffixed.display()),
        ),
        (
            vec!["--keychain", "k.keychain", "--out", &set.out],
            format!("--keychain only goes with --identity; {HELP}"),
        ),
        (
            vec!["--nope"],
            format!("unexpected argument '--nope'; {HELP}"),
        ),
        (
            vec!["--nope=hunter2"],
            format!("unexpected argument '--nope'; {HELP}"),
        ),
        (
            vec!["--out", &set.out, "extra"],
            format!("unexpected argument 'extra'; {HELP}"),
        ),
    ] {
        assert_eq!(call(&set, &fake, &flags), Err(usage(message)), "{flags:?}");
    }
    assert!(fake.calls.borrow().is_empty());
}

#[test]
fn identity_debug_redacts_the_password() {
    let identity = Identity {
        p12: PathBuf::from("ledger.p12"),
        password: "hunter2".to_owned(),
        sha1: "ABC123".to_owned(),
    };
    assert_eq!(
        format!("{identity:?}"),
        r#"Identity { p12: "ledger.p12", password: "<redacted>", sha1: "ABC123" }"#
    );
}

#[test]
fn entitlements_that_cannot_be_read_back_stop_the_signing() {
    let set = setup("codesign-unreadable-entitlements");
    write(set.root.path(), "app.entitlements", "<dict/>").unwrap();
    let fake = tools_fake(|_| {}, "");
    let declared = set
        .root
        .path()
        .join("app.entitlements")
        .to_string_lossy()
        .into_owned();
    let mut all = vec![
        "com.example.ledger",
        set.archive.as_str(),
        declared.as_str(),
    ];
    all.extend(["--identity", SHA1, "--out", &set.out]);
    let failure = run(
        &tools(&fake),
        &args(&all),
        &env(&[
            ("TMPDIR", &set.tmp),
            (
                "BUILD_WORKING_DIRECTORY",
                &set.root.path().to_string_lossy(),
            ),
        ]),
    )
    .unwrap_err();
    assert!(
        failure.message.starts_with("cannot read the entitlements "),
        "{}",
        failure.message
    );
    assert_eq!(signs(&fake), Vec::<Vec<String>>::new());
}

fn certificate_setup(prefix: &str) -> Setup {
    let set = setup(prefix);
    write(set.root.path(), "id.p12", "p12").unwrap();
    write(set.root.path(), "pass", "hunter2pass").unwrap();
    set
}

fn certificate_call(set: &Setup, fake: &Fake) -> Outcome {
    call(
        set,
        fake,
        &[
            "--certificate",
            "id.p12",
            "--password-file",
            "pass",
            "--out",
            &set.out,
        ],
    )
}

fn hooked(hook: impl Fn(&Cmd) -> Option<Output> + 'static) -> Fake {
    let inner = tools_fake(|_| {}, "");
    Fake::new(move |cmd: &Cmd| hook(cmd).unwrap_or_else(|| (inner.handler)(cmd)))
}

fn is(cmd: &Cmd, program: &str, first: &str) -> bool {
    cmd.program == program && cmd.args.first().is_some_and(|arg| arg == first)
}

#[test]
fn a_failed_keychain_step_shows_what_security_said_without_the_secrets() {
    let set = certificate_setup("sign-import-fails");
    let fake = hooked(|cmd| {
        is(cmd, SECURITY, "import").then(|| fail(1, "security: MAC check failed for aabbcc\n"))
    });
    let failure = certificate_call(&set, &fake).unwrap_err();
    assert_eq!(failure.code, 2);
    assert!(
        failure
            .message
            .ends_with("into the signing keychain: security: MAC check failed for <redacted>"),
        "{}",
        failure.message
    );
}

#[test]
fn a_failed_tool_shows_its_stderr() {
    let set = setup("sign-verify-fails");
    let fake = hooked(|cmd| {
        is(cmd, CODESIGN, "--verify").then(|| fail(1, "a sealed resource is missing\n"))
    });
    let failure = call(&set, &fake, &["--identity", "Ledger", "--out", &set.out]).unwrap_err();
    assert_eq!(
        failure.message,
        "signed Ledger.app fails codesign --verify --deep --strict: a sealed resource is missing"
    );
}

#[test]
fn the_key_and_its_password_leave_the_disk_as_soon_as_they_are_used() {
    let set = certificate_setup("sign-secrets");
    let checked = Rc::new(Cell::new(0u8));
    let seen = Rc::clone(&checked);
    let fake = hooked(move |cmd| {
        let beside = |file: &str, name: &str| Path::new(file).with_file_name(name).exists();
        if is(cmd, SECURITY, "import") {
            assert!(!beside(&cmd.args[1], "transfer.pass"));
            assert!(!beside(&cmd.args[1], "identity.pem"));
            seen.set(seen.get() + 1);
        }
        if is(cmd, SECURITY, "find-identity") {
            let keychain = cmd.args.last().expect("keychain");
            assert!(!beside(keychain, "identity.p12"));
            seen.set(seen.get() + 1);
        }
        None
    });
    assert_eq!(certificate_call(&set, &fake), Ok(0));
    assert_eq!(checked.get(), 2);
}

#[test]
fn a_stop_signal_restores_the_search_list_and_signs_nothing() {
    for (at, changed_list) in [("unlock-keychain", false), ("find-identity", true)] {
        let set = certificate_setup("sign-stopped");
        let stop = Rc::new(Cell::new(None));
        let raise = Rc::clone(&stop);
        let mut fake = hooked(move |cmd| {
            if is(cmd, SECURITY, at) {
                raise.set(Some(15));
            }
            is(cmd, SECURITY, "list-keychains").then(|| ok("    \"/k/login.keychain-db\"\n"))
        });
        fake.stop = stop;
        let failure = certificate_call(&set, &fake).unwrap_err();
        assert_eq!(failure.code, 143);
        assert_eq!(failure.message, "stopped by signal 15");
        assert_eq!(signs(&fake), Vec::<Vec<String>>::new());
        let security = program_calls(&fake, SECURITY);
        let writes: Vec<_> = security
            .iter()
            .filter(|args| args[0] == "list-keychains" && args.iter().any(|arg| arg == "-s"))
            .collect();
        assert_eq!(writes.len(), if changed_list { 2 } else { 0 }, "{at}");
        if let Some(restored) = writes.last() {
            assert_eq!(restored[3..], ["-s", "/k/login.keychain-db"]);
        }
        assert_eq!(security.last().expect("calls")[0], "delete-keychain");
        assert!(!Path::new(&set.out).exists());
        assert_eq!(std::fs::read_dir(&set.tmp).unwrap().count(), 1);
    }
}
