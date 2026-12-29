use std::io;
use std::path::Path;

use sha2::{Digest as _, Sha256, Sha512};
use std::fs::File;

const FILE_CHUNK: usize = 64 << 10;

pub const DIGEST_LEN: usize = 32;

pub const SHA1_LEN: usize = 20;

pub type RawDigest = [u8; DIGEST_LEN];

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum DigestError {
    #[error("invalid digest {value:?}: want 64-character lowercase hex")]
    BadDigest { value: String },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Digest(pub RawDigest);

impl Digest {
    #[must_use]
    #[inline]
    pub const fn as_bytes(&self) -> &RawDigest {
        &self.0
    }

    #[must_use]
    #[inline]
    pub fn blake3(bytes: &[u8]) -> Self {
        Self(blake3(bytes))
    }

    #[must_use]
    #[inline]
    pub const fn into_bytes(self) -> RawDigest {
        self.0
    }

    #[must_use]
    #[inline]
    pub const fn new(bytes: RawDigest) -> Self {
        Self(bytes)
    }

    #[inline]
    pub fn parse_hex(text: &str) -> Result<Self, DigestError> {
        parse_hex(text).map(Self)
    }

    #[must_use]
    #[inline]
    pub fn to_hex(&self) -> String {
        to_hex(&self.0)
    }
}

impl From<RawDigest> for Digest {
    #[inline]
    fn from(bytes: RawDigest) -> Self {
        Self(bytes)
    }
}

impl From<Digest> for RawDigest {
    #[inline]
    fn from(digest: Digest) -> Self {
        digest.0
    }
}

#[derive(Debug, Default)]
pub struct Sha256Writer {
    hasher: Sha256,
}

impl Sha256Writer {
    #[must_use]
    #[inline]
    pub fn finish_hex(self) -> String {
        hex::encode(self.hasher.finalize())
    }

    #[must_use]
    #[inline]
    pub fn new() -> Self {
        Self::default()
    }
}

impl io::Write for Sha256Writer {
    #[inline]
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }

    #[inline]
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.hasher.update(buf);
        Ok(buf.len())
    }
}

#[must_use]
#[inline]
pub fn blake3(bytes: &[u8]) -> RawDigest {
    *blake3::hash(bytes).as_bytes()
}

#[inline]
pub fn blake3_file(path: &Path) -> io::Result<RawDigest> {
    let mut hasher = blake3::Hasher::new();
    let _hasher = hasher.update_reader(File::open(path)?)?;
    Ok(*blake3::Hasher::finalize(&hasher).as_bytes())
}

#[must_use]
#[inline]
pub fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hex::encode(hasher.finalize())
}

#[must_use]
#[inline]
pub fn sha512_hex(bytes: &[u8]) -> String {
    hex::encode(sha512(bytes))
}

#[must_use]
#[inline]
pub fn sha512(bytes: &[u8]) -> [u8; 64] {
    Sha512::digest(bytes).into()
}

#[must_use]
#[inline]
pub fn verify(expected_hex: &str, actual_hex: &str) -> bool {
    is_hex_any_case(expected_hex, DIGEST_LEN) && expected_hex.eq_ignore_ascii_case(actual_hex)
}

#[inline]
pub fn sha256_reader_hex(mut reader: impl io::Read) -> io::Result<String> {
    let mut sink = Sha256Writer::new();
    let mut buf = vec![0u8; FILE_CHUNK];
    loop {
        let read = match reader.read(&mut buf) {
            Ok(read) => read,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(error),
        };
        if read == 0 {
            break;
        }
        let Some(chunk) = buf.get(..read) else {
            return Err(io::ErrorKind::InvalidData.into());
        };
        io::Write::write_all(&mut sink, chunk)?;
    }
    Ok(sink.finish_hex())
}

#[must_use]
#[inline]
pub fn sha256sum_line(digest: &str, name: &str) -> String {
    format!("{digest}  {name}\n")
}

#[inline]
pub fn sha256_file_hex(path: &Path) -> io::Result<String> {
    sha256_reader_hex(File::open(path)?)
}

#[must_use]
#[inline]
pub fn is_hex(text: &str) -> bool {
    is_lower_hex(text, DIGEST_LEN)
}

#[must_use]
#[inline]
pub fn is_lower_hex(text: &str, byte_len: usize) -> bool {
    match hex::decode(text) {
        Ok(bytes) => bytes.len() == byte_len && hex::encode(&bytes) == text,
        Err(_) => false,
    }
}

#[must_use]
#[inline]
pub fn is_sha256_hex(text: &str) -> bool {
    is_lower_hex(text, DIGEST_LEN)
}

