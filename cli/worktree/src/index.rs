const ASSUME_UNCHANGED: u16 = 0x8000;
const EXTENDED: u16 = 0x4000;
const NAME_LEN: u16 = 0x0fff;
const SKIP_WORKTREE_IN_EXTENDED: u16 = 0x4000;

const VERSION_THAT_SHARES_NAMES: u32 = 4;

const CHECKSUM_BYTES: usize = 20;
const TIMES_AND_INODE_BYTES: usize = 24;
const OWNER_SIZE_AND_ID_BYTES: usize = 32;
const PADDED_ENTRY_MULTIPLE: usize = 8;

pub(super) fn git_status_shows_every_change(index: &[u8]) -> bool {
    read_to_end_as_plain(index).is_some()
}

fn read_to_end_as_plain(index: &[u8]) -> Option<()> {
    let (signature, rest) = index.split_first_chunk::<4>()?;
    let (version, rest) = number(rest)?;
    let (count, mut rest) = number(rest)?;
    if signature != b"DIRC" || !(2..=VERSION_THAT_SHARES_NAMES).contains(&version) {
        return None;
    }
    let mut name_len = 0;
    for _ in 0..count {
        (name_len, rest) = name_len_and_bytes_after_entry(rest, version, name_len)?;
    }
    while rest.len() > CHECKSUM_BYTES {
        rest = after_optional_extension(rest)?;
    }
    (rest.len() == CHECKSUM_BYTES).then_some(())
}

fn name_len_and_bytes_after_entry(
    entry: &[u8],
    version: u32,
    previous_name_len: usize,
) -> Option<(usize, &[u8])> {
    let (_times_and_inode, rest) = entry.split_at_checked(TIMES_AND_INODE_BYTES)?;
    let (mode, rest) = number(rest)?;
    let (_owner_size_and_id, rest) = rest.split_at_checked(OWNER_SIZE_AND_ID_BYTES)?;
    let (flags, mut rest) = flag_word(rest)?;
    if !matches!(mode, 0o100_644 | 0o100_755 | 0o120_000) || flags & ASSUME_UNCHANGED != 0 {
        return None;
    }
    if flags & EXTENDED != 0 {
        let (extended, after) = flag_word(rest)?;
        if extended & SKIP_WORKTREE_IN_EXTENDED != 0 {
            return None;
        }
        rest = after;
    }
    let mut shared_with_previous = 0;
    if version == VERSION_THAT_SHARES_NAMES {
        let (dropped_from_previous, after) = pack_varint(rest)?;
        shared_with_previous = previous_name_len.checked_sub(dropped_from_previous)?;
        rest = after;
    }
    let stored = rest.iter().position(|byte| *byte == 0)?;
    let name_len = shared_with_previous.checked_add(stored)?;
    if name_len.min(usize::from(NAME_LEN)) != usize::from(flags & NAME_LEN) {
        return None;
    }
    let name_end = entry
        .len()
        .checked_sub(rest.len())
        .and_then(|start| start.checked_add(stored))?;
    let after_nul = name_end.checked_add(1)?;
    let end = if version == VERSION_THAT_SHARES_NAMES {
        after_nul
    } else {
        after_nul.checked_next_multiple_of(PADDED_ENTRY_MULTIPLE)?
    };
    Some((name_len, entry.split_at_checked(end)?.1))
}

fn after_optional_extension(bytes: &[u8]) -> Option<&[u8]> {
    let (signature, rest) = bytes.split_first_chunk::<4>()?;
    let (len, body) = number(rest)?;
    // Why: a reader may skip only an extension whose name starts with a capital; "link" and "sdir" change the entries.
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

fn pack_varint(bytes: &[u8]) -> Option<(usize, &[u8])> {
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
