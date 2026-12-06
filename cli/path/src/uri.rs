use std::path::{Path, PathBuf};

use url::Url;

use crate::verbatim::without_verbatim;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
/// Uri error.
pub enum UriError {
    #[error("{uri:?} is not a URI: {reason}")]
    /// The malformed case.
    Malformed {
        /// The reason.
        reason: String,
        /// The uri.
        uri: String,
    },
    #[error("{uri:?} is not a file URI")]
    /// The not afile uri case.
    NotAFileUri {
        /// The uri.
        uri: String,
    },
    #[error("path {path:?} is not absolute: a file URI names an absolute path")]
    /// The not absolute case.
    NotAbsolute {
        /// The path.
        path: String,
    },
    #[error("path {path:?} has no file URI that reads back as the same path")]
    /// The not encodable case.
    NotEncodable {
        /// The path.
        path: String,
    },
    #[error("file URI {uri:?} does not name a local path")]
    /// The not local path case.
    NotLocalPath {
        /// The uri.
        uri: String,
    },
    #[error("file URI {uri:?} carries a query or fragment: it does not name one path")]
    /// The not one path case.
    NotOnePath {
        /// The uri.
        uri: String,
    },
}

/// Uri.
///
/// # Errors
///
/// Returns an error when the operation fails.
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

/// Uri to path.
///
/// # Errors
///
/// Returns an error when the operation fails.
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
    let escaped_separator = parsed.path().split('/').any(|part| {
        let upper = part.to_ascii_uppercase();
        upper.contains("%2F") || (cfg!(windows) && upper.contains("%5C")) || upper.contains("%00")
    });
    if escaped_separator {
        return Err(UriError::NotLocalPath {
            uri: uri.to_owned(),
        });
    }
    parsed.to_file_path().map_err(|()| UriError::NotLocalPath {
        uri: uri.to_owned(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(unix)]
    use std::ffi::OsStr;
    use std::fs;

    fn uri_of(text: &str) -> String {
        uri(Path::new(text)).expect("absolute")
    }

    #[cfg(windows)]
    fn root() -> (&'static str, &'static str) {
        (r"C:\tmp", "/C:/tmp")
    }

    #[cfg(not(windows))]
    fn root() -> (&'static str, &'static str) {
        ("/tmp", "/tmp")
    }

    #[cfg(windows)]
    fn escapes() -> &'static [(&'static str, &'static str)] {
        &[
            ("a b.pb", "a%20b.pb"),
            ("a%20b.pb", "a%2520b.pb"),
            ("täst.pb", "t%C3%A4st.pb"),
        ]
    }

    #[cfg(not(windows))]
    fn escapes() -> &'static [(&'static str, &'static str)] {
        &[
            ("a b.pb", "a%20b.pb"),
            ("a%20b.pb", "a%2520b.pb"),
            ("a#b.pb", "a%23b.pb"),
            ("a?b.pb", "a%3Fb.pb"),
            ("a\\b.pb", "a%5Cb.pb"),
            ("t\u{e4}st.pb", "t%C3%A4st.pb"),
        ]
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

    #[cfg(unix)]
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
        let dir = tempfile::TempDir::new().expect("scratch");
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

    #[cfg(unix)]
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
