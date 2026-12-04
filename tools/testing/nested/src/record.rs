use alloc::collections::BTreeSet;
use core::fmt::Write as _;

const CONTEXT: u64 = 2;
const DOWNLOAD: u64 = 4;
const DOWNLOAD_AND_EXTRACT: u64 = 5;

struct Reader<'bytes> {
    bytes: &'bytes [u8],
}

impl<'bytes> Reader<'bytes> {
    fn field(&mut self) -> Option<(u64, &'bytes [u8])> {
        let tag = self.varint()?;
        let payload: &[u8] = match tag & 7 {
            0 => self.varint().and(Some(&[][..]))?,
            1 => self.take(8)?,
            2 => {
                let len = self.varint()?;
                self.take(len)?
            }
            5 => self.take(4)?,
            _ => return None,
        };
        let kept = if tag & 7 == 2 { payload } else { &[] };
        Some((tag >> 3, kept))
    }

    fn take(&mut self, len: u64) -> Option<&'bytes [u8]> {
        let count = usize::try_from(len).ok()?;
        if count > self.bytes.len() {
            return None;
        }
        let (head, rest) = self.bytes.split_at(count);
        self.bytes = rest;
        Some(head)
    }
    fn varint(&mut self) -> Option<u64> {
        let mut value = 0u64;
        for shift in (0i32..64i32).step_by(7) {
            let (&byte, rest) = self.bytes.split_first()?;
            self.bytes = rest;
            value |= u64::from(byte & 0x7f) << shift;
            if byte & 0x80 == 0 {
                return Some(value);
            }
        }
        None
    }
}

struct Download {
    digest: Option<String>,
    url: Option<String>,
}

fn parse_download(message: &[u8], integrity: u64) -> Option<Download> {
    let mut reader = Reader { bytes: message };
    let mut url = None;
    let mut sha256 = String::new();
    let mut sri = String::new();
    while !reader.bytes.is_empty() {
        let (number, payload) = reader.field()?;
        let text = || String::from_utf8_lossy(payload).into_owned();
        match number {
            1 if url.is_none() => url = Some(text()),
            3 => sha256 = text(),
            n if n == integrity => sri = text(),
            _ => {}
        }
    }
    let digest = if sha256.is_empty() {
        integrity_hex(&sri)
    } else {
        Some(sha256)
    };
    Some(Download { digest, url })
}

fn download(message: &[u8], integrity: u64) -> Option<(String, String)> {
    let Download { url, digest } = parse_download(message, integrity)?;
    Some((url?, digest?))
}

/// Downloads.
#[must_use]
#[inline]
pub fn downloads(log: &[u8]) -> Vec<(String, String)> {
    let mut found = BTreeSet::new();
    let mut reader = Reader { bytes: log };
    while !reader.bytes.is_empty() {
        let Some(len) = reader.varint() else { break };
        let Some(event) = reader.take(len) else { break };
        let mut fields = Reader { bytes: event };
        while !fields.bytes.is_empty() {
            let Some((number, payload)) = fields.field() else {
                break;
            };
            let entry = match number {
                DOWNLOAD => download(payload, 5),
                DOWNLOAD_AND_EXTRACT => download(payload, 6),
                _ => None,
            };
            found.extend(entry);
        }
    }
    found.into_iter().collect()
}

/// Contexts.
#[must_use]
#[inline]
pub fn contexts(log: &[u8]) -> Vec<String> {
    let mut found = BTreeSet::new();
    let mut reader = Reader { bytes: log };
    while !reader.bytes.is_empty() {
        let Some(len) = reader.varint() else { break };
        let Some(event) = reader.take(len) else { break };
        let mut fields = Reader { bytes: event };
        while !fields.bytes.is_empty() {
            let Some((number, payload)) = fields.field() else {
                break;
            };
            if number == CONTEXT {
                found.extend([String::from_utf8_lossy(payload).into_owned()]);
            }
        }
    }
    found.into_iter().collect()
}

