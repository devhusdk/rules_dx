//! Native library of the `adopt_android` fixture.

const MOD: u32 = 0xFFF1;

const fn bytes<'a>(ptr: *const u8, len: usize) -> &'a [u8] {
    if ptr.is_null() || len == 0 {
        return &[];
    }
    // SAFETY: the exported entry points require a non-null `ptr` valid for reads of `len` bytes; null and empty input returned above.
    unsafe { core::slice::from_raw_parts(ptr, len) }
}

/// Counts the whitespace-separated words in the data.
#[must_use]
#[inline]
pub fn word_count(data: &[u8]) -> usize {
    data.split(u8::is_ascii_whitespace)
        .filter(|word| !word.is_empty())
        .count()
}

/// Computes the Adler-32 checksum of the data.
#[must_use]
#[inline]
pub fn adler32(data: &[u8]) -> u32 {
    let (mut sum_low, mut sum_high) = (1u32, 0u32);
    for byte in data {
        sum_low = (sum_low + u32::from(*byte)) % MOD;
        sum_high = (sum_high + sum_low) % MOD;
    }
    (sum_high << 16) | sum_low
}

/// C entry point of `word_count` over a raw buffer.
#[unsafe(no_mangle)]
pub extern "C" fn adopt_word_count(ptr: *const u8, len: usize) -> usize {
    word_count(bytes(ptr, len))
}

/// C entry point of `adler32` over a raw buffer.
#[unsafe(no_mangle)]
pub extern "C" fn adopt_adler32(ptr: *const u8, len: usize) -> u32 {
    adler32(bytes(ptr, len))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_words() {
        assert_eq!(word_count(b"  one two\nthree "), 3);
        assert_eq!(word_count(b""), 0);
    }

    #[test]
    fn checksums_like_adler32() {
        assert_eq!(adler32(b"Wikipedia"), 0x11e6_0398);
        assert_eq!(adler32(b""), 1);
    }

    #[test]
    fn c_entry_points_match() {
        let text = b"hello world";
        assert_eq!(adopt_word_count(text.as_ptr(), text.len()), 2);
        assert_eq!(adopt_adler32(text.as_ptr(), text.len()), adler32(text));
        assert_eq!(adopt_word_count(core::ptr::null(), 4), 0);
    }
}
