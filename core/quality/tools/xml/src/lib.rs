//! XML well-formedness checker behind `quality_xml`.
#![deny(clippy::indexing_slicing, clippy::string_slice)]

use std::borrow::Cow;
use std::collections::BTreeSet;

use quick_xml::errors::Error as XmlError;
use quick_xml::events::{BytesStart, Event};
use quick_xml::name::ResolveResult;
use quick_xml::reader::NsReader;
use serde::{Deserialize, Serialize};

/// Rule ids this checker reports.
pub const RULES: &[&str] = &["encoding", "namespace", "syntax"];

const USAGE: &str = "usage: quality_xml FILE...";

const PREDEFINED: &[&str] = &["amp", "apos", "gt", "lt", "quot"];

/// One well-formedness error, as `quality_xml` prints it on one JSON line.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct XmlFinding {
    /// One-based column of the error.
    pub column: u64,
    /// One-based line of the error.
    pub line: u64,
    /// Human-readable description of the error.
    pub message: String,
    /// The file the error was found in.
    pub path: String,
    /// The rule that reported the error.
    pub rule: String,
}

/// A well-formedness error located in a document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problem {
    /// One-based column of the error.
    pub column: u64,
    /// One-based line of the error.
    pub line: u64,
    /// Human-readable description of the error.
    pub message: String,
    /// The rule that reported the error.
    pub rule: &'static str,
}

struct Located {
    message: String,
    offset: usize,
    rule: &'static str,
}

/// The general entities a document may reference beyond the predefined five.
#[derive(Default)]
struct Entities {
    declared: BTreeSet<String>,
    open: bool,
}

impl Entities {
    fn from_doctype(content: &str) -> Self {
        let mut entities = Self::default();
        let (head, subset) = match (content.find('['), content.rfind(']')) {
            (Some(open), Some(close)) if open < close => (
                content.get(..open).unwrap_or(""),
                content.get(open + 1..close).unwrap_or(""),
            ),
            _ => (content, ""),
        };
        let mut words = head.split_whitespace().skip(1);
        if words
            .next()
            .is_some_and(|word| word == "SYSTEM" || word == "PUBLIC")
        {
            entities.open = true;
        }
        for decl in subset.split("<!ENTITY").skip(1) {
            let trimmed = decl.trim_start();
            if trimmed.starts_with('%') {
                continue;
            }
            let name: String = trimmed.chars().take_while(|ch| is_name_char(*ch)).collect();
            let _unused = entities.declared.insert(name);
        }
        if parameter_reference(subset) {
            entities.open = true;
        }
        entities
    }

    fn reference_error(&self, name: &str) -> Option<String> {
        if let Some(number) = name.strip_prefix('#') {
            let value = match number.strip_prefix('x') {
                Some(hex) if !hex.is_empty() && hex.chars().all(|ch| ch.is_ascii_hexdigit()) => {
                    u32::from_str_radix(hex, 16).ok()
                }
                None if !number.is_empty() && number.chars().all(|ch| ch.is_ascii_digit()) => {
                    number.parse().ok()
                }
                _ => None,
            };
            return match value.and_then(char::from_u32) {
                Some(ch) if is_xml_char(ch) => None,
                _ => Some(format!("invalid character reference &{name};")),
            };
        }
        if !is_name(name) {
            return Some(format!("invalid entity reference &{name};"));
        }
        if PREDEFINED.contains(&name) || self.open || self.declared.contains(name) {
            return None;
        }
        Some(format!("entity '{name}' is not defined"))
    }

