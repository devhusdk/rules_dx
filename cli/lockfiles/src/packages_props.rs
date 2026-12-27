use core::ops::Range;

use quick_xml::escape::resolve_predefined_entity;
use quick_xml::events::{BytesRef, BytesStart, Event};
use quick_xml::{Reader, XmlVersion};

use crate::{Error, checked, is_version, line_at};

pub const FILE: &str = "Directory.Packages.props";

const MAX_DEPTH: usize = 4;

const PACKAGE_ITEMS: [&str; 2] = ["PackageVersion", "GlobalPackageReference"];

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Props {
    pub end: Option<usize>,
    pub frameworks: Vec<String>,
    pub packages: Vec<Entry>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Entry {
    pub exact: bool,
    pub line: usize,
    pub name: String,
    pub span: Range<usize>,
    pub version: String,
    pub version_span: Range<usize>,
}

impl Props {
    #[inline]
    #[must_use]
    pub fn package(&self, name: &str) -> Option<&Entry> {
        self.packages
            .iter()
            .find(|entry| entry.name.eq_ignore_ascii_case(name))
    }
}

#[derive(Clone, Debug)]
struct Value {
    span: Range<usize>,
    text: String,
}

#[derive(Debug)]
struct Element {
    attributes: Vec<(String, Value)>,
    children: Vec<Self>,
    name: String,
    span: Range<usize>,
    value: Value,
}

impl Element {
    fn attribute(&self, name: &str) -> Option<&Value> {
        self.attributes
            .iter()
            .find(|entry| entry.0.eq_ignore_ascii_case(name))
            .map(|entry| &entry.1)
    }

    fn is(&self, name: &str) -> bool {
        self.name.eq_ignore_ascii_case(name)
    }
}

#[inline]
pub fn parse(text: &str) -> Result<Props, Error> {
    let body = checked(text)?;
    let mut props = Document { text: body }.props()?;
    let mark = text.len().saturating_sub(body.len());
    let moved = |span: &mut Range<usize>| {
        *span = span.start.saturating_add(mark)..span.end.saturating_add(mark);
    };
    for entry in &mut props.packages {
        moved(&mut entry.span);
        moved(&mut entry.version_span);
    }
    props.end = props.end.map(|end| end.saturating_add(mark));
    Ok(props)
}

#[inline]
#[must_use]
pub fn is_package_version(version: &str) -> bool {
    let (core, build) = version.split_once('+').unwrap_or((version, "0"));
    let (release, label) = core.split_once('-').unwrap_or((core, "0"));
    let is_label = |text: &str| {
        text.split('.').all(|part| {
            !part.is_empty()
                && part
                    .chars()
                    .all(|ch| ch.is_ascii_alphanumeric() || ch == '-')
        })
    };
    is_version(release) && release.split('.').count() <= 4 && is_label(label) && is_label(build)
}

#[inline]
#[must_use]
pub fn normal_version(version: &str) -> String {
    let core = version.split_once('+').map_or(version, |(core, _)| core);
    let (release, label) = core
        .split_once('-')
        .map_or((core, None), |(release, label)| (release, Some(label)));
    let mut parts: Vec<&str> = release
        .split('.')
        .map(|part| part.trim_start_matches('0'))
        .map(|part| if part.is_empty() { "0" } else { part })
        .collect();
    while parts.len() < 3 {
        parts.push("0");
    }
    if parts.len() == 4 && parts.last() == Some(&"0") {
        parts.truncate(3);
    }
    let normal = parts.join(".");
    label.map_or_else(|| normal.clone(), |suffix| format!("{normal}-{suffix}"))
}

struct Document<'text> {
    text: &'text str,
}

impl<'text> Document<'text> {
    fn error(&self, at: usize, problem: &str) -> Error {
        Error::at(line_at(self.text, at), problem)
    }

