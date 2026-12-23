use std::path::{Path, PathBuf};

use dx_host::Os;
use url::Url;

use crate::drive_rooted;
use crate::verbatim::without_verbatim_str;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum UriError {
    #[error("{uri:?} is not a URI: {reason}")]
    Malformed { reason: String, uri: String },
    #[error("{uri:?} is not a file URI")]
    NotAFileUri { uri: String },
    #[error("path {path} is not absolute: a file URI names an absolute path")]
    NotAbsolute { path: String },
    #[error("path {path} has no file URI that reads back as the same path")]
    NotEncodable { path: String },
    #[error("file URI {uri:?} does not name a local path")]
    NotLocalPath { uri: String },
    #[error("file URI {uri:?} carries a query or fragment: it does not name one path")]
    NotOnePath { uri: String },
}

#[inline]
pub fn uri(path: &Path) -> Result<String, UriError> {
    uri_for(path.as_os_str().as_encoded_bytes(), Os::host())
}

#[inline]
pub fn uri_to_path(uri: &str) -> Result<PathBuf, UriError> {
    let bytes = uri_to_path_bytes(uri, Os::host())?;
    path_from_bytes(bytes).ok_or_else(|| UriError::NotLocalPath {
        uri: uri.to_owned(),
    })
}

#[cfg(unix)]
#[must_use]
#[inline]
pub fn path_from_bytes(bytes: Vec<u8>) -> Option<PathBuf> {
    use std::os::unix::ffi::OsStringExt as _;
    Some(PathBuf::from(std::ffi::OsString::from_vec(bytes)))
}

#[cfg(not(unix))]
#[must_use]
#[inline]
pub fn path_from_bytes(bytes: Vec<u8>) -> Option<PathBuf> {
    String::from_utf8(bytes).ok().map(PathBuf::from)
}

struct Root {
    authority: String,
    lead: String,
    native: Vec<u8>,
    segments: Vec<Vec<u8>>,
}

fn is_separator(byte: u8, os: Os) -> bool {
    byte == b'/' || (matches!(os, Os::Windows) && byte == b'\\')
}

fn components(rest: &[u8], os: Os) -> Vec<Vec<u8>> {
    rest.split(|&byte| is_separator(byte, os))
        .filter(|part| !part.is_empty() && *part != b".")
        .map(<[u8]>::to_vec)
        .collect()
}

