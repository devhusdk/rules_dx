use crate::text::{plain_stderr, strip_ansi};
use std::borrow::Cow;

#[test]
fn only_control_sequences_are_removed() {
    for (text, want) in [
        ("\u{1b}[1m\u{1b}[31m/s/b.ex\u{1b}[0m", "/s/b.ex"),
        ("\u{1b}[38;5;9merror\u{1b}[0m\nnext\n", "error\nnext\n"),
        ("\r\u{1b}[1A\u{1b}[Kdone", "\rdone"),
        ("\u{1b}[Kerror: missing", "error: missing"),
        ("cut\u{1b}[31", "cut"),
        ("\u{1b}x\u{1b}[0my", "\u{1b}xy"),
        (
            "[#\u{1b}]8;;https://x.test/a\u{1b}\\Sendable\u{1b}]8;;\u{1b}\\]: no",
            "[#Sendable]: no",
        ),
        (
            "a \u{1b}]8;;https://x.test\u{7}link\u{1b}]8;;\u{7} b",
            "a link b",
        ),
    ] {
        assert_eq!(strip_ansi(text), want, "{text:?}");
    }
}

#[test]
fn redrawn_progress_and_messages_become_separate_plain_lines() {
    let stderr = b"Loading: 1 package\r\x1b[1A\x1b[K\x1b[31m\x1b[1mERROR: \x1b[0mbad \xff\n";
    assert_eq!(
        plain_stderr(stderr),
        "Loading: 1 package\nERROR: bad \u{fffd}\n"
    );
}

#[test]
fn text_without_control_sequences_is_borrowed() {
    for text in ["", "plain [1m", "\u{1b}x"] {
        assert!(
            matches!(strip_ansi(text), Cow::Borrowed(same) if same == text),
            "{text:?}"
        );
    }
}
