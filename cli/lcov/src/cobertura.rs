use alloc::collections::BTreeMap;
use core::num::NonZeroU32;
use core::str::FromStr;

use crate::LcovError;
use crate::parse::line_records;
use crate::xml::{attribute, tags, unescape};

#[inline]
pub fn cobertura_to_lcov(xml: &str) -> Result<String, LcovError> {
    let mut files: BTreeMap<String, BTreeMap<u32, u64>> = BTreeMap::new();
    let mut current: Option<String> = None;
    let mut in_methods = false;
    let mut source: Option<String> = None;
    for item in tags(xml) {
        let tag = item.map_err(|end| cobertura_error(&format!("unterminated {}", end.0)))?;
        let attrs = tag.attrs;
        match tag.name {
            "source" if source.is_none() => {
                let text = tag.tail.split('<').next().unwrap_or(tag.tail);
                source = Some(unescape(text.trim().trim_end_matches(['/', '\\'])));
            }
            "class" => {
                let filename = attribute(attrs, "filename")
                    .filter(|value| !value.is_empty())
                    .ok_or_else(|| cobertura_error("class element without a filename"))?;
                let path = match source.as_ref() {
                    Some(dir)
                        if !dx_path::is_absolute(&filename)
                            && !filename.starts_with('\\')
                            && !dir.is_empty() =>
                    {
                        format!("{dir}/{filename}")
                    }
                    _ => filename,
                };
                if path.contains(['\n', '\r']) {
                    return Err(cobertura_error(&format!(
                        "filename with a line break: {path:?}"
                    )));
                }
                let _unused = files.entry(path.clone()).or_default();
                current = (!tag.empty).then_some(path);
            }
            "/class" => current = None,
            "methods" => in_methods = !tag.empty,
            "/methods" => in_methods = false,
            "line" if !in_methods => {
                let lines = current
                    .as_ref()
                    .and_then(|path| files.get_mut(path))
                    .ok_or_else(|| cobertura_error("line element outside a class"))?;
                let number = numeric::<NonZeroU32>(attrs, "number")?.get();
                let hits = numeric(attrs, "hits")?;
                let total = lines.entry(number).or_insert(0);
                *total = total.saturating_add(hits);
            }
            _ => {}
        }
    }
    if files.is_empty() {
        return Err(cobertura_error("no class elements"));
    }
    Ok(line_records(&files))
}

fn numeric<T>(attrs: &str, key: &str) -> Result<T, LcovError>
where
    T: FromStr,
{
    attribute(attrs, key)
        .and_then(|value| value.parse().ok())
        .ok_or_else(|| cobertura_error(&format!("line element without a valid {key}")))
}

fn cobertura_error(what: &str) -> LcovError {
    LcovError::Io {
        message: format!("malformed Cobertura report: {what}"),
    }
}

#[cfg(test)]
#[path = "cobertura_tests.rs"]
mod cobertura_tests;
