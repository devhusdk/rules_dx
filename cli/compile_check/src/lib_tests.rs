use super::*;
use dx_testing::cli::strings;

#[test]
fn parse_splits_options_and_step() {
    let replay = parse(&strings(&[
        "l",
        "s",
        "--append",
        "2",
        "d",
        "--line",
        "-c",
        "--line",
        "-d e",
        "--alias",
        "a",
        "b",
        "--scratch",
        "w",
        "--",
        "x",
        "1",
    ]))
    .expect("parse");
    assert_eq!(
        replay,
        Replay {
            aliases: vec![("a".to_owned(), "b".to_owned())],
            append: Some(Append {
                dest: "d".to_owned(),
                idx: 2,
                lines: strings(&["-c", "-d e"]),
            }),
            log: "l".to_owned(),
            scratch: Some("w".to_owned()),
            status: "s".to_owned(),
            step: strings(&["x", "1"]),
        }
    );
}

#[test]
fn parse_rejects_bad_command_lines() {
    assert!(parse(&strings(&["l", "s"])).is_err(), "no step");
    assert!(parse(&strings(&["l", "s", "x"])).is_err(), "unknown option");
    assert!(
        parse(&strings(&["l", "s", "--alias", "a"])).is_err(),
        "short alias"
    );
    assert!(
        parse(&strings(&["l", "s", "--scratch"])).is_err(),
        "scratch without a directory"
    );
    assert!(
        parse(&strings(&["l", "s", "--append", "x", "d", "--"])).is_err(),
        "index is not a number"
    );
    assert!(
        parse(&strings(&["l", "s", "--line", "-c"])).is_err(),
        "no --"
    );
}

#[test]
fn parse_keeps_an_empty_step() {
    let replay = parse(&strings(&["l", "s", "--"])).expect("parse");
    assert_eq!(replay.step, Vec::<String>::new());
}

#[test]
fn appended_adds_one_line_per_flag() {
    assert_eq!(appended("-a\n-b\n\n", &strings(&["-c"])), "-a\n-b\n-c\n");
    assert_eq!(appended("-a", &[]), "-a\n");
    assert_eq!(appended("", &strings(&["-c"])), "\n-c\n");
}

#[test]
fn aliased_replaces_fixed_strings_on_every_line() {
    let aliases = vec![
        ("a.b[1]*".to_owned(), "X".to_owned()),
        (String::new(), "never".to_owned()),
        ("dir with space/x".to_owned(), "R&D".to_owned()),
    ];
    assert_eq!(
        aliased("a.b[1]* and aXb\nin dir with space/x:1", &aliases),
        "X and aXb\nin R&D:1\n"
    );
    assert_eq!(aliased("", &aliases), "");
}

#[test]
fn run_step_fails_when_no_compiler_ran() {
    let missing = run_step(&strings(&["/dx/no/such/program"])).expect_err("no such program");
    assert!(
        missing.contains("cannot run /dx/no/such/program"),
        "{missing}"
    );
    assert_eq!(run_step(&[]), Err("empty step".to_owned()));
}

#[test]
fn a_signal_or_its_shell_code_is_not_a_compiler_result() {
    assert_eq!(killed_by(Exit::Signal(9)), Some(9));
    assert_eq!(killed_by(Exit::Code(137)), Some(9));
    for code in [0, 1, 2, 127, 128, 160, 255, -1] {
        assert_eq!(killed_by(Exit::Code(code)), None, "{code}");
    }
}
