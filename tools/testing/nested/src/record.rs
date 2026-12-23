use alloc::collections::BTreeSet;
use prost::{DecodeError, Message};
use std::fs;
use std::io::ErrorKind;
use std::path::Path;

#[derive(Clone, PartialEq, Message)]
struct Event {
    #[prost(string, optional, tag = "2")]
    context: Option<String>,
}

#[inline]
pub fn contexts(log: &Path) -> Result<Vec<String>, String> {
    let bytes = match fs::read(log) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == ErrorKind::NotFound => Vec::new(),
        Err(error) => return Err(format!("read {}: {error}", log.display())),
    };
    decode(&bytes).map_err(|error| format!("{}: {error}", log.display()))
}

fn decode(log: &[u8]) -> Result<Vec<String>, DecodeError> {
    let mut found = BTreeSet::new();
    let mut rest = log;
    while !rest.is_empty() {
        found.extend(Event::decode_length_delimited(&mut rest)?.context);
    }
    Ok(found.into_iter().collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn event(context: &[u8]) -> Vec<u8> {
        let mut out = vec![u8::try_from(context.len() + 5).expect("short")];
        out.extend(b"\x0a\x01l");
        out.extend([0x12, u8::try_from(context.len()).expect("short")]);
        out.extend(context);
        out
    }

    #[test]
    fn reads_the_sorted_unique_contexts() {
        let log = [event(b"@@x//:r"), event(b"@@a//:r"), event(b"@@x//:r")].concat();
        assert_eq!(decode(&log).unwrap(), ["@@a//:r", "@@x//:r"]);
        assert_eq!(decode(&[]).unwrap(), Vec::<String>::new());
    }

    #[test]
    fn an_event_that_cannot_be_read_is_an_error() {
        for (broken, reason) in [
            (&[9, 1][..], "underflow"),
            (&[0x80], "varint"),
            (&[2, 0x08, 0x80], "varint"),
            (&[2, 0x0e, 1], "wire type"),
        ] {
            for log in [
                [event(b"@@a//:r"), broken.to_vec()].concat(),
                broken.to_vec(),
            ] {
                let error = decode(&log).unwrap_err().to_string();
                assert!(error.contains(reason), "{log:?}: {error}");
            }
        }
    }

    #[test]
    fn only_an_absent_log_counts_as_empty() {
        let scratch = dx_test_scratch::tempdir("nested-record-");
        assert_eq!(
            contexts(&scratch.path().join("absent.log")).unwrap(),
            Vec::<String>::new()
        );
        let error = contexts(scratch.path()).unwrap_err();
        assert!(error.starts_with("read "), "{error}");
    }
}
