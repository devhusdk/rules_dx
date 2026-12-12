use super::ReportError;
use super::junit_types::{JunitCase, JunitMessage};
use alloc::borrow::Cow;
use core::str;
use quick_xml::events::BytesStart;
use quick_xml::events::attributes::Attribute;

fn junit_error(detail: impl Into<String>) -> ReportError {
    ReportError::InvalidJunit {
        detail: detail.into(),
    }
}

#[inline]
pub fn parse_test_xml(
    bytes: &[u8],
    shard: u32,
    attempt: u32,
) -> Result<Vec<JunitCase>, ReportError> {
    let text = String::from_utf8_lossy(bytes);
    if !text.contains('<') {
        return Err(junit_error("test XML has no elements"));
    }
    let report = deserialize_report(&text)?;

    let mut cases: Vec<JunitCase> = Vec::new();
    for suite in &report.test_suites {
        for case in &suite.test_cases {
            if case.name.as_str().is_empty() {
                return Err(junit_error("testcase without name"));
            }
            let (failure, error, skipped) = match case.status {
                quick_junit::TestCaseStatus::Success {
                    flaky_runs: ref _flaky_runs,
                } => (None, None, None),
                quick_junit::TestCaseStatus::NonSuccess {
                    kind,
                    ref message,
                    ref description,
                    ty: ref _ty,
                    reruns: ref _reruns,
                } => {
                    let note = JunitMessage {
                        message: message.as_ref().map(|item| item.as_str().to_owned()),
                        text: description
                            .as_ref()
                            .map(|item| item.as_str().to_owned())
                            .unwrap_or_default(),
                    };
                    match kind {
                        quick_junit::NonSuccessKind::Failure => (Some(note), None, None),
                        quick_junit::NonSuccessKind::Error => (None, Some(note), None),
                    }
                }
                quick_junit::TestCaseStatus::Skipped {
                    ref message,
                    ref description,
                    ty: ref _ty,
                } => (
                    None,
                    None,
                    Some(JunitMessage {
                        message: message.as_ref().map(|item| item.as_str().to_owned()),
                        text: description
                            .as_ref()
                            .map(|item| item.as_str().to_owned())
                            .unwrap_or_default(),
                    }),
                ),
            };
            cases.push(JunitCase {
                attempt,
                classname: case.classname.as_ref().map(|ch| ch.as_str().to_owned()),
                configuration: None,
                error,
                failure,
                file: case.extra.get("file").map(|item| item.as_str().to_owned()),
                line: case
                    .extra
                    .get("line")
                    .and_then(|item| item.as_str().trim().parse().ok()),
                name: case.name.as_str().to_owned(),
                run: 0,
                shard,
                skipped,
                system_err: case
                    .system_err
                    .as_ref()
                    .map(|text_value| text_value.as_str().to_owned()),
                system_out: case
                    .system_out
                    .as_ref()
                    .map(|text_value| text_value.as_str().to_owned()),
                time: case.time.map_or(0.0f64, |item| item.as_secs_f64()),
            });
        }
    }
    Ok(cases)
}

fn deserialize_report(text: &str) -> Result<quick_junit::Report, ReportError> {
    let normalized = normalize_document(&decode_numeric_references(text));
    match quick_junit::Report::deserialize_from_str(&normalized) {
        Ok(report) => {
            if report.test_suites.is_empty() && normalized.contains("<testcase") {
                let cases = without_testsuites_root(&normalized);
                let wrapped =
                    format!("<testsuites><testsuite name=\"dx\">{cases}</testsuite></testsuites>");
                quick_junit::Report::deserialize_from_str(&wrapped)
                    .map_err(|err| junit_error(format!("malformed test XML: {err}")))
            } else {
                Ok(report)
            }
        }
        Err(first) => {
            let msg = first.to_string();
            if msg.contains("testsuites") {
                let inner = strip_leading_decl(&normalized);
                let wrapped = format!("<testsuites>{inner}</testsuites>");
                quick_junit::Report::deserialize_from_str(&wrapped)
                    .map_err(|err| junit_error(format!("malformed test XML: {err}")))
            } else {
                Err(junit_error(format!("malformed test XML: {first}")))
            }
        }
    }
}