    fn props(&self) -> Result<Props, Error> {
        let root = self.root()?;
        let start = root.span.start;
        if !root.is("Project") {
            return Err(self.error(
                start,
                &format!("the root element is <{}>, not <Project>", root.name),
            ));
        }
        if root.attribute("Sdk").is_some() {
            return Err(self.error(
                start,
                "an Sdk on <Project>, which belongs in a project file",
            ));
        }
        self.unconditional(&root)?;
        let mut properties = Vec::new();
        let mut items = Vec::new();
        for group in &root.children {
            self.unconditional(group)?;
            if group.is("PropertyGroup") {
                properties.extend(&group.children);
            } else if group.is("ItemGroup") {
                items.extend(&group.children);
            } else {
                return Err(self.error(
                    group.span.start,
                    &format!(
                        "<{}>, which dx does not read; keep only <PropertyGroup> and <ItemGroup>",
                        group.name
                    ),
                ));
            }
        }
        for property in &properties {
            self.unconditional(property)?;
            if let Some(child) = property.children.first() {
                return Err(self.error(
                    child.span.start,
                    &format!("<{}> inside the property <{}>", child.name, property.name),
                ));
            }
        }
        let mut props = Props {
            end: (root.value.span.end < root.span.end)
                .then(|| self.text.get(..root.span.end)?.rfind("</"))
                .flatten(),
            frameworks: self.frameworks(&properties)?,
            packages: Vec::new(),
        };
        for item in items {
            let entry = self.entry(item, &properties)?;
            if let Some(first) = props.package(&entry.name) {
                let line = first.line;
                return Err(self.error(
                    entry.span.start,
                    &format!(
                        "a second version for {}, already named on line {line},",
                        entry.name
                    ),
                ));
            }
            props.packages.push(entry);
        }
        Ok(props)
    }

    fn unconditional(&self, element: &Element) -> Result<(), Error> {
        if element.attribute("Condition").is_none() {
            return Ok(());
        }
        Err(self.error(
            element.span.start,
            &format!(
                "a Condition on <{}>; a set has one version of each package, so give projects that need another version their own {FILE}",
                element.name
            ),
        ))
    }

    fn frameworks(&self, properties: &[&Element]) -> Result<Vec<String>, Error> {
        let Some(property) = properties
            .iter()
            .rfind(|entry| entry.is("TargetFramework") || entry.is("TargetFrameworks"))
        else {
            return Ok(Vec::new());
        };
        let value = self.resolved(&property.value, properties)?;
        let mut frameworks: Vec<String> = Vec::new();
        for name in value
            .text
            .split(';')
            .map(str::trim)
            .filter(|name| !name.is_empty())
        {
            if !is_word(name) {
                return Err(self.error(
                    value.span.start,
                    &format!("{name:?} is not a target framework such as net10.0"),
                ));
            }
            if !frameworks.iter().any(|seen| seen == name) {
                frameworks.push(name.to_owned());
            }
        }
        if frameworks.is_empty() {
            return Err(self.error(
                property.span.start,
                &format!("an empty <{}>", property.name),
            ));
        }
        Ok(frameworks)
    }

    fn entry(&self, item: &Element, properties: &[&Element]) -> Result<Entry, Error> {
        let start = item.span.start;
        if !PACKAGE_ITEMS.iter().any(|name| item.is(name)) {
            return Err(self.error(
                start,
                &format!(
                    "<{}>, which dx does not read; name packages with <PackageVersion Include=\"...\" Version=\"...\" />",
                    item.name
                ),
            ));
        }
        self.unconditional(item)?;
        for name in ["Update", "Remove", "Exclude"] {
            if item.attribute(name).is_some() {
                return Err(self.error(
                    start,
                    &format!(
                        "{name} on <{}>; name each package once with Include",
                        item.name
                    ),
                ));
            }
        }
        let Some(id) = item.attribute("Include").map(|value| value.text.trim()) else {
            return Err(self.error(start, &format!("<{}> without Include", item.name)));
        };
        if !is_word(id) {
            return Err(self.error(
                start,
                &format!("{id:?} is not the name of one NuGet package"),
            ));
        }
        let mut versions: Vec<&Value> = item.attribute("Version").into_iter().collect();
        for child in &item.children {
            self.unconditional(child)?;
            if child.is("Version") {
                versions.push(&child.value);
            }
        }
        let [version] = *versions.as_slice() else {
            let count = if versions.is_empty() {
                "no"
            } else {
                "more than one"
            };
            return Err(self.error(start, &format!("{id} has {count} Version")));
        };
        let value = self.resolved(version, properties)?;
        let bracketed = value
            .text
            .strip_prefix('[')
            .and_then(|rest| rest.strip_suffix(']'))
            .map(str::trim);
        let literal = bracketed.unwrap_or(&value.text);
        if !is_package_version(literal) {
            return Err(self.error(
                value.span.start,
                &format!(
                    "{id} asks for {:?}, not for one version; write a version such as 1.2.3, which dx update raises,",
                    value.text
                ),
            ));
        }
        Ok(Entry {
            exact: bracketed.is_some(),
            line: line_at(self.text, start),
            name: id.to_owned(),
            span: item.span.clone(),
            version: literal.to_owned(),
            version_span: value.span,
        })
    }