fn root_of(path: &[u8], os: Os) -> Result<Root, UriError> {
    let lossy = || String::from_utf8_lossy(path).into_owned();
    let not_absolute = || UriError::NotAbsolute { path: lossy() };
    if !matches!(os, Os::Windows) {
        let rest = path.strip_prefix(b"/").ok_or_else(not_absolute)?;
        return Ok(Root {
            authority: String::new(),
            lead: String::new(),
            native: Vec::new(),
            segments: components(rest, os),
        });
    }
    let Ok(text) = core::str::from_utf8(path) else {
        return Err(UriError::NotEncodable { path: lossy() });
    };
    let plain = without_verbatim_str(text);
    let bytes = plain.as_bytes();
    if drive_rooted(&plain) {
        let (drive, rest) = bytes.split_at(2);
        return Ok(Root {
            authority: String::new(),
            lead: format!("/{}", String::from_utf8_lossy(drive)),
            native: drive.to_vec(),
            segments: components(rest, os),
        });
    }
    let unc = bytes
        .strip_prefix(b"//")
        .or_else(|| bytes.strip_prefix(br"\\"))
        .or_else(|| bytes.strip_prefix(br"\/"))
        .or_else(|| bytes.strip_prefix(br"/\"))
        .ok_or_else(not_absolute)?;
    let (server, rest) = match unc.iter().position(|&byte| is_separator(byte, os)) {
        Some(end) => unc.split_at(end),
        None => (unc, &b""[..]),
    };
    if matches!(server, b"" | b"." | b"?") {
        return Err(UriError::NotEncodable { path: lossy() });
    }
    let segments = components(rest, os);
    if segments.is_empty() {
        return Err(not_absolute());
    }
    let mut native = br"\\".to_vec();
    native.extend_from_slice(server);
    Ok(Root {
        authority: String::from_utf8_lossy(server).into_owned(),
        lead: String::new(),
        native,
        segments,
    })
}

fn push_escaped(out: &mut String, segment: &[u8]) {
    const HEX: &[u8] = b"0123456789ABCDEF";
    for &byte in segment {
        if byte <= b' ' || byte >= 0x7f || b"\"#<>?[]^`{|}/%\\".contains(&byte) {
            out.push('%');
            for nibble in [byte >> 4, byte & 0xf] {
                out.extend(HEX.get(usize::from(nibble)).map(|&digit| char::from(digit)));
            }
        } else {
            out.push(char::from(byte));
        }
    }
}

fn hex_pair(pair: &[u8]) -> Option<u8> {
    let [high, low] = pair else {
        return None;
    };
    let value = char::from(*high).to_digit(16)? * 16 + char::from(*low).to_digit(16)?;
    u8::try_from(value).ok()
}

#[must_use]
#[inline]
pub fn percent_decoded(text: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(text.len());
    let mut rest = text.as_bytes();
    while let Some((&byte, tail)) = rest.split_first() {
        let decoded = tail.get(..2).filter(|_| byte == b'%').and_then(hex_pair);
        if let Some(value) = decoded {
            out.push(value);
            rest = tail.get(2..).unwrap_or_default();
        } else {
            out.push(byte);
            rest = tail;
        }
    }
    out
}

pub(crate) fn uri_for(path: &[u8], os: Os) -> Result<String, UriError> {
    let root = root_of(path, os)?;
    let separator = if matches!(os, Os::Windows) {
        b'\\'
    } else {
        b'/'
    };
    let mut spelled = format!("file://{}{}", root.authority, root.lead);
    let mut native = root.native;
    for segment in &root.segments {
        spelled.push('/');
        push_escaped(&mut spelled, segment);
        native.push(separator);
        native.extend_from_slice(segment);
    }
    if root.segments.is_empty() {
        spelled.push('/');
        native.push(separator);
    }
    let normalized = Url::parse(&spelled).map(String::from).ok();
    match normalized {
        Some(uri) if uri_to_path_bytes(&uri, os).ok() == Some(native) => Ok(uri),
        _ => Err(UriError::NotEncodable {
            path: String::from_utf8_lossy(path).into_owned(),
        }),
    }
}

pub(crate) fn uri_to_path_bytes(uri: &str, os: Os) -> Result<Vec<u8>, UriError> {
    let not_local = || UriError::NotLocalPath {
        uri: uri.to_owned(),
    };
    let parsed = Url::parse(uri).map_err(|error| UriError::Malformed {
        reason: error.to_string(),
        uri: uri.to_owned(),
    })?;
    if parsed.scheme() != "file" {
        return Err(UriError::NotAFileUri {
            uri: uri.to_owned(),
        });
    }
    let rooted = uri
        .split_once(':')
        .is_some_and(|(_, rest)| rest.starts_with('/'));
    if !rooted || parsed.query().is_some() || parsed.fragment().is_some() {
        return Err(not_local());
    }
    if has_escaped_separator(parsed.path(), os) {
        return Err(not_local());
    }
    let host = parsed.host_str().filter(|host| !host.is_empty());
    let mut segments = parsed.path_segments().ok_or_else(not_local)?;
    if !matches!(os, Os::Windows) {
        if host.is_some() {
            return Err(not_local());
        }
        let mut bytes = Vec::new();
        for segment in segments {
            bytes.push(b'/');
            bytes.extend(percent_decoded(segment));
        }
        if bytes.is_empty() {
            bytes.push(b'/');
        }
        return Ok(bytes);
    }
    let mut text = if let Some(host) = host {
        format!(r"\\{host}")
    } else {
        let drive = segments
            .next()
            .and_then(drive_letter)
            .ok_or_else(not_local)?;
        format!("{drive}:")
    };
    for segment in segments {
        text.push('\\');
        let Ok(decoded) = String::from_utf8(percent_decoded(segment)) else {
            return Err(not_local());
        };
        text.push_str(&decoded);
    }
    if text.len() == 2 {
        text.push('\\');
    }
    Ok(text.into_bytes())
}

fn drive_letter(segment: &str) -> Option<char> {
    let mut chars = segment.chars();
    let letter = chars.next().filter(char::is_ascii_alphabetic)?;
    matches!(chars.as_str(), ":" | "%3a" | "%3A").then_some(letter)
}

fn has_escaped_separator(path: &str, os: Os) -> bool {
    path.split('/').any(|part| {
        let upper = part.to_ascii_uppercase();
        upper.contains("%2F")
            || (matches!(os, Os::Windows) && upper.contains("%5C"))
            || upper.contains("%00")
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    const UNIX: [Os; 2] = [Os::Linux, Os::Macos];
    const EVERY_OS: [Os; 3] = [Os::Linux, Os::Macos, Os::Windows];

    #[test]
    fn a_percent_sign_that_starts_no_escape_stays_as_written() {
        for (text, want) in [
            ("a%20b", &b"a b"[..]),
            ("a%2520b", b"a%20b"),
            ("%c3%A6", b"\xc3\xa6"),
            ("50%", b"50%"),
            ("50%2", b"50%2"),
            ("%zz", b"%zz"),
            ("%+5", b"%+5"),
            ("%\u{e6}x", b"%\xc3\xa6x"),
            ("a%FFb", b"a\xffb"),
        ] {
            assert_eq!(percent_decoded(text), want, "{text}");
        }
    }

    #[test]
    fn encoded_backslash_separates_components_only_on_windows() {
        assert!(has_escaped_separator("/a/b%5Cc", Os::Windows));
        assert!(has_escaped_separator("/a/b%5cc", Os::Windows));
        assert!(!has_escaped_separator("/a/b%5Cc", Os::Linux));
        assert!(!has_escaped_separator("/a/b%5Cc", Os::Macos));
    }

    #[test]
    fn encoded_slash_and_nul_never_name_one_component() {
        for os in [Os::Linux, Os::Macos, Os::Windows] {
            assert!(has_escaped_separator("/a/b%2Fc", os), "os: {os:?}");
            assert!(has_escaped_separator("/a/b%2fc", os), "os: {os:?}");
            assert!(has_escaped_separator("/a/b%00c", os), "os: {os:?}");
            assert!(!has_escaped_separator("/a/b%20c", os), "os: {os:?}");
        }
    }

    fn escapes() -> &'static [(&'static str, &'static str)] {
        if matches!(Os::host(), Os::Windows) {
            &[
                ("a b.pb", "a%20b.pb"),
                ("a%20b.pb", "a%2520b.pb"),
                ("täst.pb", "t%C3%A4st.pb"),
            ]
        } else {
            &[
                ("a b.pb", "a%20b.pb"),
                ("a%20b.pb", "a%2520b.pb"),
                ("a#b.pb", "a%23b.pb"),
                ("a?b.pb", "a%3Fb.pb"),
                ("a\\b.pb", "a%5Cb.pb"),
                ("t\u{e4}st.pb", "t%C3%A4st.pb"),
            ]
        }
    }

    const WINDOWS_URIS: &[(&str, &str)] = &[
        (r"C:\tmp\a b.py", "file:///C:/tmp/a%20b.py"),
        (r"C:/tmp/sub\a b.py", "file:///C:/tmp/sub/a%20b.py"),
        (r"\\?\C:\tmp\a b.py", "file:///C:/tmp/a%20b.py"),
        (r"\\?\UNC\srv\share\a#b.py", "file://srv/share/a%23b.py"),
        (r"\\srv\share\a b.py", "file://srv/share/a%20b.py"),
        (r"C:\tmp\a[b].py", "file:///C:/tmp/a%5Bb%5D.py"),
    ];

    const UNIX_URIS: &[(&str, &str)] = &[
        ("/", "file:///"),
        ("/tmp/a.py", "file:///tmp/a.py"),
        ("/tmp/a b.py", "file:///tmp/a%20b.py"),
        ("/tmp/a%20b.py", "file:///tmp/a%2520b.py"),
        ("/tmp/a#b.py", "file:///tmp/a%23b.py"),
        ("/tmp/a?b.py", "file:///tmp/a%3Fb.py"),
        ("/tmp/a[b]|c.py", "file:///tmp/a%5Bb%5D%7Cc.py"),
        ("/tmp/a(b)+c@d.py", "file:///tmp/a(b)+c@d.py"),
        ("/tmp/t\u{e4}st.py", "file:///tmp/t%C3%A4st.py"),
        (
            "/tmp/\u{65e5}\u{672c}.py",
            "file:///tmp/%E6%97%A5%E6%9C%AC.py",
        ),
    ];

    #[test]
    fn uri_escapes_each_character_a_reader_has_to_decode() {
        for (path, want) in WINDOWS_URIS {
            assert_eq!(
                uri_for(path.as_bytes(), Os::Windows).expect(path),
                *want,
                "path: {path:?}"
            );
        }
        for os in UNIX {
            for (path, want) in UNIX_URIS {
                assert_eq!(
                    uri_for(path.as_bytes(), os).expect(path),
                    *want,
                    "os: {os:?} path: {path:?}"
                );
            }
        }
    }

    #[test]
    fn uri_keeps_every_component_it_was_given() {
        for (os, text, spelled, native) in [
            (
                Os::Windows,
                r"C:\tmp\.\a.py",
                "file:///C:/tmp/a.py",
                r"C:\tmp\a.py",
            ),
            (Os::Linux, "/tmp/./a.py", "file:///tmp/a.py", "/tmp/a.py"),
            (Os::Macos, "/tmp/./a.py", "file:///tmp/a.py", "/tmp/a.py"),
        ] {
            let uri = uri_for(text.as_bytes(), os).expect("absolute");
            assert_eq!(uri, spelled, "os: {os:?}");
            assert_eq!(
                uri_to_path_bytes(&uri, os).expect("local"),
                native.as_bytes(),
                "os: {os:?}"
            );
        }
    }

    #[test]
    fn uri_has_no_spelling_for_a_path_a_reader_resolves_differently() {
        for (os, native) in [
            (Os::Windows, r"C:\tmp"),
            (Os::Linux, "/tmp"),
            (Os::Macos, "/tmp"),
        ] {
            for text in [
                format!("{native}/../a.py"),
                format!("{native}/a/../../a.py"),
            ] {
                assert_eq!(
                    uri_for(text.as_bytes(), os).expect_err(&text),
                    UriError::NotEncodable { path: text.clone() },
                    "os: {os:?} path: {text:?}"
                );
            }
        }
    }

    #[test]
    fn uri_has_no_spelling_for_a_relative_path() {
        for os in EVERY_OS {
            for text in ["", "a.py", "./a.py", "../a.py", "sub/a.py", "C:a.py"] {
                assert_eq!(
                    uri_for(text.as_bytes(), os).expect_err(text),
                    UriError::NotAbsolute {
                        path: text.to_owned()
                    },
                    "os: {os:?} path: {text:?}"
                );
            }
        }
    }

    const WINDOWS_PATHS: &[(&str, &str)] = &[
        ("file:///C:/tmp/a.py", r"C:\tmp\a.py"),
        ("file:///C:/tmp/a%20b.py", r"C:\tmp\a b.py"),
        ("file:///C:/tmp/a%2520b.py", r"C:\tmp\a%20b.py"),
        ("file:///C%3A/tmp/a%20b.py", r"C:\tmp\a b.py"),
        ("file:///C:/tmp/t%C3%A4st.py", "C:\\tmp\\t\u{e4}st.py"),
        ("file://localhost/C:/tmp/a.py", r"C:\tmp\a.py"),
        ("file://srv/share/a%23b.py", r"\\srv\share\a#b.py"),
    ];

    const UNIX_PATHS: &[(&str, &str)] = &[
        ("file:///", "/"),
        ("file:/tmp/a.py", "/tmp/a.py"),
        ("file:///tmp/a.py", "/tmp/a.py"),
        ("file:///tmp/a%20b.py", "/tmp/a b.py"),
        ("file:///tmp/a%2520b.py", "/tmp/a%20b.py"),
        ("file:///tmp/a%23b.py", "/tmp/a#b.py"),
        ("file:///tmp/a%3Fb.py", "/tmp/a?b.py"),
        ("file:///tmp/t%C3%A4st.py", "/tmp/t\u{e4}st.py"),
        ("file://localhost/tmp/a.py", "/tmp/a.py"),
        ("file:///C:/tmp/a.py", "/C:/tmp/a.py"),
    ];

    #[test]
    fn uri_to_path_decodes_the_escapes_uri_writes() {
        for (uri, want) in WINDOWS_PATHS {
            assert_eq!(
                uri_to_path_bytes(uri, Os::Windows).expect(uri),
                want.as_bytes(),
                "uri: {uri:?}"
            );
        }
        for os in UNIX {
            for (uri, want) in UNIX_PATHS {
                assert_eq!(
                    uri_to_path_bytes(uri, os).expect(uri),
                    want.as_bytes(),
                    "os: {os:?} uri: {uri:?}"
                );
            }
        }
    }

    #[test]
    fn uri_to_path_rejects_uris_that_name_no_local_path() {
        for os in EVERY_OS {
            for uri in ["", "/tmp/a.py", "a.py"] {
                assert_eq!(
                    uri_to_path_bytes(uri, os).expect_err(uri),
                    UriError::Malformed {
                        reason: url::ParseError::RelativeUrlWithoutBase.to_string(),
                        uri: uri.to_owned(),
                    },
                    "os: {os:?} uri: {uri:?}"
                );
            }
            for uri in ["bytestream://remote/cache/a.pb", "https://example.com/a.pb"] {
                assert_eq!(
                    uri_to_path_bytes(uri, os).expect_err(uri),
                    UriError::NotAFileUri {
                        uri: uri.to_owned()
                    },
                    "os: {os:?} uri: {uri:?}"
                );
            }
            for uri in [
                "file:a.py",
                "file:tmp/a.py",
                "file:///tmp/a.py?x=1",
                "file:///tmp/a%23b.py#frag",
            ] {
                assert_eq!(
                    uri_to_path_bytes(uri, os).expect_err(uri),
                    UriError::NotLocalPath {
                        uri: uri.to_owned()
                    },
                    "os: {os:?} uri: {uri:?}"
                );
            }
        }
    }

    #[test]
    fn uri_to_path_rejects_a_remote_host_on_unix() {
        for os in UNIX {
            assert_eq!(
                uri_to_path_bytes("file://otherhost/out/a.pb", os).expect_err("remote host"),
                UriError::NotLocalPath {
                    uri: "file://otherhost/out/a.pb".to_owned()
                },
                "os: {os:?}"
            );
        }
    }

    #[test]
    fn uri_to_path_rejects_a_path_without_a_drive_on_windows() {
        assert_eq!(
            uri_to_path_bytes("file:///tmp/a.py", Os::Windows).expect_err("no drive"),
            UriError::NotLocalPath {
                uri: "file:///tmp/a.py".to_owned()
            }
        );
    }

    #[test]
    fn uri_messages_name_what_each_uri_lacks() {
        for (err, want) in [
            (
                UriError::NotAbsolute {
                    path: "a.py".to_owned(),
                },
                "path a.py is not absolute: a file URI names an absolute path",
            ),
            (
                UriError::NotEncodable {
                    path: "C:\\tmp\\..\\a.py".to_owned(),
                },
                r"path C:\tmp\..\a.py has no file URI that reads back as the same path",
            ),
            (
                UriError::Malformed {
                    reason: url::ParseError::RelativeUrlWithoutBase.to_string(),
                    uri: "x".to_owned(),
                },
                "\"x\" is not a URI: relative URL without a base",
            ),
            (
                UriError::NotAFileUri {
                    uri: "bytestream://x".to_owned(),
                },
                "\"bytestream://x\" is not a file URI",
            ),
            (
                UriError::NotLocalPath {
                    uri: "file://host/a".to_owned(),
                },
                "file URI \"file://host/a\" does not name a local path",
            ),
        ] {
            assert_eq!(err.to_string(), want);
        }
    }

    #[test]
    fn uri_round_trips_literal_filenames_through_the_filesystem() {
        let dir = dx_test_scratch::tempdir("dx-path-uri-");
        for entry in escapes() {
            let (name, escaped) = (&entry.0, &entry.1);
            let path = dir.path().join(name);
            fs::write(&path, name.as_bytes()).expect("write");
            let uri = uri(&path).expect("absolute");
            assert!(uri.ends_with(&format!("/{escaped}")), "uri: {uri}");
            let round_tripped = uri_to_path(&uri).expect("local");
            assert_eq!(round_tripped, path, "name: {name:?}");
            assert_eq!(
                fs::read(&round_tripped).expect("read"),
                name.as_bytes(),
                "name: {name:?}"
            );
        }
    }

    #[test]
    fn uri_to_path_refuses_an_escaped_separator_or_nul() {
        for os in EVERY_OS {
            for uri in ["file:///tmp/a%2Fb", "file:///tmp/a%00b"] {
                assert_eq!(
                    uri_to_path_bytes(uri, os).expect_err(uri),
                    UriError::NotLocalPath {
                        uri: uri.to_owned()
                    },
                    "os: {os:?} uri: {uri}"
                );
            }
        }
    }

    #[test]
    fn uri_round_trips_a_path_that_is_not_text() {
        for os in UNIX {
            let path: &[u8] = b"/srv/\xff.pb";
            let spelled = uri_for(path, os).expect("absolute");
            assert_eq!(spelled, "file:///srv/%FF.pb", "os: {os:?}");
            assert_eq!(uri_to_path_bytes(&spelled, os).expect("local"), path);
        }
    }
}