fn decode_numeric_references(text: &str) -> Cow<'_, str> {
    if !text.contains("&#") {
        return Cow::Borrowed(text);
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some((before, tail)) = rest.split_once("<![CDATA[") {
        decode_markup(&mut out, before);
        out.push_str("<![CDATA[");
        let (cdata, after) = tail.split_once("]]>").unwrap_or((tail, ""));
        out.push_str(cdata);
        if tail.len() > cdata.len() {
            out.push_str("]]>");
        }
        rest = after;
    }
    decode_markup(&mut out, rest);
    Cow::Owned(out)
}

fn decode_markup(out: &mut String, text: &str) {
    let mut rest = text;
    while let Some((before, tail)) = rest.split_once("&#") {
        out.push_str(before);
        let decoded = tail
            .split_once(';')
            .filter(|entry| {
                let digits = &entry.0;
                digits.len() <= 8
            })
            .and_then(|(digits, after)| {
                let code = match digits.strip_prefix(['x', 'X']) {
                    Some(hex) => u32::from_str_radix(hex, 16).ok()?,
                    None => digits.parse::<u32>().ok()?,
                };
                let ch = char::from_u32(code)
                    .filter(|ch| matches!(ch, '\t' | '\n' | '\r') || *ch >= ' ')?;
                Some((ch, after))
            });
        if let Some((ch, after)) = decoded {
            match ch {
                '&' => out.push_str("&amp;"),
                '<' => out.push_str("&lt;"),
                '>' => out.push_str("&gt;"),
                '"' => out.push_str("&quot;"),
                '\'' => out.push_str("&apos;"),
                _ => out.push(ch),
            }
            rest = after;
        } else {
            out.push_str("&#");
            rest = tail;
        }
    }
    out.push_str(rest);
}

fn strip_leading_decl(text: &str) -> &str {
    let trimmed = text.trim_start();
    if trimmed.starts_with("<?xml")
        && let Some((_, after)) = trimmed.split_once("?>")
    {
        return after.trim_start();
    }
    text
}

fn without_testsuites_root(text: &str) -> &str {
    let body = strip_leading_decl(text).trim();
    body.strip_prefix("<testsuites")
        .and_then(|rest| rest.split_once('>'))
        .and_then(|(_, inner)| inner.strip_suffix("</testsuites>"))
        .unwrap_or(body)
}

fn normalize_document(text: &str) -> String {
    use quick_xml::events::Event;
    use quick_xml::reader::Reader;
    use quick_xml::writer::Writer;
    use std::io::Cursor;

    if !text.contains("timestamp")
        && !text.contains("=\"-")
        && !text.contains("='-")
        && !text.contains("<testsuite")
    {
        return text.to_owned();
    }

    let mut reader = Reader::from_str(text);
    reader.config_mut().trim_text_start = false;
    reader.config_mut().trim_text_end = false;
    reader.config_mut().expand_empty_elements = false;

    let mut writer = Writer::new(Cursor::new(Vec::with_capacity(text.len())));
    let mut changed = false;

    loop {
        match reader.read_event() {
            Ok(Event::Eof) => break,
            Ok(Event::Start(err)) => match rewrite_attributes(&err) {
                Ok(Some(elem)) => {
                    changed = true;
                    if writer.write_event(Event::Start(elem)).is_err() {
                        return text.to_owned();
                    }
                }
                Ok(None) => {
                    if writer.write_event(Event::Start(err)).is_err() {
                        return text.to_owned();
                    }
                }
                Err(()) => return text.to_owned(),
            },
            Ok(Event::Empty(err)) => match rewrite_attributes(&err) {
                Ok(Some(elem)) => {
                    changed = true;
                    if writer.write_event(Event::Empty(elem)).is_err() {
                        return text.to_owned();
                    }
                }
                Ok(None) => {
                    if writer.write_event(Event::Empty(err)).is_err() {
                        return text.to_owned();
                    }
                }
                Err(()) => return text.to_owned(),
            },
            Ok(event) => {
                if writer.write_event(event).is_err() {
                    return text.to_owned();
                }
            }
            Err(_) => return text.to_owned(),
        }
    }

    if !changed {
        return text.to_owned();
    }
    let bytes = writer.into_inner().into_inner();
    String::from_utf8(bytes).unwrap_or_else(|_| text.to_owned())
}

