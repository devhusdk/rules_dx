use core::time::Duration;
use std::env;
use std::fs::File;
use std::io::{self, Read, Seek, Write};
use std::path::Path;

use base64::Engine as _;
use base64::engine::general_purpose;
use dx_atomic_fs::path_io::PathIoError;
use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, utf8_percent_encode};

const UNRESERVED: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'.')
    .remove(b'_')
    .remove(b'~');

fn settings() -> dx_http::Settings {
    dx_http::Settings {
        https_only: false,
        idle_timeout: Duration::from_secs(300),
        follow_redirects: false,
        ..dx_http::Settings::default()
    }
}

pub(crate) fn client() -> Result<dx_http::Client, dx_http::Error> {
    dx_http::Client::new(settings())
}

#[derive(Debug, thiserror::Error)]
pub(crate) enum FetchError {
    #[error("{source}")]
    Client { source: dx_http::Error },
    #[error("cannot query {url}: {source}")]
    Query { url: String, source: dx_http::Error },
}

pub(crate) fn fetch(url: &str, limit: u64) -> Result<Option<Vec<u8>>, FetchError> {
    let client = client().map_err(|source| FetchError::Client { source })?;
    match client.bytes(url, &[], limit) {
        Ok(body) => Ok(Some(body)),
        Err(dx_http::Error::Status {
            code: 404 | 410,
            url: _url,
        }) => Ok(None),
        Err(source) => Err(FetchError::Query {
            url: url.to_owned(),
            source,
        }),
    }
}

pub(crate) fn fetch_to(url: &str, dest: &Path, limit: u64) -> Result<bool, FetchError> {
    let client = client().map_err(|source| FetchError::Client { source })?;
    match client.download_to(url, &[], dest, limit) {
        Ok(_) => Ok(true),
        Err(dx_http::Error::Status {
            code: 404 | 410,
            url: _url,
        }) => Ok(false),
        Err(source) => Err(FetchError::Query {
            url: url.to_owned(),
            source,
        }),
    }
}

#[cfg(test)]
pub(crate) fn test_client() -> dx_http::Client {
    let settings = dx_http::Settings {
        attempts: 1,
        ..settings()
    };
    dx_http::Client::with_env(settings, |_| None).expect("http client")
}

const MULTIPART_CHUNK: usize = 64 * 1024;

pub(crate) struct Multipart {
    pub(crate) content_type: String,
    pub(crate) file: File,
    pub(crate) length: u64,
}

pub(crate) fn multipart_form(
    fields: &[(&str, &str)],
    file_field: &str,
    filename: &str,
    source: &mut (impl Read + Seek),
    source_path: &Path,
) -> Result<Multipart, PathIoError> {
    use rand::Rng as _;
    let read = |error: io::Error| PathIoError::Read {
        path: source_path.to_path_buf(),
        source: error,
    };
    let write = |error: io::Error| PathIoError::Write {
        path: env::temp_dir(),
        source: error,
    };
    let mut body = tempfile::tempfile().map_err(write)?;
    loop {
        let token: u128 = rand::thread_rng().r#gen();
        let boundary = format!("dx-boundary-{token:032x}");
        if fields
            .iter()
            .any(|field| contains(field.1.as_bytes(), boundary.as_bytes()))
        {
            continue;
        }
        source.rewind().map_err(read)?;
        body.set_len(0).map_err(write)?;
        body.rewind().map_err(write)?;
        let mut out = io::BufWriter::new(&body);
        for field in fields {
            let (name, value) = *field;
            write!(
                out,
                "--{boundary}\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n{value}\r\n"
            )
            .map_err(write)?;
        }
        write!(
            out,
            "--{boundary}\r\nContent-Disposition: form-data; name=\"{file_field}\"; filename=\"{filename}\"\r\nContent-Type: application/octet-stream\r\n\r\n"
        )
        .map_err(write)?;
        if !copy_unless_found(source, &mut out, boundary.as_bytes(), read, write)? {
            continue;
        }
        write!(out, "\r\n--{boundary}--\r\n").map_err(write)?;
        out.flush().map_err(write)?;
        drop(out);
        let length = body.stream_position().map_err(write)?;
        body.rewind().map_err(write)?;
        return Ok(Multipart {
            content_type: format!("multipart/form-data; boundary={boundary}"),
            file: body,
            length,
        });
    }
}

fn contains(hay: &[u8], needle: &[u8]) -> bool {
    hay.windows(needle.len()).any(|window| window == needle)
}

fn copy_unless_found(
    source: &mut impl Read,
    sink: &mut impl Write,
    needle: &[u8],
    read: impl Fn(io::Error) -> PathIoError,
    write: impl Fn(io::Error) -> PathIoError,
) -> Result<bool, PathIoError> {
    let mut buf = vec![0u8; MULTIPART_CHUNK];
    let carry = needle.len().saturating_sub(1);
    let mut window: Vec<u8> = Vec::with_capacity(carry.saturating_add(MULTIPART_CHUNK));
    loop {
        let got = match source.read(&mut buf) {
            Ok(0) => return Ok(true),
            Ok(got) => got,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(read(error)),
        };
        let chunk = buf.get(..got).unwrap_or_default();
        window.extend_from_slice(chunk);
        if contains(&window, needle) {
            return Ok(false);
        }
        drop(window.drain(..window.len().saturating_sub(carry)));
        sink.write_all(chunk).map_err(&write)?;
    }
}