#[must_use]
#[inline]
pub fn is_sha256_hex_any_case(text: &str) -> bool {
    is_hex_any_case(text, DIGEST_LEN)
}

#[must_use]
#[inline]
pub fn is_sha256_digest(text: &str) -> bool {
    text.strip_prefix("sha256:")
        .is_some_and(is_sha256_hex_any_case)
}

#[must_use]
#[inline]
pub fn is_hex_any_case(text: &str, byte_len: usize) -> bool {
    match hex::decode(text) {
        Ok(bytes) => bytes.len() == byte_len,
        Err(_) => false,
    }
}

#[must_use]
#[inline]
pub fn is_commit_sha(text: &str) -> bool {
    is_hex_any_case(text, SHA1_LEN) || is_hex_any_case(text, DIGEST_LEN)
}

#[must_use]
#[inline]
pub fn to_hex(bytes: &[u8]) -> String {
    hex::encode(bytes)
}

#[inline]
pub fn parse_hex(text: &str) -> Result<RawDigest, DigestError> {
    let bad = || DigestError::BadDigest {
        value: text.to_owned(),
    };
    let bytes = hex::decode(text).ok().ok_or_else(bad)?;
    if bytes.len() != DIGEST_LEN || hex::encode(&bytes) != text {
        return Err(bad());
    }
    bytes.try_into().ok().ok_or_else(bad)
}

#[derive(Debug, Default)]
pub struct Fields(Vec<u8>);

impl Fields {
    #[must_use]
    pub const fn new() -> Self {
        Self(Vec::new())
    }

    pub fn field(&mut self, bytes: &[u8]) {
        self.0
            .extend_from_slice(&u64::try_from(bytes.len()).unwrap_or(u64::MAX).to_le_bytes());
        self.0.extend_from_slice(bytes);
    }

    pub fn stat(&mut self, path: &Path) {
        match file_stat(path) {
            Some((len, mtime)) => {
                self.field(&len.to_le_bytes());
                self.field(&mtime.to_le_bytes());
            }
            None => self.field(b"absent"),
        }
    }

    #[must_use]
    pub fn blake3(&self) -> RawDigest {
        blake3(&self.0)
    }
}