    fn value_error(&self, value: &str) -> Option<String> {
        if value.contains('<') {
            return Some("'<' is not allowed in an attribute value".to_owned());
        }
        let mut rest = value;
        while let Some(at) = rest.find('&') {
            let tail = rest.get(at + 1..).unwrap_or("");
            let Some(end) = tail.find(';') else {
                return Some("'&' starts an unterminated reference".to_owned());
            };
            if let Some(message) = self.reference_error(tail.get(..end).unwrap_or("")) {
                return Some(message);
            }
            rest = tail.get(end + 1..).unwrap_or("");
        }
        None
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Root {
    After,
    Before,
    Inside,
}

struct Walk {
    doctype: bool,
    entities: Entities,
    open: Vec<String>,
    root: Root,
}
impl Walk {
    fn element(
        &mut self,
        reader: &NsReader<&[u8]>,
        tag: &BytesStart<'_>,
        offset: usize,
    ) -> Result<String, Located> {
        let name = String::from_utf8_lossy(tag.name().as_ref()).into_owned();
        if self.root == Root::After {
            return Err(syntax(offset, "extra content at the end of the document"));
        }
        if !is_name(&name) {
            return Err(syntax(offset, format!("invalid element name {name:?}")));
        }
        if let ResolveResult::Unknown(prefix) = reader.resolver().resolve_element(tag.name()).0 {
            return Err(Located {
                message: format!(
                    "namespace prefix {} on {name} is not defined",
                    String::from_utf8_lossy(&prefix)
                ),
                offset,
                rule: "namespace",
            });
        }
        for attribute in tag.attributes() {
            let attribute = attribute.map_err(|why| syntax(offset, why.to_string()))?;
            let key = String::from_utf8_lossy(attribute.key.as_ref()).into_owned();
            if !is_name(&key) {
                return Err(syntax(
                    offset,
                    format!("invalid attribute name {key:?} on {name}"),
                ));
            }
            if let ResolveResult::Unknown(prefix) =
                reader.resolver().resolve_attribute(attribute.key).0
            {
                return Err(Located {
                    message: format!(
                        "namespace prefix {} for {key} on {name} is not defined",
                        String::from_utf8_lossy(&prefix)
                    ),
                    offset,
                    rule: "namespace",
                });
            }
            let value = String::from_utf8_lossy(&attribute.value);
            if let Some(message) = self.entities.value_error(&value) {
                return Err(syntax(
                    offset,
                    format!("attribute {key} on {name}: {message}"),
                ));
            }
        }
        self.root = Root::Inside;
        Ok(name)
    }

    fn event(
        &mut self,
        reader: &NsReader<&[u8]>,
        event: Event<'_>,
        offset: usize,
    ) -> Result<bool, Located> {
        match event {
            Event::Decl(_) if offset != 0 => {
                return Err(syntax(
                    offset,
                    "the XML declaration must start the document",
                ));
            }
            Event::Decl(_) | Event::Comment(_) => {}
            Event::DocType(content) => {
                if self.doctype || self.root != Root::Before {
                    return Err(syntax(
                        offset,
                        "a document type declaration must come once, before the root element",
                    ));
                }
                self.doctype = true;
                self.entities = Entities::from_doctype(&String::from_utf8_lossy(&content));
            }
            Event::Start(tag) => {
                let name = self.element(reader, &tag, offset)?;
                self.open.push(name);
            }
            Event::Empty(tag) => {
                let _unused = self.element(reader, &tag, offset)?;
                if self.open.is_empty() {
                    self.root = Root::After;
                }
            }
            Event::End(_) => {
                let _unused = self.open.pop();
                if self.open.is_empty() {
                    self.root = Root::After;
                }
            }
            Event::Text(bytes) => {
                let text = String::from_utf8_lossy(&bytes);
                if self.open.is_empty()
                    && !text
                        .chars()
                        .all(|ch| matches!(ch, ' ' | '\t' | '\n' | '\r'))
                {
                    return Err(syntax(offset, "text outside the root element"));
                }
                if let Some(at) = text.find("]]>") {
                    return Err(syntax(offset + at, "']]>' is not allowed in text"));
                }
            }
            Event::CData(_) => {
                if self.open.is_empty() {
                    return Err(syntax(offset, "CDATA outside the root element"));
                }
            }
            Event::GeneralRef(reference) => {
                if self.open.is_empty() {
                    return Err(syntax(offset, "reference outside the root element"));
                }
                let name = String::from_utf8_lossy(&reference);
                if let Some(message) = self.entities.reference_error(&name) {
                    return Err(syntax(offset, message));
                }
            }
            Event::PI(pi) => {
                let target = String::from_utf8_lossy(pi.target());
                if !is_name(&target) || target.eq_ignore_ascii_case("xml") {
                    return Err(syntax(
                        offset,
                        format!("invalid processing instruction target {target:?}"),
                    ));
                }
            }
            Event::Eof => {
                if let Some(name) = self.open.last() {
                    return Err(syntax(offset, format!("end of document inside <{name}>")));
                }
                if self.root == Root::Before {
                    return Err(syntax(offset, "the document has no root element"));
                }
                return Ok(false);
            }
        }
        Ok(true)
    }
}

fn syntax(offset: usize, message: impl Into<String>) -> Located {
    Located {
        message: message.into(),
        offset,
        rule: "syntax",
    }
}

/// Returns the first well-formedness error in an XML document, or `None` when it is well-formed.
#[must_use]
pub fn check(bytes: &[u8]) -> Option<Problem> {
    let text = match decode(bytes) {
        Ok(text) => text,
        Err(message) => {
            return Some(Problem {
                column: 1,
                line: 1,
                message,
                rule: "encoding",
            });
        }
    };
    let found = illegal_char(&text).or_else(|| parse(&text))?;
    let (line, column) = line_column(&text, found.offset);
    Some(Problem {
        column,
        line,
        message: found.message,
        rule: found.rule,
    })
}

/// Runs `quality_xml FILE...`: one JSON line per broken file on stdout, exit 0; 2 on a usage or read error.
pub fn run_cli(
    args: &[String],
    read: &dyn Fn(&str) -> std::io::Result<Vec<u8>>,
    out: &mut dyn FnMut(&str),
    err: &mut dyn FnMut(&str),
) -> i32 {
    if args.is_empty() {
        err(USAGE);
        return 2;
    }
    if let Some(flag) = args.iter().find(|arg| arg.starts_with("--")) {
        err(&format!("unknown flag {flag:?}; {USAGE}"));
        return 2;
    }
    for path in args {
        let bytes = match read(path) {
            Ok(bytes) => bytes,
            Err(why) => {
                err(&format!("{path}: {why}"));
                return 2;
            }
        };
        let Some(problem) = check(&bytes) else {
            continue;
        };
        let finding = XmlFinding {
            column: problem.column,
            line: problem.line,
            message: problem.message,
            path: path.clone(),
            rule: problem.rule.to_owned(),
        };
        match serde_json::to_string(&finding) {
            Ok(line) => out(&line),
            Err(why) => {
                err(&format!("{path}: {why}"));
                return 2;
            }
        }
    }
    0
}

// LCOV_EXCL_START - reason: process shim, issue: 2321
/// Runs the checker over the process arguments and returns its exit code.
#[must_use]
pub fn run_process(args: &[String]) -> i32 {
    use std::io::Write as _;
    let mut out = std::io::stdout().lock();
    let mut failed = false;
    let code = run_cli(
        args,
        &|path| std::fs::read(path),
        &mut |line| failed |= writeln!(out, "{line}").is_err(),
        &mut |line| eprintln!("{line}"),
    );
    if failed || out.flush().is_err() {
        return 2;
    }
    code
}

// LCOV_EXCL_STOP - reason: end process shim, issue: 2321

fn decode(bytes: &[u8]) -> Result<Cow<'_, str>, String> {
    if let Some(rest) = bytes.strip_prefix(b"\xEF\xBB\xBF") {
        return utf8(rest);
    }
    if let Some(rest) = bytes.strip_prefix(b"\xFF\xFE") {
        return utf16(rest, u16::from_le_bytes);
    }
    if let Some(rest) = bytes.strip_prefix(b"\xFE\xFF") {
        return utf16(rest, u16::from_be_bytes);
    }
    let Some(label) = declared_encoding(bytes) else {
        return utf8(bytes);
    };
    match label.to_ascii_lowercase().as_str() {
        "utf-8" | "utf8" => utf8(bytes),
        "iso-8859-1" | "iso8859-1" | "iso_8859-1" | "latin1" | "latin-1" | "l1" => {
            Ok(Cow::Owned(bytes.iter().copied().map(char::from).collect()))
        }
        "us-ascii" | "ascii" => match bytes.iter().position(|byte| !byte.is_ascii()) {
            None => utf8(bytes),
            Some(at) => Err(format!("byte {at} is not US-ASCII")),
        },
        "utf-16" | "utf-16le" | "utf-16be" => {
            Err(format!("encoding {label:?} needs a byte order mark"))
        }
        _ => Err(format!(
            "unsupported encoding {label:?}; use UTF-8, UTF-16 or ISO-8859-1"
        )),
    }
}

fn utf8(bytes: &[u8]) -> Result<Cow<'_, str>, String> {
    core::str::from_utf8(bytes)
        .map(Cow::Borrowed)
        .map_err(|why| format!("not UTF-8: {why}"))
}