    fn resolved(&self, value: &Value, properties: &[&Element]) -> Result<Value, Error> {
        if !value.text.contains(['$', '@', '%']) {
            return Ok(value.clone());
        }
        let unknown = || {
            self.error(
                value.span.start,
                &format!(
                    "cannot read {:?}; write the value, or one $(Property) that this file sets,",
                    value.text
                ),
            )
        };
        let name = value
            .text
            .strip_prefix("$(")
            .and_then(|rest| rest.strip_suffix(')'))
            .ok_or_else(unknown)?;
        let property = properties
            .iter()
            .rfind(|entry| entry.is(name))
            .ok_or_else(unknown)?;
        if property.value.text.contains(['$', '@', '%']) {
            return Err(unknown());
        }
        Ok(property.value.clone())
    }

    fn root(&self) -> Result<Element, Error> {
        let mut reader = Reader::from_str(self.text);
        reader.config_mut().check_comments = true;
        let mut open: Vec<Element> = Vec::new();
        let mut root: Option<Element> = None;
        loop {
            let from = offset(reader.buffer_position());
            let event = reader
                .read_event()
                .map_err(|error| self.error(offset(reader.error_position()), &error.to_string()))?;
            let to = offset(reader.buffer_position());
            let is_outside = open.is_empty();
            if matches!(event, Event::Start(_) | Event::Empty(_)) && open.len() >= MAX_DEPTH {
                return Err(self.error(from, "an element nested too deep"));
            }
            let closed = match event {
                Event::Start(start) => {
                    open.push(self.element(&start, from..to)?);
                    None
                }
                Event::Empty(start) => Some(self.element(&start, from..to)?),
                Event::End(_) => open.pop().map(|mut element| {
                    element.span.end = to;
                    element.value = self.trimmed(&element.value, from);
                    element
                }),
                Event::Text(text) => {
                    let content = text
                        .xml10_content()
                        .map_err(|error| self.error(from, &error.to_string()))?;
                    if is_outside && !content.trim().is_empty() {
                        return Err(self.error(from, "text outside <Project>"));
                    }
                    append(&mut open, &content);
                    None
                }
                Event::CData(text) => {
                    let content = text
                        .decode()
                        .map_err(|error| self.error(from, &error.to_string()))?;
                    append(&mut open, &content);
                    None
                }
                Event::GeneralRef(reference) => {
                    append(&mut open, &self.reference(&reference, from)?);
                    None
                }
                Event::DocType(_) => return Err(self.error(from, "a DOCTYPE")),
                Event::Comment(_) | Event::Decl(_) | Event::PI(_) => None,
                Event::Eof => {
                    if let Some(element) = open.last() {
                        return Err(self.error(
                            element.span.start,
                            &format!("<{}> is never closed", element.name),
                        ));
                    }
                    return root.ok_or_else(|| Error::new("no <Project> element"));
                }
            };
            let Some(element) = closed else {
                continue;
            };
            if let Some(parent) = open.last_mut() {
                parent.children.push(element);
            } else if root.is_some() {
                return Err(self.error(from, "a second root element"));
            } else {
                root = Some(element);
            }
        }
    }

