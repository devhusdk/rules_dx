use core::fmt::Debug;
use core::slice::SliceIndex;
use std::path::Path;

use crate::types::{ModuleError, Str, Value};

const QUOTES: [&str; 4] = ["\"\"\"", "'''", "\"", "'"];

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

pub(crate) fn opening_quote(text: &str) -> Option<&'static str> {
    QUOTES.into_iter().find(|quote| text.starts_with(quote))
}

pub(crate) fn spaces_for_tabs(source: &str) -> String {
    if !source.contains('\t') {
        return source.to_owned();
    }
    let mut out = String::with_capacity(source.len());
    let mut depth = 0_usize;
    let mut indent = true;
    let mut rest = source;
    while let Some(first) = rest.chars().next() {
        let len = if let Some(quote) = opening_quote(rest) {
            string_len(rest, quote)
        } else if first == '#' {
            rest.find('\n').unwrap_or(rest.len())
        } else {
            ["\\\r\n", "\\\n"]
                .into_iter()
                .find(|joined| rest.starts_with(joined))
                .map_or_else(|| first.len_utf8(), str::len)
        };
        let (token, tail) = rest.split_at_checked(len).unwrap_or((rest, ""));
        match first {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth = depth.saturating_sub(1),
            _ => {}
        }
        out.push_str(if first == '\t' && (depth > 0 || !indent) {
            " "
        } else {
            token
        });
        indent = first == '\n' || (indent && matches!(first, ' ' | '\t' | '\r'));
        rest = tail;
    }
    out
}

fn string_len(text: &str, quote: &str) -> usize {
    let mut escaped = false;
    text.char_indices()
        .skip(quote.len())
        .find(|&(at, ch)| {
            let closes = !escaped && text.get(at..).is_some_and(|rest| rest.starts_with(quote));
            escaped = !escaped && ch == '\\';
            closes
        })
        .map_or(text.len(), |(at, _)| at + quote.len())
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

#[must_use]
#[inline]
pub fn starlark_string(text: &str) -> String {
    format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""))
}

#[must_use]
#[inline]
pub fn local_rules_dx(checkout: &Path) -> String {
    format!(
        "local_path_override(\n    module_name = \"rules_dx\",\n    path = {},\n)\n",
        starlark_string(&checkout.to_string_lossy()),
    )
}
