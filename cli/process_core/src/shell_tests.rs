use super::{join, powershell_only, quote, windows_word, word};

#[test]
fn quote_survives_spaces_and_quotes() {
    assert_eq!(quote("/a b/c"), "'/a b/c'");
    assert_eq!(quote("it's"), "'it'\\''s'");
    assert_eq!(quote("plain"), "'plain'");
}

#[test]
fn word_matches_the_allowlist() {
    assert_eq!(word("50%,core"), "50%,core");
    assert_eq!(word("tag:v1,x=y@z+w"), "tag:v1,x=y@z+w");
    assert_eq!(word("my repo"), "'my repo'");
    assert_eq!(word("a$b"), "'a$b'");
    assert_eq!(word(""), "''");
}

#[test]
fn a_windows_word_reads_the_same_in_cmd_and_powershell() {
    for (word, expected) in [
        ("my-app", "my-app"),
        ("my app", "\"my app\""),
        ("it's", "\"it's\""),
        ("a&b", "\"a&b\""),
        ("@dx", "\"@dx\""),
        ("", "\"\""),
        ("it\u{2019}s", "\"it\u{2019}s\""),
        (r"C:\work", r"C:\work"),
        (r"C:\my work", "\"C:\\my work\""),
        (r"C:\my work\", "\"C:\\my work\\\\\""),
    ] {
        assert_eq!(windows_word(word), expected, "{word}");
    }
}

#[test]
fn a_word_that_double_quotes_cannot_hold_is_literal_in_powershell() {
    for (word, expected) in [
        (r"C:\%NAME%", r"'C:\%NAME%'"),
        (r"C:\$x", r"'C:\$x'"),
        (r"C:\$(cmd)", r"'C:\$(cmd)'"),
        (r"C:\`cmd`\", r"'C:\`cmd`\\'"),
        ("it's $x", "'it''s $x'"),
        ("it\u{2019}s $x", "'it\u{2019}\u{2019}s $x'"),
        ("a\u{201d}; b", "'a\u{201d}; b'"),
    ] {
        assert!(powershell_only(word), "{word}");
        assert_eq!(windows_word(word), expected, "{word}");
    }
    for word in ["my app", "it's", r"C:\my work\", "a&b"] {
        assert!(!powershell_only(word), "{word}");
    }
}

#[test]
fn a_posix_word_never_expands() {
    for (text, expected) in [
        ("/a/%NAME%", "/a/%NAME%"),
        ("/a/$x", "'/a/$x'"),
        ("/a/$(cmd)", "'/a/$(cmd)'"),
        ("/a/`cmd`", "'/a/`cmd`'"),
    ] {
        assert_eq!(word(text), expected);
    }
}

#[test]
fn join_quotes_each_word() {
    let words = ["a".to_owned(), "b c".to_owned()];
    assert_eq!(join(&words), "a 'b c'");
}
