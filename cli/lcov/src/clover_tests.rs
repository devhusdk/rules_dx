use crate::{clover_to_lcov, parse_lcov};

const REPORT: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<coverage generated="1">
  <project timestamp="1">
    <package name="App">
      <file name="/w/src/B &amp; C.php">
        <class name="C" namespace="App"><metrics methods="1"/></class>
        <line num="9" type="method" name="run" count="3"/>
        <line num="10" type="stmt" count="3"/>
        <line num="12" type="stmt" count="0"/>
        <metrics loc="12"/>
      </file>
    </package>
    <file name="/w/src/A.php">
      <line num="2" type="stmt" count="1"/>
    </file>
  </project>
</coverage>"#;

#[test]
fn converts_statement_lines_in_path_order() {
    let lcov = clover_to_lcov(REPORT).expect("converts");
    assert_eq!(
        lcov,
        "SF:/w/src/A.php\nDA:2,1\nLF:1\nLH:1\nend_of_record\n\
         SF:/w/src/B & C.php\nDA:10,3\nDA:12,0\nLF:2\nLH:1\nend_of_record\n"
    );
}

#[test]
fn output_is_valid_lcov() {
    let files = parse_lcov(&clover_to_lcov(REPORT).expect("converts")).expect("parses");
    assert_eq!(files["/w/src/B & C.php"].lines[&12], 0);
}

#[test]
fn rejects_reports_without_files() {
    drop(clover_to_lcov("<coverage/>").expect_err("expected an error"));
}

#[test]
fn rejects_a_line_outside_a_file() {
    drop(
        clover_to_lcov(r#"<line num="1" type="stmt" count="1"/>"#).expect_err("expected an error"),
    );
}

#[test]
fn rejects_a_non_numeric_count() {
    let xml = r#"<file name="a.php"><line num="1" type="stmt" count="x"/></file>"#;
    drop(clover_to_lcov(xml).expect_err("expected an error"));
}

#[test]
fn decodes_numeric_character_references_in_filenames() {
    let xml = r#"<coverage><project><file name="/w/caf&#233;.php"><line num="1" type="stmt" count="1"/></file></project></coverage>"#;
    let lcov = clover_to_lcov(xml).expect("converts");
    assert!(lcov.starts_with("SF:/w/caf\u{e9}.php\n"), "{lcov}");
}

#[test]
fn keeps_a_greater_than_sign_inside_a_quoted_attribute() {
    let xml = r#"<coverage><file name="/w/a>b.php"><line num="1" type="stmt" count="1"/></file></coverage>"#;
    let lcov = clover_to_lcov(xml).expect("converts");
    assert!(lcov.starts_with("SF:/w/a>b.php\nDA:1,1\n"), "{lcov}");
}

#[test]
fn skips_tags_inside_comments() {
    let xml = r#"<coverage><!-- a > b <line num="9" type="stmt" count="1"/> --><file name="/w/a.php"><line num="1" type="stmt" count="1"/></file></coverage>"#;
    let lcov = clover_to_lcov(xml).expect("converts");
    assert_eq!(lcov, "SF:/w/a.php\nDA:1,1\nLF:1\nLH:1\nend_of_record\n");
}

#[test]
fn skips_tags_inside_cdata() {
    let xml = r#"<coverage><file name="/w/a.php"><![CDATA[ > <file name="/w/ghost.php"> ]]><line num="1" type="stmt" count="1"/></file></coverage>"#;
    let lcov = clover_to_lcov(xml).expect("converts");
    assert_eq!(lcov, "SF:/w/a.php\nDA:1,1\nLF:1\nLH:1\nend_of_record\n");
}

#[test]
fn rejects_an_unterminated_comment() {
    let xml =
        r#"<coverage><file name="/w/a.php"><line num="1" type="stmt" count="1"/></file><!-- a > b"#;
    drop(clover_to_lcov(xml).expect_err("expected an error"));
}

#[test]
fn rejects_a_line_after_an_empty_file_element() {
    let xml = r#"<coverage><project><file name="/w/a.php"/><line num="1" type="stmt" count="1"/></project></coverage>"#;
    drop(clover_to_lcov(xml).expect_err("expected an error"));
}

#[test]
fn rejects_line_number_zero() {
    let xml = r#"<file name="/w/a.php"><line num="0" type="stmt" count="1"/></file>"#;
    let error = clover_to_lcov(xml).expect_err("line 0");
    assert!(error.to_string().contains("num"), "{error}");
}

#[test]
fn rejects_a_filename_with_a_line_break() {
    let xml =
        r#"<file name="/w/a.php&#13;&#10;DA:9,9"><line num="1" type="stmt" count="1"/></file>"#;
    let error = clover_to_lcov(xml).expect_err("line break");
    assert!(error.to_string().contains("line break"), "{error}");
}
