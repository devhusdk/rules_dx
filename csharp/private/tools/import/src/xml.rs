use alloc::collections::BTreeMap;

use dx_lock::Error;
use quick_xml::events::Event;
use quick_xml::{Reader, XmlVersion};

#[derive(Debug, Eq, PartialEq)]
pub(crate) struct Element {
    attributes: BTreeMap<String, String>,
    pub(crate) line: u32,
    pub(crate) path: String,
}

impl Element {
    pub(crate) fn attribute(&self, name: &str) -> &str {
        self.attributes.get(name).map_or("", |value| value.trim())
    }
}

pub(crate) fn elements(text: &str) -> Result<Vec<Element>, Error> {
    let body = text.trim_start_matches('\u{feff}');
    let line = |at: u64| {
        let end = usize::try_from(at).unwrap_or(usize::MAX).min(body.len());
        let breaks = body.bytes().take(end).filter(|byte| *byte == b'\n').count();
        u32::try_from(breaks.saturating_add(1)).unwrap_or(u32::MAX)
    };
    let mut reader = Reader::from_str(body);
    let mut open: Vec<String> = Vec::new();
    let mut found = Vec::new();
    loop {
        let from = line(reader.buffer_position());
        let failed =
            |error: &dyn ToString| Error::new(format!("line {from}: {}", error.to_string()));
        let event = reader.read_event().map_err(|error| failed(&error))?;
        match &event {
            Event::Start(start) | Event::Empty(start) => {
                open.push(
                    String::from_utf8_lossy(start.local_name().as_ref()).to_ascii_lowercase(),
                );
                let mut attributes = BTreeMap::new();
                for attribute in start.attributes() {
                    let attribute = attribute.map_err(|error| failed(&error))?;
                    let value = attribute
                        .normalized_value(XmlVersion::Implicit1_0)
                        .map_err(|error| failed(&error))?;
                    let name = String::from_utf8_lossy(attribute.key.as_ref()).to_ascii_lowercase();
                    attributes.extend([(name, value.into_owned())]);
                }
                found.push(Element {
                    attributes,
                    line: from,
                    path: open.join("/"),
                });
                if matches!(event, Event::Empty(_)) {
                    drop(open.pop());
                }
            }
            Event::End(_) => drop(open.pop()),
            Event::Eof if open.is_empty() && !found.is_empty() => return Ok(found),
            Event::Eof => return Err(failed(&"the file ends too early")),
            Event::CData(_)
            | Event::Comment(_)
            | Event::Decl(_)
            | Event::DocType(_)
            | Event::GeneralRef(_)
            | Event::PI(_)
            | Event::Text(_) => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn elements_have_their_path_line_and_attributes() {
        let text = "\u{feff}<?xml version=\"1.0\"?>\n<a>\n  <!-- <x/> -->\n  <B Id=\" one &amp; two \"/>\n  <c><d/></c>\n</a>\n";
        let found: Vec<String> = elements(text)
            .unwrap()
            .iter()
            .map(|element| {
                format!(
                    "{} {} {}",
                    element.line,
                    element.path,
                    element.attribute("id")
                )
            })
            .collect();
        assert_eq!(found, ["2 a ", "4 a/b one & two", "5 a/c ", "5 a/c/d "]);
    }

    #[test]
    fn broken_xml_is_an_error_with_a_line() {
        for text in [
            "",
            "plain",
            "<a>\n<b></a>",
            "<a>\n<b",
            "<a>\n<b/>",
            "<a b=\"1\" b=\"2\"/>",
            "<a b=\"&nope;\"/>",
        ] {
            let error = elements(text).unwrap_err().to_string();
            assert!(error.starts_with("line "), "{text}: {error}");
        }
    }
}