fn utf16(bytes: &[u8], unit: fn([u8; 2]) -> u16) -> Result<Cow<'_, str>, String> {
    let (pairs, rest) = bytes.as_chunks::<2>();
    if !rest.is_empty() {
        return Err("UTF-16 text has an odd number of bytes".to_owned());
    }
    let units = pairs.iter().copied().map(unit);
    char::decode_utf16(units)
        .collect::<Result<String, _>>()
        .map(Cow::Owned)
        .map_err(|why| format!("not UTF-16: {why}"))
}

fn declared_encoding(bytes: &[u8]) -> Option<String> {
    let head = bytes.strip_prefix(b"<?xml")?;
    let end = head.windows(2).position(|pair| pair == b"?>")?;
    let decl = core::str::from_utf8(head.get(..end)?).ok()?;
    let after_name = decl.split_once("encoding")?.1.trim_start();
    let after_eq = after_name.strip_prefix('=')?.trim_start();
    let quote = after_eq
        .chars()
        .next()
        .filter(|ch| *ch == '"' || *ch == '\'')?;
    let value = after_eq.get(1..)?;
    Some(value.get(..value.find(quote)?)?.to_owned())
}

fn is_xml_char(ch: char) -> bool {
    matches!(ch, '\t' | '\n' | '\r' | '\u{20}'..='\u{FFFD}' | '\u{10000}'..='\u{10FFFF}')
}

