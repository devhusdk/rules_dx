use super::error::MavenError;
use crate::run::resolve_version;
use core::str;
use quick_xml::escape;
use std::collections::HashMap;

fn maven_pom_fields(pom: &[u8]) -> Result<HashMap<String, String>, MavenError> {
    use quick_xml::events::Event;
    let xml = str::from_utf8(pom).map_err(MavenError::PomUtf8)?;
    let mut reader = quick_xml::Reader::from_str(xml);
    let mut stack: Vec<String> = Vec::new();
    let mut fields = HashMap::new();
    let mut root: Option<String> = None;
    loop {
        let event = reader.read_event().map_err(MavenError::PomXml)?;
        match event {
            Event::Start(start) => {
                let name = String::from_utf8_lossy(start.local_name().as_ref()).into_owned();
                let _unused1 = root.get_or_insert_with(|| name.clone());
                stack.push(name);
                let _unused2 = fields.entry(stack.join("/")).or_insert_with(String::new);
            }
            Event::Empty(start) => {
                let name = String::from_utf8_lossy(start.local_name().as_ref()).into_owned();
                let _unused1 = root.get_or_insert_with(|| name.clone());
                stack.push(name);
                let _unused2 = fields.entry(stack.join("/")).or_insert_with(String::new);
                drop(stack.pop());
            }
            Event::End(_) => {
                drop(stack.pop());
            }
            Event::Text(text) => {
                let text_inner = text
                    .xml10_content()
                    .map_err(|error| MavenError::PomText(error.into()))?;
                if let Some(value) = fields.get_mut(&stack.join("/")) {
                    value.push_str(&text_inner);
                }
            }
            Event::CData(text) => {
                let text_next = text
                    .decode()
                    .map_err(|error| MavenError::PomText(error.into()))?;
                if let Some(value) = fields.get_mut(&stack.join("/")) {
                    value.push_str(&text_next);
                }
            }
            Event::GeneralRef(reference) => {
                let resolved =
                    if let Some(ch) = reference.resolve_char_ref().map_err(MavenError::PomText)? {
                        ch.to_string()
                    } else {
                        let name = reference
                            .decode()
                            .map_err(|error| MavenError::PomText(error.into()))?;
                        escape::resolve_predefined_entity(&name)
                            .ok_or_else(|| MavenError::PomEntity(name.into_owned()))?
                            .to_owned()
                    };
                if let Some(value) = fields.get_mut(&stack.join("/")) {
                    value.push_str(&resolved);
                }
            }
            Event::Eof => break,
            Event::Comment(_) | Event::Decl(_) | Event::PI(_) | Event::DocType(_) => {}
        }
    }
    match root.as_deref() {
        Some("project") => Ok(fields),
        Some(other) => Err(MavenError::PomRoot(other.to_owned())),
        None => Err(MavenError::PomNoProject),
    }
}

pub(crate) fn maven_pom_metadata_error(
    pom: &[u8],
    group: &str,
    artifact: &str,
    version: &str,
) -> Option<String> {
    let fields = match maven_pom_fields(pom) {
        Ok(fields) => fields,
        Err(error) => return Some(error.to_string()),
    };
    let text = |path: &str| {
        fields
            .get(&format!("project/{path}"))
            .map(|value| value.trim().to_owned())
            .filter(|value| !value.is_empty())
    };
    let mut problems = Vec::new();
    let mut missing = Vec::new();
    let found_group = text("groupId").or_else(|| text("parent/groupId"));
    for (field, found, want) in [
        ("groupId", found_group, group),
        ("artifactId", text("artifactId"), artifact),
        ("version", text("version"), version),
    ] {
        match found {
            None => missing.push(field),
            Some(found_next) if found_next != want => {
                problems.push(format!("{field} is '{found_next}', want '{want}'"));
            }
            Some(_) => {}
        }
    }
    if let Some(packaging) = text("packaging")
        && packaging != "jar"
    {
        problems.push(format!("packaging is '{packaging}', want jar"));
    }
    for field in [
        "name",
        "description",
        "url",
        "licenses/license/name",
        "scm/url",
        "scm/connection",
        "scm/developerConnection",
    ] {
        if text(field).is_none() {
            missing.push(field);
        }
    }
    if !fields.contains_key("project/developers/developer") {
        missing.push("developers/developer");
    }
    if !missing.is_empty() {
        problems.push(format!("missing {}", missing.join(", ")));
    }
    if problems.is_empty() {
        None
    } else {
        Some(format!("pom is not Central-ready: {}", problems.join("; ")))
    }
}

pub(super) fn maven_pom_version(pom: &[u8], expected: &str) -> Result<String, MavenError> {
    let fields = maven_pom_fields(pom)?;
    let found = fields
        .get("project/version")
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty());
    resolve_version("maven_deploy", "pom", found.as_deref(), expected)
        .map_err(MavenError::PomVersion)
}
