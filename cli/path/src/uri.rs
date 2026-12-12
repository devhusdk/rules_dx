use std::path::{Path, PathBuf};

use url::Url;

use crate::host::Os;
use crate::verbatim::without_verbatim;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum UriError {
    #[error("{uri:?} is not a URI: {reason}")]
    Malformed { reason: String, uri: String },
    #[error("{uri:?} is not a file URI")]
    NotAFileUri { uri: String },
    #[error("path {path:?} is not absolute: a file URI names an absolute path")]
    NotAbsolute { path: String },
    #[error("path {path:?} has no file URI that reads back as the same path")]
    NotEncodable { path: String },
    #[error("file URI {uri:?} does not name a local path")]
    NotLocalPath { uri: String },
    #[error("file URI {uri:?} carries a query or fragment: it does not name one path")]
    NotOnePath { uri: String },
}

#[inline]
pub fn uri(path: &Path) -> Result<String, UriError> {
    if !path.is_absolute() {
        return Err(UriError::NotAbsolute {
            path: path.to_string_lossy().into_owned(),
        });
    }
    let encoded: Option<String> = Url::from_file_path(path).map(Url::into).ok();
    let read_back = without_verbatim(path);
    match encoded {
        Some(uri) if uri_to_path(&uri).ok().as_deref() == Some(read_back.as_path()) => Ok(uri),
        _ => Err(UriError::NotEncodable {
            path: path.to_string_lossy().into_owned(),
        }),
    }
}