    fn element(&self, start: &BytesStart<'_>, span: Range<usize>) -> Result<Element, Error> {
        let name = String::from_utf8_lossy(start.local_name().as_ref()).into_owned();
        let mut attributes = Vec::new();
        for found in start.attributes() {
            let attribute = found.map_err(|error| self.error(span.start, &error.to_string()))?;
            let key = String::from_utf8_lossy(attribute.key.as_ref()).into_owned();
            let at = attribute
                .value
                .as_ptr()
                .addr()
                .saturating_sub(self.text.as_ptr().addr());
            if attribute.value.contains(&b'<') {
                return Err(self.error(at, &format!("'<' in the value of {key}")));
            }
            let text = attribute
                .normalized_value(XmlVersion::Implicit1_0)
                .map_err(|error| self.error(at, &error.to_string()))?
                .into_owned();
            let end = at.saturating_add(attribute.value.len());
            attributes.push((
                key,
                self.trimmed(
                    &Value {
                        span: at..end,
                        text,
                    },
                    end,
                ),
            ));
        }
        let end = span.end;
        Ok(Element {
            attributes,
            children: Vec::new(),
            name,
            span,
            value: Value {
                span: end..end,
                text: String::new(),
            },
        })
    }

    fn trimmed(&self, value: &Value, end: usize) -> Value {
        let start = value.span.start;
        let raw = self.text.get(start..end).unwrap_or_default();
        let lead = raw.len().saturating_sub(raw.trim_start().len());
        let from = start.saturating_add(lead).min(end);
        Value {
            span: from..from.saturating_add(raw.trim().len()),
            text: value.text.trim().to_owned(),
        }
    }

    fn reference(&self, reference: &BytesRef<'text>, at: usize) -> Result<String, Error> {
        let failed = |error: &dyn core::fmt::Display| self.error(at, &error.to_string());
        if let Some(ch) = reference
            .resolve_char_ref()
            .map_err(|error| failed(&error))?
        {
            return Ok(ch.to_string());
        }
        let name = reference.decode().map_err(|error| failed(&error))?;
        resolve_predefined_entity(&name)
            .map(str::to_owned)
            .ok_or_else(|| failed(&format!("the unknown entity &{name};")))
    }
}

fn append(open: &mut [Element], text: &str) {
    if let Some(element) = open.last_mut() {
        element.value.text.push_str(text);
    }
}

fn offset(position: u64) -> usize {
    usize::try_from(position).unwrap_or(usize::MAX)
}

fn is_word(text: &str) -> bool {
    text.starts_with(|ch: char| ch.is_ascii_alphanumeric() || ch == '_')
        && text
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '_' | '-' | '.'))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{env, fs};

    const PROPS: &str = "\
<?xml version=\"1.0\" encoding=\"utf-8\"?>
<Project>
  <!-- shared -->
  <PropertyGroup>
    <ManagePackageVersionsCentrally>true</ManagePackageVersionsCentrally>
    <TargetFrameworks>net10.0; net8.0;net10.0</TargetFrameworks>
    <XunitVersion> 4.0.4 </XunitVersion>
  </PropertyGroup>
  <ItemGroup Label=\"tests\">
    <PackageVersion Include=\"xunit.v3\" Version=\"$(xunitversion)\" />
    <PackageVersion Include='NUnit'
                    Version='[5.0.0-beta.1]'></PackageVersion>
    <GlobalPackageReference Include=\"ReferenceTrimmer\" PrivateAssets=\"all\">
      <Version>3.5&#46;13</Version>
      <IncludeAssets>analyzers</IncludeAssets>
    </GlobalPackageReference>
  </ItemGroup>
