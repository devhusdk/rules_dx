use std::path::PathBuf;

use dx_apple_ops::swift::run;
use dx_apple_ops::util::Output;
use dx_apple_ops::xcode::{Tools, XCRUN};
use dx_apple_ops_fake::{Fake, args, fail, ok};

fn tools(fake: &Fake) -> Tools<'_> {
    Tools {
        developer_dir: Some(PathBuf::from("/x/Developer")),
        runner: fake,
    }
}

#[test]
fn a_tool_runs_through_xcrun_with_the_chosen_xcode_and_its_linker() {
    for tool in ["/runfiles/swift/usr/bin/swift", "llvm-profdata"] {
        let fake = Fake::new(|_| ok(""));
        let command = args(&[tool, "package", "resolve"]);
        assert_eq!(run(&tools(&fake), &command), Ok(0));
        let calls = fake.calls.borrow();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].program, XCRUN);
        assert_eq!(calls[0].args, command);
        assert_eq!(
            calls[0].env,
            [
                ("DEVELOPER_DIR".to_owned(), "/x/Developer".to_owned()),
                (
                    "COMPILER_PATH".to_owned(),
                    "/x/Developer/Toolchains/XcodeDefault.xctoolchain/usr/bin".to_owned()
                ),
            ]
        );
    }
}

#[test]
fn a_missing_tool_is_a_usage_error() {
    let fake = Fake::new(|_| ok(""));
    let failure = run(&tools(&fake), &args(&[])).unwrap_err();
    assert_eq!(failure.message, "usage: apple_ops xcrun TOOL [ARG]...");
    assert_eq!(fake.calls.borrow().len(), 0);
}

#[test]
fn swift_passes_the_exit_code_through() {
    let fake = Fake::new(|_| fail(3, ""));
    assert_eq!(run(&tools(&fake), &args(&["swift", "build"])), Ok(3));
}

#[test]
fn swift_reports_a_missing_xcrun() {
    let fake = Fake::new(|_| Output {
        code: None,
        stderr: String::new(),
        stdout: String::new(),
    });
    let failure = run(&tools(&fake), &args(&["swift"])).unwrap_err();
    assert_eq!(failure.code, 127);
    assert!(
        failure
            .message
            .starts_with(&format!("cannot start {XCRUN}"))
    );
}