fn illegal_char(text: &str) -> Option<Located> {
    let (offset, illegal) = text.char_indices().find(|&(_, ch)| !is_xml_char(ch))?;
    Some(syntax(
        offset,
        format!(
            "character U+{:04X} is not allowed in XML",
            u32::from(illegal)
        ),
    ))
}

fn is_name_start(ch: char) -> bool {
    matches!(ch,
        ':' | 'A'..='Z' | '_' | 'a'..='z'
        | '\u{C0}'..='\u{D6}' | '\u{D8}'..='\u{F6}' | '\u{F8}'..='\u{2FF}'
        | '\u{370}'..='\u{37D}' | '\u{37F}'..='\u{1FFF}' | '\u{200C}'..='\u{200D}'
        | '\u{2070}'..='\u{218F}' | '\u{2C00}'..='\u{2FEF}' | '\u{3001}'..='\u{D7FF}'
        | '\u{F900}'..='\u{FDCF}' | '\u{FDF0}'..='\u{FFFD}' | '\u{10000}'..='\u{EFFFF}')
}

fn is_name_char(ch: char) -> bool {
    is_name_start(ch)
        || matches!(ch, '-' | '.' | '0'..='9' | '\u{B7}' | '\u{300}'..='\u{36F}' | '\u{203F}'..='\u{2040}')
}

fn is_name(name: &str) -> bool {
    let mut chars = name.chars();
    chars.next().is_some_and(is_name_start) && chars.all(is_name_char)
}

fn parameter_reference(subset: &str) -> bool {
    subset.match_indices('%').any(|(at, _)| {
        let tail = subset.get(at + 1..).unwrap_or("");
        let name: String = tail.chars().take_while(|ch| is_name_char(*ch)).collect();
        is_name(&name)
            && tail
                .get(name.len()..)
                .is_some_and(|rest| rest.starts_with(';'))
    })
}

fn parse(text: &str) -> Option<Located> {
    let mut reader = NsReader::from_str(text);
    reader.config_mut().check_comments = true;
    let mut walk = Walk {
        doctype: false,
        entities: Entities::default(),
        open: Vec::new(),
        root: Root::Before,
    };
    loop {
        let offset = position(reader.buffer_position());
        let event = match reader.read_resolved_event() {
            Ok((_, event)) => event,
            Err(why) => return Some(reader_error(&why, position(reader.error_position()))),
        };
        match walk.event(&reader, event, offset) {
            Ok(true) => {}
            Ok(false) => return None,
            Err(found) => return Some(found),
        }
    }
}

fn position(offset: u64) -> usize {
    usize::try_from(offset).unwrap_or(usize::MAX)
}