</Project>
";

    fn shown(text: &str) -> Vec<(String, String, bool, usize, String)> {
        parse(text)
            .expect(text)
            .packages
            .into_iter()
            .map(|entry| {
                let raw = text.get(entry.version_span).expect("version span");
                (
                    entry.name,
                    entry.version,
                    entry.exact,
                    entry.line,
                    raw.to_owned(),
                )
            })
            .collect()
    }

    #[test]
    fn every_package_has_its_version_its_line_and_the_text_to_edit() {
        let want = [
            ("xunit.v3", "4.0.4", false, 10, "4.0.4"),
            ("NUnit", "5.0.0-beta.1", true, 11, "[5.0.0-beta.1]"),
            ("ReferenceTrimmer", "3.5.13", false, 13, "3.5&#46;13"),
        ]
        .map(|(name, version, exact, line, raw)| {
            (
                name.to_owned(),
                version.to_owned(),
                exact,
                line,
                raw.to_owned(),
            )
        });
        for text in [
            PROPS.to_owned(),
            PROPS.replace('\n', "\r\n"),
            format!("\u{feff}{PROPS}"),
        ] {
            assert_eq!(shown(&text), want, "{text}");
        }
    }

    #[test]
    fn spans_cover_the_whole_element_and_the_end_of_the_project() {
        for text in [PROPS.to_owned(), format!("\u{feff}{PROPS}")] {
            let props = parse(&text).expect("props");
            let entry = props.package("nunit").expect("a name in any case");
            let element = text.get(entry.span.clone()).expect("span");
            assert!(element.starts_with("<PackageVersion Include='NUnit'"));
            assert!(element.ends_with("</PackageVersion>"), "{element}");
            let end = props.end.expect("end");
            assert_eq!(text.get(end..).map(str::trim_end), Some("</Project>"));
        }
    }

    #[test]
    fn frameworks_are_listed_once_and_are_optional() {
        assert_eq!(
            parse(PROPS).expect("props").frameworks,
            ["net10.0", "net8.0"]
        );
        for text in ["<Project/>", "<Project></Project>"] {
            let props = parse(text).expect(text);
            assert!(props.frameworks.is_empty() && props.packages.is_empty());
        }
        assert_eq!(parse("<Project/>").expect("empty").end, None);
    }

    #[test]
    fn a_file_dx_cannot_read_exactly_is_refused_with_its_line() {
        let include = "Include=\"xunit.v3\"";
        for (from, to, message, line) in [
            ("<Project>", "<Projects>", "", 18),
            ("<Project>", "<Project Sdk=\"x\">", "an Sdk on <Project>", 2),
            (
                "<!-- shared -->",
                "<Import Project=\"x\" />",
                "<Import>, which dx",
                3,
            ),
            (
                "<!-- shared -->",
                "<Choose></Choose>",
                "<Choose>, which dx",
                3,
            ),
            ("<!-- shared -->", "<!-- a -- b -->", "", 3),
            ("<!-- shared -->", "<<<<<<< HEAD", "", 3),
            (
                "<PropertyGroup>",
                "<PropertyGroup Condition=\"true\">",
                "a Condition on <PropertyGroup>",
                4,
            ),
            (" 4.0.4 ", "$(Other)", "cannot read \"$(xunitversion)\"", 10),
            (
                " 4.0.4 ",
                "<A/>",
                "<A> inside the property <XunitVersion>",
                7,
            ),
            (
                "$(xunitversion)",
                "$(Missing)",
                "cannot read \"$(Missing)\"",
                10,
            ),
            (
                "$(xunitversion)",
                "$(xunitversion).1",
                "cannot read \"$(xunitversion).1\"",
                10,
            ),
            ("$(xunitversion)", "4.*", "xunit.v3 asks for \"4.*\"", 10),
            (
                "$(xunitversion)",
                "[4.0,5.0)",
                "xunit.v3 asks for \"[4.0,5.0)\"",
                10,
            ),
            ("$(xunitversion)", "", "xunit.v3 asks for \"\"", 10),
            ("$(xunitversion)", "1.2.3.4.5", "xunit.v3 asks for", 10),
            ("$(xunitversion)", "1.2.3-", "xunit.v3 asks for", 10),
            ("$(xunitversion)", "&nope;", "", 10),
            ("$(xunitversion)", "<", "'<' in the value of Version", 10),
            ("'[5.0.0-beta.1]'", "'5.x'", "NUnit asks for \"5.x\"", 12),
            (
                include,
                "Include=\"nunit\"",
                "a second version for NUnit, already named on line 10,",
                11,
            ),
            (
                include,
                "Include=\"a;b\"",
                "\"a;b\" is not the name of one NuGet package",
                10,
            ),
            (include, "Include=\"\"", "\"\" is not the name", 10),
            (include, "", "<PackageVersion> without Include", 10),
            (
                include,
                "Update=\"xunit.v3\"",
                "Update on <PackageVersion>",
                10,
            ),
            (
                include,
                "Include=\"x\" Condition=\"true\"",
                "a Condition on <PackageVersion>",
                10,
            ),
            (include, "Include=\"x\" Include=\"y\"", "", 10),
            (
                "<PackageVersion Include='NUnit'",
                "<PackageReference Include='NUnit'",
                "",
                12,
            ),
            (
                "<GlobalPackageReference",
                "<GlobalPackageReference Version=\"1.0.0\"",
                "ReferenceTrimmer has more than one Version",
                13,
            ),
            (
                "<Version>3.5&#46;13</Version>",
                "",
                "ReferenceTrimmer has no Version",
                13,
            ),
            (
                "<Version>3.5&#46;13</Version>",
                "<Version><A/>1.0.0</Version>",
                "",
                14,
            ),
            (
                "net10.0; net8.0;net10.0",
                " ; ",
                "an empty <TargetFrameworks>",
                6,
            ),
            (
                "net10.0; net8.0;net10.0",
                "net 10",
                "\"net 10\" is not a target framework",
                6,
            ),
            ("</Project>", "", "<Project> is never closed", 2),
            (
                "</Project>",
                "</Project><Project/>",
                "a second root element",
                18,
            ),
            ("</Project>", "</Project>x", "text outside <Project>", 18),
            ("<Project>", "<!DOCTYPE a><Project>", "a DOCTYPE", 2),
        ] {
            assert!(PROPS.contains(from), "{from}");
            let broken = PROPS.replacen(from, to, 1);
            for text in [broken.replace('\n', "\r\n"), broken] {
                let error = parse(&text).expect_err(&text).to_string();
                assert!(error.starts_with(message), "{text}{error}");
                assert!(error.ends_with(&format!("on line {line}")), "{text}{error}");
            }
        }
        for (text, message) in [
            ("", "no <Project> element"),
            (
                "<packages/>",
                "the root element is <packages>, not <Project> on line 1",
            ),
        ] {
            assert_eq!(parse(text).expect_err(text).to_string(), message);
        }
    }

    #[test]
    fn the_file_of_this_repository_is_read() {
        let path = env::var_os("PACKAGES_PROPS").expect("PACKAGES_PROPS");
        let props = parse(&fs::read_to_string(path).expect("text")).expect("props");
        let entry = |name: &str| props.package(name).expect("package");
        assert!(!entry("BenchmarkDotNet").exact);
        assert!(entry("Pragmastat").exact);
    }

    #[test]
    fn no_cut_of_a_file_panics() {
        for at in (0..PROPS.len()).filter(|at| PROPS.is_char_boundary(*at)) {
            let (head, tail) = PROPS.split_at(at);
            assert!(parse(tail).is_err() || at == 0 || tail.contains("<Project>"));
            assert!(parse(head).is_err() || head.contains("</Project>"));
        }
    }

    #[test]
    fn versions_take_the_nuget_normal_form() {
        for (version, normal) in [
            ("1.62", "1.62.0"),
            ("4.6.1", "4.6.1"),
            ("1.2.3.0", "1.2.3"),
            ("1.2.3.4", "1.2.3.4"),
            ("01.002.0-beta.1+sha", "1.2.0-beta.1"),
            ("1", "1.0.0"),
        ] {
            assert!(is_package_version(version), "{version}");
            assert_eq!(normal_version(version), normal, "{version}");
        }
    }
}
