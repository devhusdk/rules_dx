use crate::Error;
use core::ops::Range;
use core::slice::SliceIndex;

pub(crate) fn part<R>(text: &str, range: R) -> Result<&str, Error>
where
    R: SliceIndex<str, Output = str>,
{
    text.get(range)
        .ok_or_else(|| Error::new("edit offset is out of range"))
}

pub(crate) fn replace(text: &str, range: Range<usize>, new: &str) -> Result<String, Error> {
    Ok([part(text, ..range.start)?, new, part(text, range.end..)?].concat())
}

pub(crate) fn eol(text: &str) -> &'static str {
    if text.contains("\r\n") { "\r\n" } else { "\n" }
}

pub(crate) const BOM: char = '\u{feff}';

fn bare(line: &str) -> &str {
    line.trim_end_matches(['\r', '\n'])
}

#[inline]
#[must_use]
pub fn like_original(old: &str, new: &str) -> String {
    let body = old.strip_prefix(BOM);
    let mark = body.map(|_| BOM).into_iter();
    let old = body.unwrap_or(old);
    let new = new.strip_prefix(BOM).unwrap_or(new);
    if !old.contains("\r\n") {
        return mark.chain(new.chars()).collect();
    }
    let old_lines: Vec<&str> = old.split_inclusive('\n').collect();
    let new_lines: Vec<&str> = new.split_inclusive('\n').collect();
    let same = |pair: &(&&str, &&str)| bare(pair.0) == bare(pair.1);
    let head = old_lines.iter().zip(&new_lines).take_while(same).count();
    let shorter = old_lines.len().min(new_lines.len());
    let tail = old_lines
        .iter()
        .rev()
        .zip(new_lines.iter().rev())
        .take(shorter.saturating_sub(head))
        .take_while(same)
        .count();
    let changed = new_lines
        .iter()
        .take(new_lines.len().saturating_sub(tail))
        .skip(head)
        .map(|line| match line.strip_suffix('\n') {
            Some(start) if !start.ends_with('\r') => format!("{start}\r\n"),
            _ => (*line).to_owned(),
        });
    let kept = old_lines
        .iter()
        .take(head)
        .map(|line| (*line).to_owned())
        .chain(changed)
        .chain(
            old_lines
                .iter()
                .skip(old_lines.len().saturating_sub(tail))
                .map(|line| (*line).to_owned()),
        )
        .collect::<String>();
    mark.chain(kept.chars()).collect()
}

pub(crate) fn line_of(text: &str, at: usize) -> usize {
    text.bytes()
        .take(at)
        .filter(|byte| *byte == b'\n')
        .count()
        .saturating_add(1)
}

pub(crate) fn line_start(text: &str, at: usize) -> Result<usize, Error> {
    Ok(part(text, ..at)?
        .rfind('\n')
        .map_or(0, |index| index.saturating_add(1)))
}

pub(crate) fn line_end(text: &str, at: usize) -> Result<usize, Error> {
    Ok(part(text, at..)?.find('\n').map_or(text.len(), |index| {
        at.saturating_add(index).saturating_add(1)
    }))
}

pub(crate) fn indent(text: &str, at: usize) -> Result<&str, Error> {
    let line = part(text, line_start(text, at)?..at)?;
    let blank = line
        .find(|ch: char| !ch.is_whitespace())
        .unwrap_or(line.len());
    part(line, ..blank)
}

pub(crate) fn append(
    text: &str,
    close: usize,
    last: &Range<usize>,
    entry: &str,
) -> Result<String, Error> {
    let rest = part(text, last.end..close)?;
    let has_comma = rest.trim_start().starts_with(',');
    let own_line = part(text, line_start(text, last.start)?..last.start)?
        .trim()
        .is_empty();
    if !own_line {
        let (at, new) = if has_comma {
            let comma = rest.find(',').unwrap_or_default().saturating_add(1);
            (last.end.saturating_add(comma), format!(" {entry},"))
        } else {
            (last.end, format!(", {entry}"))
        };
        return replace(text, at..at, &new);
    }
    let lead = format!("{}{}", eol(text), indent(text, last.start)?);
    let line = rest.split('\n').next().unwrap_or_default();
    let line = line.strip_suffix('\r').unwrap_or(line);
    let comment = if rest.contains('\n') { line } else { "" };
    let new = if has_comma {
        format!("{comment}{lead}{entry},")
    } else {
        format!(",{comment}{lead}{entry}")
    };
    replace(text, last.end..last.end.saturating_add(comment.len()), &new)
}

pub(crate) fn cut(text: &str, list: &Range<usize>, item: &Range<usize>) -> Result<String, Error> {
    let before = part(text, list.start..item.start)?;
    let after = part(text, item.end..list.end)?;
    let is_first = before.trim_end().len() <= 1;
    let blank = after.len().saturating_sub(after.trim_start().len());
    let comma = after
        .trim_start()
        .starts_with(',')
        .then(|| item.end.saturating_add(blank).saturating_add(1));
    let is_last = part(text, comma.unwrap_or(item.end)..list.end)?
        .trim()
        .len()
        <= 1;
    if is_first && is_last {
        let start = list.start.saturating_add(1);
        return replace(text, start..list.end.saturating_sub(1), "");
    }
    let start = line_start(text, item.start)?;
    let own_line = start > list.start && part(text, start..item.start)?.trim().is_empty();
    let tail = part(text, comma.unwrap_or(item.end)..)?;
    let line = tail.split_inclusive('\n').next().unwrap_or_default();
    let rest = line.trim();
    if own_line && (rest.is_empty() || rest.starts_with('#')) {
        let end = comma.unwrap_or(item.end).saturating_add(line.len());
        let without = replace(text, start..end, "")?;
        let kept = before.trim_end();
        if comma.is_none() && kept.ends_with(',') {
            let at = list.start.saturating_add(kept.len()).saturating_sub(1);
            return replace(&without, at..at.saturating_add(1), "");
        }
        return Ok(without);
    }
    if let Some(end) = comma {
        let spaces = tail
            .len()
            .saturating_sub(tail.trim_start_matches(' ').len());
        return replace(text, item.start..end.saturating_add(spaces), "");
    }
    let kept = before.trim_end();
    let kept = kept.strip_suffix(',').unwrap_or(kept);
    replace(text, list.start.saturating_add(kept.len())..item.end, "")
}
