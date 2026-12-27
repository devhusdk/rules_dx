use crate::layout::Layout;

pub(crate) fn scan(text: &str) -> Option<Layout> {
    let bytes = text.as_bytes();
    let mut layout = Layout {
        line_starts: vec![0],
        ..Layout::default()
    };
    let mut at = 0_usize;
    while let Some(&byte) = bytes.get(at) {
        let next = at.saturating_add(1);
        match (byte, bytes.get(next)) {
            (b'\n', _) => {
                let start = at.saturating_sub(usize::from(text.get(..at)?.ends_with('\r')));
                layout.open_ends.push(start..next);
                layout.line_starts.push(next);
                at = next;
            }
            (b'/', Some(b'/')) => {
                let line = text.get(at..)?.lines().next()?;
                let end = at.saturating_add(line.len());
                layout.comments.push(at..end);
                at = end;
            }
            (b'/', Some(b'*')) => {
                let inside = next.saturating_add(1);
                let length = text.get(inside..)?.find("*/")?;
                at = layout.join(text, at, inside.saturating_add(length).saturating_add(2))?;
            }
            (b'`', _) => {
                let length = text.get(next..)?.find('`')?;
                at = layout.join(text, at, next.saturating_add(length).saturating_add(1))?;
            }
            (b'"' | b'\'', _) => at = quoted_end(bytes, next, byte)?,
            _ => at = next,
        }
    }
    layout.open_ends.push(text.len()..text.len());
    Some(layout)
}

fn quoted_end(bytes: &[u8], mut at: usize, quote: u8) -> Option<usize> {
    loop {
        let byte = *bytes.get(at)?;
        at = at.saturating_add(if byte == b'\\' { 2 } else { 1 });
        if byte == b'\n' {
            return None;
        }
        if byte == quote {
            return Some(at);
        }
    }
}

pub(crate) fn is_cgo_import(line: &str) -> bool {
    let line = line.trim_start();
    let path = line.strip_prefix("import").unwrap_or(line).trim_start();
    path.strip_prefix("\"C\"").is_some_and(|rest| {
        let rest = rest.trim_start();
        rest.is_empty() || rest.starts_with([';', '/'])
    })
}

pub(crate) fn is_directive(comment: &str) -> bool {
    let word = |ch: char| ch.is_ascii_lowercase() || ch.is_ascii_digit();
    let Some((name, rest)) = comment
        .strip_prefix("//")
        .and_then(|text| text.split_once(':'))
    else {
        return false;
    };
    !name.is_empty() && name.chars().all(word) && rest.starts_with(word)
}
