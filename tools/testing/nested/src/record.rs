use alloc::collections::BTreeSet;
use prost::Message;

#[derive(Clone, PartialEq, Message)]
struct Event {
    #[prost(bytes = "vec", optional, tag = "2")]
    context: Option<Vec<u8>>,
}

#[must_use]
#[inline]
pub fn contexts(log: &[u8]) -> Vec<String> {
    let mut found = BTreeSet::new();
    let mut rest = log;
    while let Ok(len) = prost::decode_length_delimiter(&mut rest) {
        let Some((body, tail)) = rest.split_at_checked(len) else {
            break;
        };
        rest = tail;
        if let Ok(Event {
            context: Some(context),
        }) = Event::decode(body)
        {
            let _new = found.insert(String::from_utf8_lossy(&context).into_owned());
        }
    }
    found.into_iter().collect()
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
        assert_eq!(contexts(&log), ["@@a//:r", "@@x//:r"]);
        assert_eq!(contexts(&[]), Vec::<String>::new());
    }

    #[test]
    fn a_truncated_log_keeps_what_was_read() {
        for tail in [&[9, 1][..], &[0x80]] {
            let log = [event(b"@@a//:r"), tail.to_vec()].concat();
            assert_eq!(contexts(&log), ["@@a//:r"], "{tail:?}");
        }
    }

    #[test]
    fn an_event_with_an_unknown_wire_type_is_skipped() {
        let log = [vec![2, 0x0e, 1], event(b"@@a//:r")].concat();
        assert_eq!(contexts(&log), ["@@a//:r"]);
    }
}