fn reader_error(error: &XmlError, offset: usize) -> Located {
    Located {
        message: error.to_string(),
        offset,
        rule: if matches!(error, XmlError::Namespace(_)) {
            "namespace"
        } else {
            "syntax"
        },
    }
}

fn line_column(text: &str, offset: usize) -> (u64, u64) {
    let mut end = offset.min(text.len());
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    let before = text.get(..end).unwrap_or("");
    let line_start = before.rfind('\n').map_or(0, |at| at + 1);
    let line = before.matches('\n').count() + 1;
    let column = before.get(line_start..).unwrap_or("").chars().count() + 1;
    (
        u64::try_from(line).unwrap_or(u64::MAX),
        u64::try_from(column).unwrap_or(u64::MAX),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn problem(text: &str) -> Problem {
        check(text.as_bytes()).unwrap_or_else(|| panic!("{text:?} should be rejected"))
    }

    fn rejects(text: &str, rule: &str, needle: &str) {
        let found = problem(text);
        assert_eq!(found.rule, rule, "{text:?}: {found:?}");
        assert!(found.message.contains(needle), "{text:?}: {found:?}");
    }

    #[test]
    fn well_formed_documents_pass() {
        for text in [
            "<a/>",
            "<a/>\n",
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!-- c -->\n<a x=\"1\" y='&lt;&#65;&#x42;'>t &amp; <![CDATA[<raw>]]><b/></a>\n<?pi data?>\n",
            "<!DOCTYPE a [<!ENTITY e \"v\">]><a>&e;</a>",
            "<!DOCTYPE html PUBLIC \"-//W3C//DTD XHTML 1.0//EN\" \"x.dtd\"><html>&nbsp;</html>",
            "<!DOCTYPE a [<!ENTITY % p SYSTEM \"p.ent\"> %p;]><a>&q;</a>",
            "<r xmlns:p=\"urn:p\" xmlns=\"urn:d\"><p:b p:c=\"1\" xml:lang=\"en\"/></r>",
            "<\u{e9} \u{fc}=\"1\">ok</\u{e9}>",
        ] {
            assert_eq!(check(text.as_bytes()), None, "{text:?}");
        }
    }

    #[test]
    fn structure_errors_are_located() {
        let found = problem("<root>\n  <item>\n</root>\n");
        assert_eq!(found.rule, "syntax");
        assert_eq!((found.line, found.column), (3, 1));
        assert!(found.message.contains("item"), "{found:?}");
        rejects("<a/><b/>", "syntax", "extra content");
        rejects("<a>", "syntax", "end of document inside <a>");
        rejects("", "syntax", "no root element");
        rejects("  \n", "syntax", "no root element");
        rejects("x<a/>", "syntax", "text outside");
        rejects("<a/>x", "syntax", "text outside");
        rejects("</a>", "syntax", "");
        rejects("<a></b>", "syntax", "");
        rejects(" <?xml version=\"1.0\"?><a/>", "syntax", "must start");
        rejects("<a/><!DOCTYPE a>", "syntax", "document type");
        rejects("<!DOCTYPE a><!DOCTYPE a><a/>", "syntax", "document type");
        rejects("<a><![CDATA[x]]></a><![CDATA[y]]>", "syntax", "");
        rejects("<a>x]]>y</a>", "syntax", "']]>'");
        rejects("<a><!-- a -- b --></a>", "syntax", "");
        rejects("<a><?xml x?></a>", "syntax", "");
    }

    #[test]
    fn names_attributes_and_references_are_checked() {
        rejects("<1a/>", "syntax", "invalid element name");
        rejects("<a 1b=\"x\"/>", "syntax", "invalid attribute name");
        rejects("<a b=\"1\" b=\"2\"/>", "syntax", "");
        rejects("<a b/>", "syntax", "");
        rejects("<a b=\"<\"/>", "syntax", "'<'");
        rejects(
            "<a b=\"&undefined;\"/>",
            "syntax",
            "'undefined' is not defined",
        );
        rejects("<a b=\"x & y\"/>", "syntax", "");
        rejects("<a>&undefined;</a>", "syntax", "'undefined' is not defined");
        rejects("<a>&#0;</a>", "syntax", "invalid character reference");
        rejects("<a>&#xZZ;</a>", "syntax", "invalid character reference");
        rejects("<a>&#xD800;</a>", "syntax", "invalid character reference");
        rejects("<a>&amp</a>", "syntax", "");
        rejects("<a>a & b</a>", "syntax", "");
        rejects("&amp;<a/>", "syntax", "");
        rejects("<a><?1x y?></a>", "syntax", "processing instruction");
        rejects("<a>\u{1}</a>", "syntax", "U+0001");
        rejects("<a>\u{FFFE}</a>", "syntax", "U+FFFE");
    }

    #[test]
    fn undeclared_namespace_prefixes_are_namespace_errors() {
        rejects("<p:a/>", "namespace", "prefix p on p:a");
        rejects("<a r:z=\"2\"/>", "namespace", "prefix r for r:z on a");
    }

    #[test]
    fn encodings_decode_or_fail_closed() {
        assert_eq!(check(b"\xEF\xBB\xBF<a/>"), None);
        let utf16le: Vec<u8> = [0xFF, 0xFE]
            .into_iter()
            .chain("<a>\u{e9}</a>".encode_utf16().flat_map(u16::to_le_bytes))
            .collect();
        assert_eq!(check(&utf16le), None);
        let utf16be: Vec<u8> = [0xFE, 0xFF]
            .into_iter()
            .chain("<a/>".encode_utf16().flat_map(u16::to_be_bytes))
            .collect();
        assert_eq!(check(&utf16be), None);
        assert_eq!(
            check(b"<?xml version=\"1.0\" encoding=\"ISO-8859-1\"?><a>\xE9</a>"),
            None
        );
        let found = check(b"<a>\xE9</a>").expect("latin1 bytes without a declaration");
        assert_eq!(found.rule, "encoding");
        for bytes in [
            &b"<?xml version=\"1.0\" encoding=\"Shift_JIS\"?><a/>"[..],
            b"<?xml version=\"1.0\" encoding=\"UTF-16\"?><a/>",
            b"<?xml version=\"1.0\" encoding=\"US-ASCII\"?><a>\xE9</a>",
            b"\xFF\xFE<\x00a",
            b"\xFF\xFE\x00\xD8",
        ] {
            assert_eq!(
                check(bytes).map(|hit| hit.rule),
                Some("encoding"),
                "{bytes:?}"
            );
        }
    }

    #[test]
    fn columns_count_characters_on_the_reported_line() {
        let found = problem("<a>\n  \u{e9}\u{e9}\u{e9}&nope;</a>");
        assert_eq!((found.line, found.column), (2, 6));
        assert_eq!(line_column("\u{e9}", 1), (1, 1));
        assert_eq!(line_column("ab", 99), (1, 3));
    }

    #[test]
    fn the_cli_prints_one_line_per_broken_file() {
        let read = |path: &str| -> std::io::Result<Vec<u8>> {
            match path {
                "good.xml" => Ok(b"<a/>".to_vec()),
                "bad.xml" => Ok(b"<a>".to_vec()),
                _ => Err(std::io::Error::new(std::io::ErrorKind::NotFound, "missing")),
            }
        };
        let mut out = Vec::new();
        let mut err = Vec::new();
        let args = vec!["good.xml".to_owned(), "bad.xml".to_owned()];
        let code = run_cli(
            &args,
            &read,
            &mut |line| out.push(line.to_owned()),
            &mut |line| {
                err.push(line.to_owned());
            },
        );
        assert_eq!(code, 0, "{err:?}");
        assert_eq!(out.len(), 1, "{out:?}");
        let finding: XmlFinding = serde_json::from_str(&out[0]).expect("json");
        assert_eq!(finding.path, "bad.xml");
        assert_eq!(finding.rule, "syntax");
        assert_eq!((finding.line, finding.column), (1, 4));
        for case in [
            vec![],
            vec!["--fix".to_owned()],
            vec!["gone.xml".to_owned()],
        ] {
            let mut stderr = Vec::new();
            let status = run_cli(&case, &read, &mut |_| {}, &mut |line| {
                stderr.push(line.to_owned());
            });
            assert_eq!(status, 2, "{case:?}");
            assert_eq!(stderr.len(), 1, "{stderr:?}");
        }
    }
}
