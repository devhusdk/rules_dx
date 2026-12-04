use prost::Message;
use alloc::collections::BTreeSet;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
/// Order violation.
pub enum OrderViolation {
    /// The duplicate case.
    Duplicate,
    /// The unsorted case.
    Unsorted,
}

/// Check sorted next.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn check_sorted_next<T>(previous: Option<&T>, current: &T) -> Result<(), OrderViolation>
where
    T: Ord,
{
    match previous {
        Some(prev) if prev == current => Err(OrderViolation::Duplicate),
        Some(prev) if prev > current => Err(OrderViolation::Unsorted),
        _ => Ok(()),
    }
}

/// Check unique insert.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn check_unique_insert<T, E, D>(
    seen: &mut BTreeSet<T>,
    item: T,
    duplicate: D,
) -> Result<(), E>
where
    T: Ord,
    D: FnOnce(&T) -> E,
{
    if seen.contains(&item) {
        return Err(duplicate(&item));
    }
    let _fresh = seen.insert(item);
    Ok(())
}

/// Encode with validation.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn encode_with_validation<M, E, V>(msg: &M, validate: V) -> Result<Vec<u8>, E>
where
    M: Message,
    V: FnOnce(&M) -> Result<(), E>,
{
    validate(msg)?;
    Ok(msg.encode_to_vec())
}

/// Decode with validation.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn decode_with_validation<M, E, V, D>(
    bytes: &[u8],
    validate: V,
    map_decode_error: D,
) -> Result<M, E>
where
    M: Message + Default,
    V: Fn(&M) -> Result<(), E>,
    D: FnOnce(String) -> E,
{
    let msg = M::decode(bytes).map_err(|error| map_decode_error(error.to_string()))?;
    validate(&msg)?;
    Ok(msg)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sorted_next_accepts_first_and_ascending() {
        assert_eq!(check_sorted_next::<String>(None, &"a".to_owned()), Ok(()));
        assert_eq!(
            check_sorted_next(Some(&"a".to_owned()), &"b".to_owned()),
            Ok(())
        );
    }

    #[test]
    fn sorted_next_reports_duplicate_and_unsorted() {
        assert_eq!(
            check_sorted_next(Some(&"a".to_owned()), &"a".to_owned()),
            Err(OrderViolation::Duplicate)
        );
        assert_eq!(
            check_sorted_next(Some(&"b".to_owned()), &"a".to_owned()),
            Err(OrderViolation::Unsorted)
        );
    }

    #[test]
    fn encode_runs_the_validator_before_encoding() {
        assert_eq!(
            encode_with_validation(&(), |_| Ok::<_, &str>(())),
            Ok(vec![])
        );
        assert_eq!(encode_with_validation(&(), |_| Err("bad")), Err("bad"));
    }

    #[test]
    fn decode_maps_malformed_bytes_and_runs_the_validator() {
        let ok: Result<(), String> = decode_with_validation(&[], |_| Ok(()), |text| text);
        assert_eq!(ok, Ok(()));
        let malformed: Result<(), String> =
            decode_with_validation(&[0xff], |_| Ok(()), |text| format!("decode: {text}"));
        assert!(malformed.unwrap_err().starts_with("decode: "));
        let invalid: Result<(), String> =
            decode_with_validation(&[], |_| Err("invalid".to_owned()), |text| text);
        assert_eq!(invalid, Err("invalid".to_owned()));
    }

    #[test]
    fn unique_insert_rejects_repeat_with_caller_error() {
        let mut seen = BTreeSet::new();
        assert_eq!(
            check_unique_insert(&mut seen, "a".to_owned(), |_| "dup"),
            Ok(())
        );
        assert_eq!(
            check_unique_insert(&mut seen, "a".to_owned(), |item| format!("dup:{item}")),
            Err("dup:a".to_owned())
        );
    }
}
