//! Reads git's index file, so that a look at a usual checkout needs no `git ls-files`. Git describes the format in
//! `Documentation/gitformat-index.txt`.

const ASSUME_UNCHANGED: u16 = 0x8000;
const EXTENDED: u16 = 0x4000;
const NAME_LEN: u16 = 0x0fff;
/// In the second flag word, which only an entry with `EXTENDED` has.
const SKIP_WORKTREE: u16 = 0x4000;

const CHECKSUM_BYTES: usize = 20;
const TIMES_AND_INODE_BYTES: usize = 24;
const OWNER_SIZE_AND_ID_BYTES: usize = 32;

/// Whether every entry is a file whose changes `git status` shows: no submodule, and nothing marked assume-unchanged
/// or skip-worktree. An index that this cannot read to its end, such as one with SHA-256 ids, is not plain either, so
/// a caller has to ask git about it.
pub(super) fn is_plain(index: &[u8]) -> bool {
    read_plain(index).is_some()
}

fn read_plain(index: &[u8]) -> Option<()> {
    let (signature, rest) = index.split_first_chunk::<4>()?;
    let (version, rest) = number(rest)?;
    let (count, mut rest) = number(rest)?;
    if signature != b"DIRC" || !(2..=4).contains(&version) {
        return None;
    }
    let mut name_len = 0;
    for _ in 0..count {
        (name_len, rest) = plain_entry(rest, version, name_len)?;
    }
    while rest.len() > CHECKSUM_BYTES {
        rest = after_optional_extension(rest)?;
    }
    (rest.len() == CHECKSUM_BYTES).then_some(())
}

/// Returns the length of the entry's name and the bytes after the entry.
fn plain_entry(entry: &[u8], version: u32, previous_name_len: usize) -> Option<(usize, &[u8])> {
    let (_times_and_inode, rest) = entry.split_at_checked(TIMES_AND_INODE_BYTES)?;
    let (mode, rest) = number(rest)?;
    let (_owner_size_and_id, rest) = rest.split_at_checked(OWNER_SIZE_AND_ID_BYTES)?;
    let (flags, mut rest) = flag_word(rest)?;
    if !matches!(mode, 0o100_644 | 0o100_755 | 0o120_000) || flags & ASSUME_UNCHANGED != 0 {
        return None;
    }
    if flags & EXTENDED != 0 {
        let (extended, after) = flag_word(rest)?;
        if extended & SKIP_WORKTREE != 0 {
            return None;
        }
        rest = after;
    }
    // Version 4 stores how much of the previous name to drop, then what to add to it.
    let mut shared = 0;
    if version == 4 {
        let (dropped, after) = offset(rest)?;
        shared = previous_name_len.checked_sub(dropped)?;
        rest = after;
    }
    let stored = rest.iter().position(|byte| *byte == 0)?;
    let name_len = shared.checked_add(stored)?;
    if name_len.min(usize::from(NAME_LEN)) != usize::from(flags & NAME_LEN) {
        return None;
    }
    let name_end = entry
        .len()
        .checked_sub(rest.len())
        .and_then(|start| start.checked_add(stored))?;
    // The versions before 4 end an entry with one to eight NUL bytes, so that its length is a multiple of eight.
    let end = if version == 4 {
        name_end.checked_add(1)?
    } else {
        name_end.checked_add(8)? & !7
    };
    Some((name_len, entry.split_at_checked(end)?.1))
}

fn after_optional_extension(bytes: &[u8]) -> Option<&[u8]> {
    let (signature, rest) = bytes.split_first_chunk::<4>()?;
    let (len, body) = number(rest)?;
    // Why: a reader may skip an extension only if its name starts with a capital. "link" keeps entries in another file
    // and "sdir" lists directories.
    if !signature.first()?.is_ascii_uppercase() {
        return None;
    }
    Some(body.split_at_checked(usize::try_from(len).ok()?)?.1)
}

fn number(bytes: &[u8]) -> Option<(u32, &[u8])> {
    let (head, rest) = bytes.split_first_chunk()?;
    Some((u32::from_be_bytes(*head), rest))
}

fn flag_word(bytes: &[u8]) -> Option<(u16, &[u8])> {
    let (head, rest) = bytes.split_first_chunk()?;
    Some((u16::from_be_bytes(*head), rest))
}

/// The variable-length number of git's pack format: seven bits a byte, plus one for each byte that follows.
fn offset(bytes: &[u8]) -> Option<(usize, &[u8])> {
    let (mut byte, mut rest) = bytes.split_first()?;
    let mut value = usize::from(byte & 0x7f);
    while byte & 0x80 != 0 {
        (byte, rest) = rest.split_first()?;
        value = value
            .checked_add(1)?
            .checked_mul(0x80)?
            .checked_add(usize::from(byte & 0x7f))?;
    }
    Some((value, rest))
}
