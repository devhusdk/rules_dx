use dx_lock::{Download, Error};
use dx_semver::Version;
use quick_xml::events::{BytesStart, Event};
use quick_xml::{Reader, XmlVersion};
use std::borrow::Cow;
use std::collections::BTreeMap;

use crate::range::Range;

const HOST: &str = "https://www.powershellgallery.com/";
const UNLISTED: &str = "1900-";

#[derive(Debug)]
pub(crate) struct Release {
    pub(crate) listed: bool,
    pub(crate) name: String,
    pub(crate) needs: Vec<(String, Range)>,
    pub(crate) text: String,
    pub(crate) version: Version,
}

type Fields = BTreeMap<String, String>;

pub(crate) fn releases(download: &dyn Download, name: &str) -> Result<Vec<Release>, Error> {
    let mut found = Vec::new();
    let mut page = Some(format!(
        "{HOST}api/v2/FindPackagesById()?id='{name}'&$select=Version,Published,Dependencies"
    ));
    while let Some(url) = page {
        let failed = |why: &str| Error::new(format!("{url}: {why}"));
        let bytes = download
            .bytes(&url)
            .map_err(|error| failed(&error.to_string()))?;
        let text = String::from_utf8(bytes).map_err(|error| failed(&error.to_string()))?;
        let (entries, next) = feed(&text).map_err(|error| failed(&error.to_string()))?;
        if entries.is_empty() {
            break;
        }
        found.extend(entries.iter().filter_map(release));
        page = match next {
            Some(link) if !link.starts_with(HOST) => {
                return Err(failed(&format!("the next page is at {link}")));
            }
            other => other,
        };
    }
    Ok(found)
}

fn release(entry: &Fields) -> Option<Release> {
    let field = |name: &str| entry.get(name).map_or("", String::as_str);
    let text = field("d:Version");
    Some(Release {
        listed: !field("d:Published").starts_with(UNLISTED),
        name: field("title").to_owned(),
        needs: field("d:Dependencies")
            .split('|')
            .filter_map(|need| {
                let mut parts = need.split(':');
                let name = parts.next().filter(|name| !name.is_empty())?;
                let range = parts.next().filter(|range| !range.is_empty());
                let range = range.map_or_else(|| Some(Range::default()), Range::nuget)?;
                Some((name.to_owned(), range))
            })
            .collect(),
        text: text.to_owned(),
        version: Version::parse(text).ok()?,
    })
}

fn feed(text: &str) -> Result<(Vec<Fields>, Option<String>), quick_xml::Error> {
    let mut reader = Reader::from_str(text);
    let mut entries: Vec<Fields> = Vec::new();
    let mut next = None;
    let mut inside = false;
    let mut open = String::new();
    loop {
        match reader.read_event()? {
            Event::Start(start) => {
                open = String::from_utf8_lossy(start.name().as_ref()).into_owned();
                if open == "entry" {
                    inside = true;
                    entries.push(Fields::new());
                }
            }
            Event::Empty(start) => next = next.or(next_page(&start)?),
            Event::Text(content) if inside => {
                if let Some(entry) = entries.last_mut() {
                    entry
                        .entry(open.clone())
                        .or_default()
                        .push_str(&content.decode()?);
                }
            }
            Event::End(end) => {
                inside = inside && end.name().as_ref() != b"entry";
                open.clear();
            }
            Event::Eof => return Ok((entries, next)),
            _ => {}
        }
    }
}

fn next_page(start: &BytesStart<'_>) -> Result<Option<String>, quick_xml::Error> {
    let read = |name: &str| -> Result<Option<String>, quick_xml::Error> {
        start
            .try_get_attribute(name)?
            .map(|found| {
                found
                    .normalized_value(XmlVersion::Implicit1_0)
                    .map(Cow::into_owned)
            })
            .transpose()
    };
    if start.name().as_ref() == b"link" && read("rel")?.as_deref() == Some("next") {
        read("href")
    } else {
        Ok(None)
    }
}