pub(crate) fn bearer_basic(user: &str, pass: &str) -> String {
    let token = general_purpose::STANDARD.encode(format!("{user}:{pass}"));
    format!("Bearer {token}")
}

pub(crate) fn basic_auth(user: &str, pass: &str) -> String {
    let token = general_purpose::STANDARD.encode(format!("{user}:{pass}"));
    format!("Basic {token}")
}

pub(crate) fn query_escape(value: &str) -> String {
    utf8_percent_encode(value, UNRESERVED).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::scratch_dir;
    use std::fs;
    use std::path::PathBuf;

    fn form(fields: &[(&str, &str)], field: &str, name: &str, payload: &[u8]) -> (String, Vec<u8>) {
        let scratch = scratch_dir();
        let src = scratch.path().join(name);
        fs::write(&src, payload).expect("payload");
        let mut file = File::open(&src).expect("open payload");
        let mut part = multipart_form(fields, field, name, &mut file, &src).expect("multipart");
        let mut body = Vec::new();
        let _unused = part.file.read_to_end(&mut body).expect("body");
        assert_eq!(part.length, u64::try_from(body.len()).expect("length"));
        (part.content_type, body)
    }

    #[test]
    fn http_multipart_boundary_absent_from_payload() {
        let payload = b"dx-boundary-0000 payload bytes \r\n--".to_vec();
        let (content_type, body) = form(&[], "bundle", "bundle.zip", &payload);
        let boundary = content_type
            .strip_prefix("multipart/form-data; boundary=")
            .expect("boundary");
        assert!(!contains(&payload, boundary.as_bytes()));
        let head = format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"bundle\"; filename=\"bundle.zip\"\r\nContent-Type: application/octet-stream\r\n\r\n"
        );
        let tail = format!("\r\n--{boundary}--\r\n");
        assert!(body.starts_with(head.as_bytes()));
        assert!(body.ends_with(tail.as_bytes()));
        assert_eq!(
            &body[head.len()..body.len() - tail.len()],
            payload.as_slice()
        );
    }

    #[test]
    fn http_multipart_form_puts_fields_before_the_file() {
        let (content_type, body) = form(&[("a", "1"), ("b", "")], "file", "f.bin", b"payload");
        let boundary = content_type
            .strip_prefix("multipart/form-data; boundary=")
            .expect("boundary");
        let want = format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"a\"\r\n\r\n1\r\n--{boundary}\r\nContent-Disposition: form-data; name=\"b\"\r\n\r\n\r\n--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"f.bin\"\r\nContent-Type: application/octet-stream\r\n\r\npayload\r\n--{boundary}--\r\n"
        );
        assert_eq!(String::from_utf8(body).expect("utf8"), want);
    }

    #[test]
    fn http_multipart_streams_a_payload_larger_than_one_chunk() {
        let payload: Vec<u8> = (0..MULTIPART_CHUNK * 3 + 17)
            .map(|index| u8::try_from(index % 251).expect("byte"))
            .collect();
        let (_, body) = form(&[], "file", "big.bin", &payload);
        assert!(contains(&body, &payload));
    }

    #[test]
    fn http_multipart_copy_stops_at_a_needle_across_two_reads() {
        let needle = b"dx-boundary-cafe";
        let mut payload = vec![b'x'; MULTIPART_CHUNK - 5];
        payload.extend_from_slice(needle);
        payload.extend_from_slice(b"rest");
        let read = |source: io::Error| PathIoError::Read {
            path: PathBuf::from("payload"),
            source,
        };
        let write = |source: io::Error| PathIoError::Write {
            path: PathBuf::from("sink"),
            source,
        };
        let mut sink = Vec::new();
        let copied_with_needle =
            copy_unless_found(&mut payload.as_slice(), &mut sink, needle, read, write)
                .expect("copy");
        assert!(!copied_with_needle);
        sink.clear();
        let clean = vec![b'y'; MULTIPART_CHUNK + 3];
        let copied_clean =
            copy_unless_found(&mut clean.as_slice(), &mut sink, needle, read, write).expect("copy");
        assert!(copied_clean);
        assert_eq!(sink, clean);
    }

    #[test]
    fn http_bearer_basic_known_vector() {
        assert_eq!(bearer_basic("user", "pass"), "Bearer dXNlcjpwYXNz");
    }

    #[test]
    fn http_basic_auth_known_vector() {
        assert_eq!(basic_auth("user", "pass"), "Basic dXNlcjpwYXNz");
    }

    #[test]
    fn http_query_escape_keeps_unreserved() {
        assert_eq!(
            query_escape("com.example:demo:1.0+b"),
            "com.example%3Ademo%3A1.0%2Bb"
        );
    }
}