#[inline]
pub fn uri_to_path(uri: &str) -> Result<PathBuf, UriError> {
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
        return Err(UriError::NotLocalPath {
            uri: uri.to_owned(),
        });
    }
    if has_escaped_separator(parsed.path(), Os::host()) {
        return Err(UriError::NotLocalPath {
            uri: uri.to_owned(),
        });
    }
    parsed.to_file_path().map_err(|()| UriError::NotLocalPath {
        uri: uri.to_owned(),
    })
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
    #[cfg(unix)]
    use std::ffi::OsStr;
    use std::fs;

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

    fn uri_of(text: &str) -> String {
        uri(Path::new(text)).expect("absolute")
    }

    fn root() -> (&'static str, &'static str) {
        if matches!(Os::host(), Os::Windows) {
            (r"C:\tmp", "/C:/tmp")
        } else {
            ("/tmp", "/tmp")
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

    #[cfg(windows)]
    #[test]
    fn uri_escapes_each_character_a_reader_has_to_decode() {
        assert_eq!(uri_of(r"C:\tmp\a b.py"), "file:///C:/tmp/a%20b.py");
        assert_eq!(uri_of(r"\\?\C:\tmp\a b.py"), "file:///C:/tmp/a%20b.py");
        assert_eq!(
            uri_of(r"\\?\UNC\srv\share\a#b.py"),
            "file://srv/share/a%23b.py"
        );
        assert_eq!(uri_of(r"\\srv\share\a b.py"), "file://srv/share/a%20b.py");
    }

    #[cfg(not(windows))]
    #[test]
    fn uri_escapes_each_character_a_reader_has_to_decode() {
        for (path, want) in [
            ("/", "file:///"),
            ("/tmp/a.py", "file:///tmp/a.py"),
            ("/tmp/a b.py", "file:///tmp/a%20b.py"),
            ("/tmp/a%20b.py", "file:///tmp/a%2520b.py"),
            ("/tmp/a#b.py", "file:///tmp/a%23b.py"),
            ("/tmp/a?b.py", "file:///tmp/a%3Fb.py"),
            ("/tmp/t\u{e4}st.py", "file:///tmp/t%C3%A4st.py"),
            (
                "/tmp/\u{65e5}\u{672c}.py",
                "file:///tmp/%E6%97%A5%E6%9C%AC.py",
            ),
        ] {
            assert_eq!(uri_of(path), want, "path: {path:?}");
        }
    }

    #[test]
    fn uri_keeps_every_component_it_was_given() {
        let (native, spelled) = root();
        let path = Path::new(native).join(".").join("a.py");
        let uri = uri(&path).expect("absolute");
        assert_eq!(uri, format!("file://{spelled}/a.py"));
        assert_eq!(
            uri_to_path(&uri).expect("local"),
            Path::new(native).join("a.py")
        );
    }

    #[test]
    fn uri_has_no_spelling_for_a_path_a_reader_resolves_differently() {
        let (native, _) = root();
        for text in [
            format!("{native}/../a.py"),
            format!("{native}/a/../../a.py"),
        ] {
            assert_eq!(
                uri(Path::new(&text)).expect_err(&text),
                UriError::NotEncodable { path: text.clone() },
                "path: {text:?}"
            );
        }
    }

    #[test]
    fn uri_has_no_spelling_for_a_relative_path() {
        for text in ["", "a.py", "./a.py", "../a.py", "sub/a.py", "C:a.py"] {
            assert_eq!(
                uri(Path::new(text)).expect_err(text),
                UriError::NotAbsolute {
                    path: text.to_owned()
                },
                "path: {text:?}"
            );
        }
    }

    #[cfg(windows)]
    #[test]
    fn uri_to_path_decodes_the_escapes_uri_writes() {
        for (uri, want) in [
            ("file:///C:/tmp/a.py", r"C:\tmp\a.py"),
            ("file:///C:/tmp/a%20b.py", r"C:\tmp\a b.py"),
            ("file:///C:/tmp/a%2520b.py", r"C:\tmp\a%20b.py"),
            ("file:///C%3A/tmp/a%20b.py", r"C:\tmp\a b.py"),
            ("file:///C:/tmp/t%C3%A4st.py", r"C:\tmp\täst.py"),
            ("file://localhost/C:/tmp/a.py", r"C:\tmp\a.py"),
            ("file://srv/share/a%23b.py", r"\\srv\share\a#b.py"),
        ] {
            assert_eq!(
                uri_to_path(uri).expect(uri),
                PathBuf::from(want),
                "uri: {uri:?}"
            );
        }
    }

    #[cfg(not(windows))]
    #[test]
    fn uri_to_path_decodes_the_escapes_uri_writes() {
        for (uri, want) in [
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
        ] {
            assert_eq!(
                uri_to_path(uri).expect(uri),
                PathBuf::from(want),
                "uri: {uri:?}"
            );
        }
    }

    #[test]
    fn uri_to_path_rejects_uris_that_name_no_local_path() {
        for uri in ["", "/tmp/a.py", "a.py"] {
            assert_eq!(
                uri_to_path(uri).expect_err(uri),
                UriError::Malformed {
                    reason: url::ParseError::RelativeUrlWithoutBase.to_string(),
                    uri: uri.to_owned(),
                },
                "uri: {uri:?}"
            );
        }
        for uri in ["bytestream://remote/cache/a.pb", "https://example.com/a.pb"] {
            assert_eq!(
                uri_to_path(uri).expect_err(uri),
                UriError::NotAFileUri {
                    uri: uri.to_owned()
                },
                "uri: {uri:?}"
            );
        }
        for uri in [
            "file:a.py",
            "file:tmp/a.py",
            "file:///tmp/a.py?x=1",
            "file:///tmp/a%23b.py#frag",
        ] {
            assert_eq!(
                uri_to_path(uri).expect_err(uri),
                UriError::NotLocalPath {
                    uri: uri.to_owned()
                },
                "uri: {uri:?}"
            );
        }
    }

    #[cfg(not(windows))]
    #[test]
    fn uri_to_path_rejects_a_remote_host_on_unix() {
        assert_eq!(
            uri_to_path("file://otherhost/out/a.pb").expect_err("remote host"),
            UriError::NotLocalPath {
                uri: "file://otherhost/out/a.pb".to_owned()
            }
        );
    }

    #[cfg(windows)]
    #[test]
    fn uri_to_path_rejects_a_path_without_a_drive_on_windows() {
        assert_eq!(
            uri_to_path("file:///tmp/a.py").expect_err("no drive"),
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
                "path \"a.py\" is not absolute: a file URI names an absolute path",
            ),
            (
                UriError::NotEncodable {
                    path: "C:\\tmp\\..\\a.py".to_owned(),
                },
                "path \"C:\\\\tmp\\\\..\\\\a.py\" has no file URI that reads back as the same path",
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
        let dir = dx_test_scratch::scratch("dx-path-uri-").expect("scratch");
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
        for uri in ["file:///tmp/a%2Fb", "file:///tmp/a%00b"] {
            assert_eq!(
                uri_to_path(uri).expect_err(uri),
                UriError::NotLocalPath {
                    uri: uri.to_owned()
                },
                "{uri}"
            );
        }
    }

    #[cfg(unix)]
    #[test]
    fn uri_round_trips_a_path_that_is_not_text() {
        use std::os::unix::ffi::OsStrExt as _;
        let path = Path::new(OsStr::from_bytes(b"/srv/\xff.pb"));
        let spelled = uri(path).expect("absolute");
        assert_eq!(spelled, "file:///srv/%FF.pb");
        assert_eq!(uri_to_path(&spelled).expect("local"), path);
    }
}
