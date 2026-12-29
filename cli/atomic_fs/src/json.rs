use crate::path_io::{self, PathIoError};
use serde_json::Value;
use std::path::{Path, PathBuf};

const LINE_WIDTH: usize = 80;
const TAB_WIDTH: usize = 2;

#[derive(Debug, thiserror::Error)]
pub enum JsonError {
    #[error(transparent)]
    Io(#[from] PathIoError),
    #[error("{} is not valid JSON: {source}", path.display())]
    Parse {
        path: PathBuf,
        source: serde_json::Error,
    },
    #[error("cannot encode {}: {source}", path.display())]
    Encode {
        path: PathBuf,
        source: serde_json::Error,
    },
}

#[inline]
pub fn render_json<T>(value: &T) -> Result<String, serde_json::Error>
where
    T: serde::Serialize + ?Sized,
{
    let mut text = serde_json::to_string_pretty(value)?;
    text.push('\n');
    Ok(text)
}

#[must_use]
#[inline]
pub fn render_formatted(value: &Value) -> String {
    let mut text = String::new();
    push_formatted(&mut text, value, 0, 0);
    text.push('\n');
    text
}

fn push_formatted(text: &mut String, value: &Value, depth: usize, taken: usize) {
    let inner = depth.saturating_add(1);
    match *value {
        Value::Object(ref map) if !map.is_empty() => {
            let entries = map.iter().map(|(name, child)| {
                let name = format!("{}: ", Value::from(name.as_str()));
                (name, child)
            });
            push_lines(text, ['{', '}'], entries, inner);
        }
        Value::Array(ref items) if !items.is_empty() => {
            let line = items
                .iter()
                .all(|item| !item.is_array() && !item.is_object())
                .then(|| items.iter().map(Value::to_string).collect::<Vec<_>>())
                .map(|items| format!("[{}]", items.join(", ")));
            let left = LINE_WIDTH
                .saturating_sub(depth.saturating_mul(TAB_WIDTH))
                .saturating_sub(taken);
            match line {
                Some(line) if line.chars().count() <= left => text.push_str(&line),
                _ => push_lines(
                    text,
                    ['[', ']'],
                    items.iter().map(|item| (String::new(), item)),
                    inner,
                ),
            }
        }
        _ => text.push_str(&value.to_string()),
    }
}

fn push_lines<'value>(
    text: &mut String,
    [open, close]: [char; 2],
    entries: impl Iterator<Item = (String, &'value Value)>,
    depth: usize,
) {
    text.push(open);
    let mut entries = entries.peekable();
    while let Some((name, child)) = entries.next() {
        let comma = if entries.peek().is_some() { "," } else { "" };
        text.push('\n');
        text.push_str(&"\t".repeat(depth));
        text.push_str(&name);
        let taken = name.chars().count().saturating_add(comma.len());
        push_formatted(text, child, depth, taken);
        text.push_str(comma);
    }
    text.push('\n');
    text.push_str(&"\t".repeat(depth.saturating_sub(1)));
    text.push(close);
}

#[inline]
pub fn read_json_bytes<T>(path: &Path) -> Result<(Vec<u8>, T), JsonError>
where
    T: serde::de::DeserializeOwned,
{
    let bytes = path_io::read(path)?;
    let value = serde_json::from_slice(&bytes).map_err(|source| JsonError::Parse {
        path: path.to_path_buf(),
        source,
    })?;
    Ok((bytes, value))
}

#[inline]
pub fn read_json<T>(path: &Path) -> Result<T, JsonError>
where
    T: serde::de::DeserializeOwned,
{
    read_json_bytes(path).map(|(_, value)| value)
}

#[inline]
pub fn write_json<T>(path: &Path, value: &T) -> Result<(), JsonError>
where
    T: serde::Serialize + ?Sized,
{
    let text = render_json(value).map_err(|source| JsonError::Encode {
        path: path.to_path_buf(),
        source,
    })?;
    crate::write_dx_file(path, text.as_bytes()).map_err(|source| {
        JsonError::Io(PathIoError::Write {
            path: path.to_path_buf(),
            source,
        })
    })
}

#[cfg(test)]
#[path = "json_tests.rs"]
mod tests;