fn rewrite_attributes<'a>(err: &'a BytesStart<'_>) -> Result<Option<BytesStart<'static>>, ()> {
    let mut kept: Vec<Attribute<'a>> = Vec::new();
    let mut changed = false;
    let mut named = false;
    for attr in err.attributes() {
        let Attribute { key, value } = attr.map_err(drop)?;
        named |= key.as_ref() == b"name";
        if key.as_ref() == b"timestamp" {
            changed = true;
        } else if key.as_ref() == b"time" && value.starts_with(b"-") {
            changed = true;
            kept.push(Attribute {
                key,
                value: Cow::Borrowed(&b"0"[..]),
            });
        } else {
            kept.push(Attribute {
                key,
                value: escape_inner_quotes(value),
            });
        }
    }
    let unnamed_suite = err.name().as_ref() == b"testsuite" && !named;
    if !changed && !unnamed_suite {
        return Ok(None);
    }
    let name = err.name();
    let name = str::from_utf8(name.as_ref()).map_err(drop)?;
    let mut elem = BytesStart::new(name).into_owned();
    for attr in kept {
        elem.push_attribute(attr);
    }
    if unnamed_suite {
        elem.push_attribute(("name", "dx"));
    }
    Ok(Some(elem))
}

fn escape_inner_quotes(value: Cow<'_, [u8]>) -> Cow<'_, [u8]> {
    if !value.contains(&b'"') {
        return value;
    }
    let mut out = Vec::with_capacity(value.len());
    for (index, part) in value.split(|right| *right == b'"').enumerate() {
        if index > 0 {
            out.extend_from_slice(b"&quot;");
        }
        out.extend_from_slice(part);
    }
    Cow::Owned(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_document_keeps_unrelated_and_malformed_input() {
        for input in [
            "testcase timestamp",
            "testcase timestamp=",
            "testcase timestamp=unquoted",
            "testcase timestamp='unterminated",
            "testcase note='timestamp'",
            "testcase timestamp >",
            "testcase timestamp /",
            "testcase timestamp ?",
            "testcase = timestamp",
            "testcase timestamp   ",
            "<short",
            "<testcase name=\"a\" timestamp",
            "<testcase name=\"a\" timestamp='unterminated",
            "<testcase name=\"a\" time='-1'",
        ] {
            assert_eq!(normalize_document(input), input, "{input}");
        }
        assert_eq!(
            normalize_document("<testcase timestamp='ignored' name='kept'/>"),
            r#"<testcase name="kept"/>"#
        );
    }

    #[test]
    fn numeric_character_references_are_decoded() {
        let xml = b"<testsuite><testcase name=\"a\"><failure message=\"x&#10;yz\">got&#xA;want &#38;&#x3C;&#10;done</failure></testcase></testsuite>";
        let cases = parse_test_xml(xml, 0, 1).expect("parses");
        let failure = cases[0].failure.as_ref().expect("failure");
        assert_eq!(failure.text, "got\nwant &<\ndone");
        assert_eq!(failure.message.as_deref(), Some("x\nyz"));
        assert_eq!(
            decode_numeric_references("&#zz; &#1; &#x41"),
            "&#zz; &#1; &#x41"
        );
    }

    #[test]
    fn negative_duration_normalization_preserves_results() {
        let cases = parse_test_xml(
            b"<testsuite><testcase name=\"standalone\" time=\"-2\"/></testsuite>",
            2,
            3,
        )
        .expect("testcase");
        assert_eq!(cases.len(), 1);
        assert_eq!(cases[0].name, "standalone");
        for (input, expected) in [
            (
                "<testcase runtime=\"-1\" time = \"-2\"/>",
                "<testcase runtime=\"-1\" time=\"0\"/>",
            ),
            ("<testcase time='-1'/>", "<testcase time=\"0\"/>"),
            ("<testcase time=\"-1>", "<testcase time=\"-1>"),
            (
                "<testcase time other=\"x\"/>",
                "<testcase time other=\"x\"/>",
            ),
        ] {
            assert_eq!(normalize_document(input), expected, "{input}");
        }
        assert_eq!(
            strip_leading_decl("<?xml unterminated"),
            "<?xml unterminated"
        );
        for bad in [
            "<testsuite timestamp=\"unterminated",
            "<testsuite timestamp=noquote>",
            "<testsuite timestamp=\"x\" broken>",
        ] {
            assert!(parse_test_xml(bad.as_bytes(), 0, 0).is_err(), "{bad}");
        }
    }

    #[test]
    fn junit_parse_covers_happy_and_error_paths() {
        let good = r#"<?xml version="1.0"?><!-- c --><testsuite><testcase name="a" classname="c" time="1.5"><failure message="m">text</failure></testcase><testcase name="b"/><testcase name="c" time="0"><error/><system-out/><system-err/></testcase></testsuite>"#;
        let cases = parse_test_xml(good.as_bytes(), 0, 0).expect("good");
        assert_eq!(cases.len(), 3);
        let nested = r#"<testsuite><testcase name="a"><failure>text <b>bold</b> moretail</failure></testcase><testcase name="b"><error><![CDATA[blob]]></error></testcase></testsuite>"#;
        let nested_cases = parse_test_xml(nested.as_bytes(), 0, 0).expect("nested");
        assert_eq!(nested_cases.len(), 2);
        assert!(
            nested_cases[0]
                .failure
                .as_ref()
                .expect("failure")
                .text
                .contains("text")
        );
        drop(parse_test_xml(&[0xff], 0, 0).unwrap_err());
        drop(parse_test_xml(b"hello", 0, 0).unwrap_err());
        drop(parse_test_xml(b"<testcase", 0, 0).unwrap_err());
        drop(parse_test_xml(b"<testsuite><testcase/></testsuite>", 0, 0).unwrap_err());
        drop(parse_test_xml(b"<testsuite><testcase name=\"\"/></testsuite>", 0, 0).unwrap_err());
        drop(
            parse_test_xml(
                b"<testsuite><testcase name=\"a\" time=\"bogus\"/></testsuite>",
                0,
                0,
            )
            .unwrap_err(),
        );
        let negative = parse_test_xml(
            b"<testsuite><testcase name=\"a\" time=\"-1\"/></testsuite>",
            0,
            0,
        )
        .expect("negative time clamps");
        assert_eq!(negative.len(), 1);
        assert_eq!(negative[0].time, 0.0f64);
        drop(
            parse_test_xml(
                b"<testsuite><testcase name=\"a\" time=\"inf\"/></testsuite>",
                0,
                0,
            )
            .unwrap_err(),
        );
        drop(
            parse_test_xml(
                b"<testsuite><testcase name=\"a\"><failure/><failure/></testcase></testsuite>",
                0,
                0,
            )
            .unwrap_err(),
        );
        drop(
            parse_test_xml(
                b"<testsuite><testcase name=\"a\"><error/><error/></testcase></testsuite>",
                0,
                0,
            )
            .unwrap_err(),
        );
        drop(parse_test_xml(b"<testsuite><testcase name=\"a\">", 0, 0).unwrap_err());
        drop(parse_test_xml(
            b"<testsuite><testcase name=\"a\"><failure message=\"\xff\"/></testcase></testsuite>",
            0,
            0
        )
        .unwrap());
        drop(
            parse_test_xml(
                b"<testsuite><testcase name=\"a\"><failure message=\"m\">ok</failure></testcase></testsuite>",
                0, 0
            )
            .unwrap()
        );
    }

    #[test]
    fn junit_parse_rejects_multiple_main_statuses() {
        let xml = b"<testsuite><testcase name=\"a\"><error/><skipped/></testcase></testsuite>";
        drop(parse_test_xml(xml, 0, 0).unwrap_err());
    }

    #[test]
    fn junit_parse_covers_start_and_end_branches() {
        drop(
            parse_test_xml(
                b"<testsuite><testcase name=\"\"></testcase></testsuite>",
                0,
                0,
            )
            .unwrap_err(),
        );
        for bad in ["bogus", "inf", "NaN"] {
            let xml =
                format!("<testsuite><testcase name=\"a\" time=\"{bad}\"></testcase></testsuite>");
            assert!(parse_test_xml(xml.as_bytes(), 0, 0).is_err(), "{bad}");
        }
        let xml = "<testsuite><testcase name=\"a\" time=\"-1\"></testcase></testsuite>";
        let clamped = parse_test_xml(xml.as_bytes(), 0, 0).expect("negative time clamps");
        assert_eq!(clamped.len(), 1);
        assert_eq!(clamped[0].time, 0.0f64);
        for child in [
            "<failure></failure>",
            "<error></error>",
            "<skipped></skipped>",
            "<system-out>out</system-out>",
            "<system-err>err</system-err>",
            "<foo></foo>",
            "<foo/>",
        ] {
            let child_xml =
                format!("<testsuite><testcase name=\"a\">{child}</testcase></testsuite>");
            assert!(
                parse_test_xml(child_xml.as_bytes(), 0, 0).is_ok(),
                "{child}"
            );
        }
        let skipped_xml =
            "<testsuite><testcase name=\"a\"><skipped/><skipped/></testcase></testsuite>";
        drop(parse_test_xml(skipped_xml.as_bytes(), 0, 0).unwrap_err());
        for dup in ["<system-out/><system-out/>", "<system-err/><system-err/>"] {
            let dup_xml = format!("<testsuite><testcase name=\"a\">{dup}</testcase></testsuite>");
            assert!(parse_test_xml(dup_xml.as_bytes(), 0, 0).is_ok(), "{dup}");
        }
        drop(
            parse_test_xml(
                b"<testsuite><testcase name=\"a\">hello</testcase></testsuite>",
                0,
                0,
            )
            .unwrap(),
        );
        drop(
            parse_test_xml(
                b"<testsuite><testcase name=\"a\"><![CDATA[hello]]></testcase></testsuite>",
                0,
                0,
            )
            .unwrap(),
        );
        drop(parse_test_xml(
            b"<testsuite><testcase name=\"a\"><failure>&notanentity</failure></testcase></testsuite>",
            0,
            0
        )
        .unwrap_err());
        for dup in [
            "<failure></failure><failure></failure>",
            "<error></error><error></error>",
            "<skipped></skipped><skipped></skipped>",
        ] {
            let dup_xml = format!("<testsuite><testcase name=\"a\">{dup}</testcase></testsuite>");
            assert!(parse_test_xml(dup_xml.as_bytes(), 0, 0).is_err(), "{dup}");
        }
        for dup in [
            "<system-out>a</system-out><system-out>b</system-out>",
            "<system-err>a</system-err><system-err>b</system-err>",
        ] {
            let dup_xml = format!("<testsuite><testcase name=\"a\">{dup}</testcase></testsuite>");
            assert!(parse_test_xml(dup_xml.as_bytes(), 0, 0).is_ok(), "{dup}");
        }
        drop(
            parse_test_xml(
                b"<testsuite><failure></failure><testcase name=\"a\"/></testsuite>",
                0,
                0,
            )
            .unwrap(),
        );
        drop(
            parse_test_xml(
                b"<testsuite><testcase name=\"a\"></testcase></testsuite>",
                0,
                0,
            )
            .unwrap(),
        );
        drop(parse_test_xml(b"<testsuite><testcase name=\"a\"></testsuite>", 0, 0).unwrap_err());
    }

    #[test]
    fn junit_parse_reads_testcases_directly_under_testsuites() {
        let xml = r#"<?xml version="1.0" encoding="utf-8"?>
<testsuites>
  <testcase name="greetSaysHello()" status="run" result="completed" time="0.028">
  </testcase>
</testsuites>"#;
        let cases = parse_test_xml(xml.as_bytes(), 0, 0).expect("bare testcases");
        assert_eq!(cases.len(), 1);
        assert_eq!(cases[0].name, "greetSaysHello()");
    }

    #[test]
    fn junit_parse_accepts_jest_timestamp_without_timezone() {
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<testsuites name="jest tests" tests="2" failures="0" errors="0" time="0.803">
  <testsuite name="Hello.astro" errors="0" failures="0" skipped="0" timestamp="2026-09-19T21:10:02" time="0.602" tests="2">
    <testcase classname="Hello.astro parses" name="parses" time="0.005">
    </testcase>
    <testcase classname="Hello.astro reports" name="reports" time="0.002">
    </testcase>
  </testsuite>
</testsuites>"#;
        let cases = parse_test_xml(xml.as_bytes(), 0, 0).expect("jest timestamp");
        assert_eq!(cases.len(), 2);
        let tricky = r#"<testsuite name="a" timestamp="2026-09-19T21:10:02"><testcase name="a"><failure>timestamp="kept"</failure></testcase></testsuite>"#;
        let tricky_cases = parse_test_xml(tricky.as_bytes(), 0, 0).expect("tricky");
        assert!(
            tricky_cases[0]
                .failure
                .as_ref()
                .expect("failure")
                .text
                .contains("kept")
        );
    }

    #[test]
    fn junit_strip_timestamp_uses_typed_events() {
        let single = r#"<testsuite name="a" timestamp = '2026-09-19T21:10:02'><testcase name="a"/></testsuite>"#;
        let stripped = normalize_document(single);
        assert!(!stripped.contains("2026-09-19T21:10:02"));
        assert!(stripped.contains(r#"name="a""#));
        drop(parse_test_xml(single.as_bytes(), 0, 0).unwrap());

        let gt = r#"<testsuite name="a>b" timestamp="2026-09-19T21:10:02"><testcase name="a"/></testsuite>"#;
        let gt_stripped = normalize_document(gt);
        assert!(!gt_stripped.contains("2026-09-19T21:10:02"));
        assert!(gt_stripped.contains(r#"name="a>b""#));
        drop(parse_test_xml(gt.as_bytes(), 0, 0).unwrap());

        let value_lookalike = r#"<testsuite name='a timestamp="kept" b' timestamp="2026-09-19T21:10:02"><testcase name="a"/></testsuite>"#;
        let lookalike_stripped = normalize_document(value_lookalike);
        assert!(!lookalike_stripped.contains("2026-09-19T21:10:02"));
        assert!(lookalike_stripped.contains("&quot;kept&quot;"));
        drop(parse_test_xml(value_lookalike.as_bytes(), 0, 0).unwrap());

        let lookalike_name = r#"<testsuite><testcase name='a timestamp="kept" b' timestamp="2026-09-19T21:10:02"/></testsuite>"#;
        let cases = parse_test_xml(lookalike_name.as_bytes(), 0, 0).expect("lookalike name");
        assert_eq!(cases[0].name, r#"a timestamp="kept" b"#);

        let cdata_inner = r#"<testsuite timestamp="2026-09-19T21:10:02">"#;
        let cdata = r#"<testsuite name="a" timestamp="2026-09-19T21:10:02"><testcase name="a"><failure><![CDATA[<testsuite timestamp="2026-09-19T21:10:02">]]></failure></testcase></testsuite>"#;
        let cdata_stripped = normalize_document(cdata);
        assert!(cdata_stripped.contains(cdata_inner));
        let cdata_cases = parse_test_xml(cdata.as_bytes(), 0, 0).expect("cdata");
        assert!(
            cdata_cases[0]
                .failure
                .as_ref()
                .expect("failure")
                .text
                .contains("testsuite")
        );

        let comment = r#"<!-- <testsuite timestamp="2026-09-19T21:10:02"> -->"#;
        let with_comment = format!(
            r#"<testsuite name="a" timestamp="2026-09-19T21:10:02">{comment}<testcase name="a"/></testsuite>"#
        );
        let comment_stripped = normalize_document(&with_comment);
        assert!(comment_stripped.contains(comment));
        drop(parse_test_xml(with_comment.as_bytes(), 0, 0).unwrap());

        let roots = r#"<testsuites timestamp="2026-09-19T21:10:02"><testsuite><testcase name="a"/></testsuite></testsuites>"#;
        drop(parse_test_xml(roots.as_bytes(), 0, 0).unwrap());
        let case_ts =
            r#"<testsuite><testcase name="a" timestamp="2026-09-19T21:10:02"/></testsuite>"#;
        drop(parse_test_xml(case_ts.as_bytes(), 0, 0).unwrap());
    }

    #[test]
    fn invalid_utf8_in_system_out_keeps_its_cases() {
        let xml = b"<testsuite><testcase name=\"a\"><system-out>raw \xff bytes</system-out></testcase></testsuite>";
        let cases = parse_test_xml(xml, 0, 0).expect("lossy decode");
        assert_eq!(cases.len(), 1);
        assert_eq!(cases[0].name, "a");
        assert_eq!(cases[0].system_out.as_deref(), Some("raw \u{fffd} bytes"));
    }

    #[test]
    fn suite_name_fix_up_leaves_cdata_alone() {
        let body = "<testsuite> and <testsuite/>";
        for root in ["<testsuite>", "<testsuite tests=\"1\">"] {
            let xml = format!(
                "{root}<testcase name=\"a\"><failure><![CDATA[{body}]]></failure></testcase></testsuite>"
            );
            let cases = parse_test_xml(xml.as_bytes(), 0, 0).expect("unnamed suite");
            assert_eq!(cases.len(), 1, "{root}");
            assert_eq!(cases[0].failure.as_ref().expect("failure").text, body);
        }
        assert_eq!(
            normalize_document("<testsuite/>"),
            r#"<testsuite name="dx"/>"#
        );
        assert_eq!(
            normalize_document(r#"<testsuite name="s"><testcase name="a"/></testsuite>"#),
            r#"<testsuite name="s"><testcase name="a"/></testsuite>"#
        );
    }

    #[test]
    fn numeric_references_in_cdata_stay_literal() {
        let xml = "<testsuite name=\"s\"><testcase name=\"a\"><failure><![CDATA[x &#60; y]]></failure></testcase></testsuite>";
        let cases = parse_test_xml(xml.as_bytes(), 0, 0).expect("cdata");
        assert_eq!(
            cases[0].failure.as_ref().expect("failure").text,
            "x &#60; y"
        );
    }
}
