use core::fmt::Debug;
use core::slice::SliceIndex;

use crate::types::{ModuleError, Str, Value};

pub(crate) fn check_safe(value: &str) -> Result<(), ModuleError> {
    if value
        .chars()
        .any(|ch| ch == '"' || ch == '\'' || ch == '\\' || ch.is_control())
    {
        return Err(ModuleError::UnsafeString {
            value: value.to_owned(),
        });
    }
    Ok(())
}

pub(crate) fn line_ending(source: &str) -> &'static str {
    if source.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    }
}

pub(crate) fn line_end(source: &str, at: usize) -> usize {
    source
        .get(at..)
        .and_then(|rest| rest.find('\n'))
        .map_or(source.len(), |off| at + off + 1)
}

pub(crate) fn splice(source: &str, at: usize, text: &str) -> Result<String, ModuleError> {
    let (head, tail) = source
        .split_at_checked(at)
        .ok_or_else(|| ModuleError::NoInsertPoint {
            reason: format!("byte {at} is not a character boundary of the source"),
        })?;
    let mut out = String::with_capacity(source.len() + text.len());
    out.push_str(head);
    out.push_str(text);
    out.push_str(tail);
    Ok(out)
}

pub(crate) fn text_at<R>(source: &str, range: R) -> Result<&str, ModuleError>
where
    R: SliceIndex<str, Output = str> + Debug + Clone,
{
    source
        .get(range.clone())
        .ok_or_else(move || ModuleError::NoInsertPoint {
            reason: format!("byte range {range:?} is not inside the source"),
        })
}

pub(crate) fn listed<'life_a>(items: &'life_a [Value], value: &str) -> Option<&'life_a Str> {
    items
        .iter()
        .filter_map(Value::as_str_literal)
        .find(|literal| literal.value == value)
}