fn algorithm(digest: &str) -> Option<&'static str> {
    if !digest
        .bytes()
        .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    {
        return None;
    }
    match digest.len() {
        64 => Some("sha256"),
        96 => Some("sha384"),
        128 => Some("sha512"),
        _ => None,
    }
}

fn base64_value(byte: u8) -> Option<u32> {
    match byte {
        b'A'..=b'Z' => Some(u32::from(byte.wrapping_sub(b'A'))),
        b'a'..=b'z' => Some(u32::from(byte.wrapping_sub(b'a')).saturating_add(26)),
        b'0'..=b'9' => Some(u32::from(byte.wrapping_sub(b'0')).saturating_add(52)),
        b'+' => Some(62),
        b'/' => Some(63),
        _ => None,
    }
}

fn integrity_hex(integrity: &str) -> Option<String> {
    let (name, encoded) = integrity.split_once('-')?;
    let trimmed = encoded.trim_end_matches('=');
    let mut bits = 0u32;
    let mut count = 0u32;
    let mut hex = String::new();
    for byte in trimmed.bytes() {
        bits = (bits << 6i32) | base64_value(byte)?;
        count = count.saturating_add(6);
        if count >= 8 {
            count = count.saturating_sub(8);
            write!(hex, "{:02x}", (bits >> count) & 0xff).ok()?;
        }
    }
    (algorithm(&hex) == Some(name)).then_some(hex)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn field(number: u8, payload: &[u8]) -> Vec<u8> {
        let mut out = vec![
            (number << 3i32) | 2,
            u8::try_from(payload.len()).expect("short"),
        ];
        out.extend_from_slice(payload);
        out
    }

    fn event(number: u8, message: &[u8]) -> Vec<u8> {
        let mut inner = field(1, b"location");
        inner.extend(field(number, message));
        let mut out = vec![u8::try_from(inner.len()).expect("short")];
        out.extend(inner);
        out
    }

    fn sha() -> String {
        "4e50948f".repeat(8)
    }

    #[test]
    fn reads_the_sorted_unique_contexts() {
        let with = |context: &[u8]| {
            let mut inner = field(1, b"location");
            inner.extend(field(2, context));
            let mut out = vec![u8::try_from(inner.len()).expect("short")];
            out.extend(inner);
            out
        };
        let mut log = with(b"@@x//:r");
        log.extend(with(b"@@a//:r"));
        log.extend(with(b"@@x//:r"));
        assert_eq!(contexts(&log), ["@@a//:r", "@@x//:r"]);
        assert_eq!(contexts(&[]), Vec::<String>::new());
    }

    #[test]
    fn reads_download_and_download_and_extract() {
        let mut first = field(1, b"https://a/x");
        first.extend(field(1, b"https://mirror/x"));
        first.extend(field(3, sha().as_bytes()));
        let mut second = field(1, b"https://b/y");
        second.extend(field(3, sha().as_bytes()));
        let mut log = event(4, &first);
        log.extend(event(5, &second));
        assert_eq!(
            downloads(&log),
            vec![
                ("https://a/x".to_owned(), sha()),
                ("https://b/y".to_owned(), sha()),
            ]
        );
    }

    #[test]
    fn falls_back_to_the_integrity_and_skips_unchecked_downloads() {
        let mut with_integrity = field(1, b"https://a/x");
        with_integrity.extend(field(
            5,
            ["sha256-Tk6Uj7uFZLijo7PzGzz", "+z9y+0mP2eoEw+32y+KHwEGM="]
                .concat()
                .as_bytes(),
        ));
        let unchecked = field(1, b"https://c/z");
        let mut log = event(4, &with_integrity);
        log.extend(event(4, &unchecked));
        let found = downloads(&log);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].0, "https://a/x");
        assert_eq!(found[0].1.len(), 64);
    }

    #[test]
    fn a_truncated_log_keeps_what_was_read() {
        let mut message = field(1, b"https://a/x");
        message.extend(field(3, sha().as_bytes()));
        let mut log = event(4, &message);
        log.extend([9, 1]);
        assert_eq!(downloads(&log).len(), 1);
    }
}
