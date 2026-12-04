//! The aarch64 builtins archive keeps one `lse_<pat>_<size>_<model>.o` per atomic helper.

<<<<<<< HEAD
extern crate alloc;

#[cfg(test)]
mod tests {
    use alloc::collections::BTreeSet;
    use std::fs;

    fn tail(bytes: &[u8], from: usize) -> &[u8] {
        bytes.get(from..).unwrap_or_default()
    }

    fn digits(bytes: &[u8], from: usize) -> usize {
        tail(bytes, from)
            .iter()
            .take_while(|byte| byte.is_ascii_digit())
            .count()
    }

    fn after_underscore_digits(bytes: &[u8], at: usize) -> Option<usize> {
        if bytes.get(at) != Some(&b'_') {
            return None;
        }
        let digits_start = at.checked_add(1)?;
        digits_start.checked_add(digits(bytes, digits_start))
    }

    fn member_at(bytes: &[u8], start: usize) -> Option<usize> {
        let name_start = start.checked_add(b"lse_".len())?;
        let name_end = name_start.checked_add(
            tail(bytes, name_start)
                .iter()
                .take_while(|byte| byte.is_ascii_lowercase())
                .count(),
        )?;
        let size_end = after_underscore_digits(bytes, name_end)?;
        let model_end = after_underscore_digits(bytes, size_end)?;
        if tail(bytes, model_end).starts_with(b".pic.o") {
            model_end.checked_add(b".pic.o".len())
        } else {
            None
        }
    }

    fn members(bytes: &[u8]) -> BTreeSet<Vec<u8>> {
        let mut found = BTreeSet::new();
        let mut at = 0_usize;
        while let Some(rest) = bytes.get(at..) {
            if rest.starts_with(b"lse_")
                && let Some(end) = member_at(bytes, at)
            {
                found.extend([bytes.get(at..end).unwrap_or_default().to_vec()]);
=======
#[cfg(test)]
mod tests {

    extern crate alloc;

    use alloc::collections::BTreeSet;
    use std::fs;

    fn digits(bytes: &[u8], from: usize) -> usize {
        bytes[from..]
            .iter()
            .take_while(|byte| byte.is_ascii_digit())
            .count()
    }

    fn member_at(bytes: &[u8], start: usize) -> Option<usize> {
        let mut at = start.checked_add(b"lse_".len())?;
        at = at.checked_add(
            bytes[at..]
                .iter()
                .take_while(|byte| byte.is_ascii_lowercase())
                .count(),
        )?;
        if bytes.get(at) != Some(&b'_') {
            return None;
        }
        at = at
            .checked_add(1)?
            .checked_add(digits(bytes, at.checked_add(1)?))?;
        if bytes.get(at) != Some(&b'_') {
            return None;
        }
        at = at
            .checked_add(1)?
            .checked_add(digits(bytes, at.checked_add(1)?))?;
        let end = at.checked_add(b".pic.o".len())?;
        bytes[at..].starts_with(b".pic.o").then_some(end)
    }

    fn members(bytes: &[u8]) -> BTreeSet<Vec<u8>> {
        let mut found = BTreeSet::new();
        let mut at = 0;
        while at < bytes.len().saturating_sub(3) {
            if bytes[at..].starts_with(b"lse_")
                && let Some(end) = member_at(bytes, at)
            {
                let _new = found.insert(bytes[at..end].to_vec());
>>>>>>> origin/main
                at = end;
                continue;
            }
            at = at.saturating_add(1);
        }
        found
    }

    #[test]
    fn the_archive_has_every_lse_helper() {
        let archive = dx_testing::env_file("DX_AARCH64_BUILTINS");
        let bytes =
            fs::read(&archive).unwrap_or_else(|error| panic!("{}: {error}", archive.display()));
        let count = members(&bytes).len();
        assert_eq!(
            count,
<<<<<<< HEAD
            125_usize,
=======
            125,
>>>>>>> origin/main
            "{} has {count} lse_*.o members, want 125",
            archive.display()
        );
    }
}