#[must_use]
pub fn file_stat(path: &Path) -> Option<(u64, u128)> {
    let metadata = std::fs::metadata(path).ok()?;
    let mtime = metadata
        .modified()
        .ok()
        .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |since| since.as_nanos());
    Some((metadata.len(), mtime))
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;
    use std::fs;

    #[test]
    fn a_sha256_digest_needs_its_algorithm_prefix() {
        let hex = "a".repeat(64);
        assert!(is_sha256_digest(&format!("sha256:{hex}")));
        assert!(!is_sha256_digest(&hex));
    }

    #[test]
    fn sha256sum_lines_match_host_format() {
        assert_eq!(
            sha256sum_line("abc", "dx-linux-x86_64"),
            "abc  dx-linux-x86_64\n"
        );
    }

    struct Flaky(u8);

    impl io::Read for Flaky {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            self.0 += 1;
            match self.0 {
                1 => Err(io::ErrorKind::Interrupted.into()),
                2 => {
                    buf[..3].copy_from_slice(b"abc");
                    Ok(3)
                }
                _ => Ok(0),
            }
        }
    }

    struct Broken;

    impl io::Read for Broken {
        fn read(&mut self, _buf: &mut [u8]) -> io::Result<usize> {
            Err(io::Error::other("broken"))
        }
    }

    proptest! {
        #![proptest_config(ProptestConfig {
            rng_seed: proptest::test_runner::RngSeed::Fixed(0x6478),
            failure_persistence: None,
            ..ProptestConfig::default()
        })]

        #[test]
        fn hex_round_trip_any_bytes(bytes in prop::array::uniform32(any::<u8>())) {
            let hex = to_hex(&bytes);
            prop_assert_eq!(hex.len(), 64);
            prop_assert!(is_hex(&hex));
            prop_assert_eq!(parse_hex(&hex), Ok(bytes));
            let wrapped = Digest::new(bytes);
            prop_assert_eq!(wrapped.to_hex(), hex.as_str());
            prop_assert_eq!(Digest::parse_hex(&hex).unwrap().into_bytes(), bytes);
        }

        #[test]
        fn uppercase_rejected_when_letters_present(
            bytes in prop::array::uniform32(any::<u8>()),
        ) {
            let hex = to_hex(&bytes);
            prop_assume!(hex.chars().any(|ch| ch.is_ascii_alphabetic()));
            prop_assert!(!is_hex(&hex.to_uppercase()));
            prop_assert!(parse_hex(&hex.to_uppercase()).is_err());
        }

        #[test]
        fn mutated_encodings_rejected(
            bytes in prop::array::uniform32(any::<u8>()),
            idx in 0..64usize,
        ) {
            let hex = to_hex(&bytes);
            let extended = format!("{hex}00");
            prop_assert!(parse_hex(&extended).is_err());
            let mut chars: Vec<char> = hex.chars().collect();
            chars[idx] = 'z';
            let mutated: String = chars.into_iter().collect();
            prop_assert!(parse_hex(&mutated).is_err());
            prop_assert!(!is_hex(&mutated));
        }
    }

    #[test]
    fn blake3_empty_matches_official_vector() {
        let expected = [
            0xaf, 0x13, 0x49, 0xb9, 0xf5, 0xf9, 0xa1, 0xa6, 0xa0, 0x40, 0x4d, 0xea, 0x36, 0xdc,
            0xc9, 0x49, 0x9b, 0xcb, 0x25, 0xc9, 0xad, 0xc1, 0x12, 0xb7, 0xcc, 0x9a, 0x93, 0xca,
            0xe4, 0x1f, 0x32, 0x62,
        ];
        assert_eq!(blake3(b""), expected);
        assert_eq!(Digest::blake3(b"").into_bytes(), expected);
    }

    #[test]
    fn sha256_known_vector() {
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(
            sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
    }

    #[test]
    fn sha512_known_vector() {
        assert_eq!(
            sha512_hex(b"abc"),
            "ddaf35a193617abacc417349ae20413112e6fa4e89a97ea20a9eeee64b55d39a2192992a274fc1a836ba3c23a3feebbd454d4423643ce80e2a9ac94fa54ca49f"
        );
    }

    #[test]
    fn sha256_file_hex_matches_the_in_memory_digest() {
        let scratch = dx_test_scratch::tempdir("dx-digest-");
        for len in [
            0usize,
            1,
            FILE_CHUNK - 1,
            FILE_CHUNK,
            FILE_CHUNK + 1,
            3 * FILE_CHUNK,
        ] {
            let bytes: Vec<u8> = (0..len)
                .map(|i| u8::try_from(i % 251).expect("byte"))
                .collect();
            let path = scratch.path().join(format!("payload-{len}.bin"));
            fs::write(&path, &bytes).expect("write");
            assert_eq!(
                sha256_file_hex(&path).expect("digest"),
                sha256_hex(&bytes),
                "len {len}"
            );
            assert_eq!(
                sha256_reader_hex(bytes.as_slice()).expect("reader digest"),
                sha256_hex(&bytes),
                "len {len}"
            );
            let mut sink = Sha256Writer::new();
            io::Write::write_all(&mut sink, &bytes).expect("sink");
            assert_eq!(sink.finish_hex(), sha256_hex(&bytes), "len {len}");
        }
        let _unused = sha256_file_hex(&scratch.path().join("missing")).unwrap_err();
    }

    #[test]
    fn hex_round_trip() {
        let bytes = blake3(b"hello");
        let hex = to_hex(&bytes);
        assert_eq!(hex.len(), 64);
        assert_eq!(parse_hex(&hex).expect("round trip"), bytes);
        assert_eq!(
            Digest::parse_hex(&hex).expect("wrapper").into_bytes(),
            bytes
        );
        assert_eq!(Digest::new(bytes).to_hex(), hex);
    }

    #[test]
    fn hex_spellings_rejected() {
        let good = to_hex(&blake3(b"x"));
        assert!(is_hex(&good));
        let _parsed = parse_hex(&good).unwrap();
        let _upper = parse_hex(&good.to_uppercase()).unwrap_err();
        assert!(!is_hex(&good.to_uppercase()));
        let _short = parse_hex("0123").unwrap_err();
        let _long = parse_hex(&format!("{good}00")).unwrap_err();
        let _nonhex = parse_hex(&"zz".repeat(32)).unwrap_err();
        assert_eq!(
            parse_hex("xyz"),
            Err(DigestError::BadDigest {
                value: "xyz".to_owned()
            })
        );
    }

    #[test]
    fn display_is_human_readable() {
        let rendered = format!(
            "{}",
            DigestError::BadDigest {
                value: "xyz".to_owned()
            }
        );
        assert!(rendered.contains("64-character lowercase hex"));
    }

    #[test]
    fn commit_sha_accepts_40_and_64_in_either_case() {
        let sha40 = "3d3c42e5aac5ba805825da76410c181273ba90b1";
        let sha64 = to_hex(&blake3(b"commit"));
        assert!(is_commit_sha(sha40));
        assert!(is_commit_sha(&sha40.to_uppercase()));
        assert!(is_commit_sha(&sha64));
        assert!(is_commit_sha(&sha64.to_uppercase()));
        assert!(!is_commit_sha("3d3c42e5"));
        assert!(!is_commit_sha("v4"));
        assert!(!is_commit_sha(""));
        assert!(!is_commit_sha(&format!("{sha40}00")));
        assert!(!is_commit_sha(&"zz".repeat(20)));
        assert!(is_hex_any_case(sha40, SHA1_LEN));
        assert!(is_hex_any_case(&sha40.to_uppercase(), SHA1_LEN));
        assert!(!is_hex_any_case(sha40, DIGEST_LEN));
        assert!(is_hex_any_case(&sha64, DIGEST_LEN));
    }

    #[test]
    fn lower_hex_enforces_length_and_case() {
        let sha40 = "3d3c42e5aac5ba805825da76410c181273ba90b1";
        assert!(is_lower_hex(sha40, SHA1_LEN));
        assert!(!is_lower_hex(&sha40.to_uppercase(), SHA1_LEN));
        assert!(!is_lower_hex("3d3c42e5", SHA1_LEN));
        assert!(!is_lower_hex("v7", SHA1_LEN));
        assert!(!is_lower_hex("", SHA1_LEN));
        assert!(!is_lower_hex(&to_hex(&blake3(b"pin")), SHA1_LEN));
        let digest_hex = to_hex(&blake3(b"x"));
        assert!(is_lower_hex(&digest_hex, DIGEST_LEN));
        assert_eq!(is_hex(&digest_hex), is_lower_hex(&digest_hex, DIGEST_LEN));
    }

    #[test]
    fn digest_wrapper_round_trips_its_bytes() {
        let raw = blake3(b"x");
        let digest = Digest::new(raw);
        assert_eq!(digest.as_bytes(), &raw);
        assert_eq!(Digest::blake3(b"x"), digest);
        assert_eq!(Digest::parse_hex(&digest.to_hex()), Ok(digest));
        assert_eq!(RawDigest::from(Digest::from(raw)), raw);
        assert_eq!(digest.into_bytes(), raw);
    }

    #[test]
    fn commit_sha_accepts_sha1_and_sha256_lengths_in_any_case() {
        assert!(is_commit_sha(&"aB".repeat(SHA1_LEN)));
        assert!(is_commit_sha(&"aB".repeat(DIGEST_LEN)));
        assert!(!is_commit_sha("abc"));
        assert_eq!(to_hex(&[0xab, 0x01]), "ab01");
    }

    #[test]
    fn sha256_of_a_file_matches_the_bytes_hash() {
        let dir = dx_test_scratch::tempdir("dx-digest-");
        let path = dir.path().join("data");
        fs::write(&path, b"abc").unwrap();
        assert_eq!(sha256_file_hex(&path).unwrap(), sha256_hex(b"abc"));
        let _unused = sha256_file_hex(&dir.path().join("missing")).unwrap_err();
    }

    #[test]
    fn reader_hash_retries_interrupted_reads_and_reports_other_errors() {
        assert_eq!(sha256_reader_hex(Flaky(0)).unwrap(), sha256_hex(b"abc"));
        let _unused = sha256_reader_hex(Broken).unwrap_err();
    }

    #[test]
    fn verify_ignores_case_and_rejects_non_digests() {
        let digest = sha256_hex(b"abc");
        assert!(verify(&digest, &digest));
        assert!(verify(&digest.to_uppercase(), &digest));
        assert!(verify(&digest, &digest.to_uppercase()));
        assert!(!verify(&sha256_hex(b"xyz"), &digest));
        assert!(!verify("", ""));
        assert!(!verify("ab", "ab"));
        assert!(!verify(&"zz".repeat(32), &"zz".repeat(32)));
    }

    #[test]
    fn sha512_bytes_match_the_hex() {
        assert_eq!(to_hex(&sha512(b"abc")), sha512_hex(b"abc"));
    }

    #[test]
    fn writer_flush_succeeds() {
        let mut writer = Sha256Writer::new();
        io::Write::flush(&mut writer).unwrap();
    }

    #[test]
    fn fields_length_prefix_each_entry() {
        let mut fields = Fields::new();
        fields.field(b"ab");
        let mut expected = 2_u64.to_le_bytes().to_vec();
        expected.extend_from_slice(b"ab");
        assert_eq!(fields.blake3(), blake3(&expected));
    }

    #[test]
    fn missing_file_stats_as_absent() {
        let missing = Path::new("/nonexistent/dx_digest_probe");
        assert_eq!(file_stat(missing), None);
        let mut fields = Fields::new();
        fields.stat(missing);
        let mut expected = 6_u64.to_le_bytes().to_vec();
        expected.extend_from_slice(b"absent");
        assert_eq!(fields.blake3(), blake3(&expected));
    }
}
