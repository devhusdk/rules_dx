use super::*;
use core::slice;
use std::io::Cursor;

fn fake_server(
    publish: fn(&str) -> Option<Value>,
    crash_after_initialize: bool,
) -> (
    io::PipeWriter,
    io::PipeReader,
    thread::JoinHandle<Vec<String>>,
) {
    let (from_client, to_server) = io::pipe().expect("pipe");
    let (from_server, to_client) = io::pipe().expect("pipe");
    let handle = thread::spawn(move || {
        let mut input = BufReader::new(from_client);
        let mut out = to_client;
        let mut seen = Vec::new();
        while let Ok(Some(message)) = read_message(&mut input) {
            let method = message["method"].as_str().unwrap_or("").to_owned();
            seen.push(method.clone());
            if method == "initialize" {
                drop(write_message(
                    &mut out,
                    &json!({"jsonrpc": "2.0", "id": message["id"], "result": {"capabilities": {}}}),
                ));
                drop(write_message(
                    &mut out,
                    &json!({"jsonrpc": "2.0", "id": 99_i32, "method": "client/registerCapability", "params": {}}),
                ));
                if crash_after_initialize {
                    // Closing only the output keeps later client writes from failing with a broken pipe.
                    drop(out);
                    while let Ok(Some(_)) = read_message(&mut input) {}
                    return seen;
                }
            }
            if method == "textDocument/didOpen" {
                let uri = message["params"]["textDocument"]["uri"]
                    .as_str()
                    .unwrap_or("");
                if let Some(published) = publish(uri) {
                    drop(write_message(&mut out, &published));
                }
            }
            if method == "exit" {
                break;
            }
        }
        seen
    });
    (to_server, from_server, handle)
}

fn note(uri: &str, diagnostics: &Value) -> Value {
    json!({"jsonrpc": "2.0", "method": "textDocument/publishDiagnostics",
        "params": {"uri": uri, "diagnostics": diagnostics}})
}

fn options() -> Options {
    Options {
        quiet: Duration::from_millis(100_u64),
        timeout: Duration::from_secs(5_u64),
        language_id: "pkl".to_owned(),
    }
}

fn temp_file(name: &str, text: &str) -> (dx_test_scratch::TempDir, PathBuf) {
    let scratch = dx_test_scratch::scratch(&format!("lsp_check_{name}")).unwrap();
    let path = scratch.path().join("a b.pkl");
    fs::write(&path, text).unwrap();
    (scratch, path)
}

#[test]
fn collects_diagnostics_and_shuts_down() {
    let (_scratch, file) = temp_file("collect", "x = 1\n");
    let (writer, reader, handle) = fake_server(
        |uri| {
            Some(note(
                uri,
                &json!([{"range": {"start": {"line": 2_i32, "character": 4_i32}},
                    "severity": 2_i32, "code": "unused", "message": "unused local"}]),
            ))
        },
        false,
    );
    let found = check(reader, writer, slice::from_ref(&file), &options()).unwrap();
    assert_eq!(
        found,
        vec![Diagnostic {
            file,
            line: 3,
            col: 5,
            severity: 2,
            code: "unused".to_owned(),
            message: "unused local".to_owned(),
        }]
    );
    let seen = handle.join().unwrap();
    assert_eq!(
        seen,
        [
            "initialize",
            "initialized",
            "textDocument/didOpen",
            "",
            "shutdown",
            "exit"
        ]
    );
}

#[test]
fn clean_file_has_no_diagnostics() {
    let (_scratch, file) = temp_file("clean", "x = 1\n");
    let (writer, reader, _handle) = fake_server(|uri| Some(note(uri, &json!([]))), false);
    assert_eq!(check(reader, writer, &[file], &options()).unwrap(), vec![]);
}

#[test]
fn later_publish_replaces_earlier_one() {
    let (_scratch, file) = temp_file("replace", "x = 1\n");
    let (writer, reader, _handle) = fake_server(
        |uri| {
            Some(note(
                uri,
                &json!([{"range": {"start": {}}, "message": "m"}]),
            ))
        },
        false,
    );
    let found = check(reader, writer, &[file], &options()).unwrap();
    assert_eq!(
        (found.len(), found[0].line, found[0].severity),
        (1_usize, 1_u64, 1_u64)
    );
}

#[test]
fn silent_server_fails_closed_on_timeout() {
    let (_scratch, file) = temp_file("silent", "x = 1\n");
    let (writer, reader, _handle) = fake_server(|_| None, false);
    let mut short = options();
    short.timeout = Duration::from_millis(300_u64);
    let error = check(reader, writer, &[file], &short).unwrap_err();
    assert!(error.contains("timed out"), "{error}");
}

#[test]
fn crashed_server_fails_closed() {
    let (_scratch, file) = temp_file("crash", "x = 1\n");
    let (writer, reader, _handle) = fake_server(|_| None, true);
    let error = check(reader, writer, &[file], &options()).unwrap_err();
    assert!(error.contains("closed"), "{error}");
}

#[test]
fn uri_for_windows_path_has_an_empty_authority() {
    assert_eq!(
        file_uri(Path::new("C:\\a b\\c.pkl")),
        "file:///C:/a%20b/c.pkl"
    );
}

#[test]
fn uri_for_verbatim_windows_path_drops_the_prefix() {
    assert_eq!(
        file_uri(Path::new("\\\\?\\C:\\a b\\c.pkl")),
        "file:///C:/a%20b/c.pkl"
    );
}

#[test]
fn uri_for_unc_path_names_the_host() {
    assert_eq!(
        file_uri(Path::new("\\\\?\\UNC\\h\\s\\c.pkl")),
        "file://h/s/c.pkl"
    );
    assert_eq!(file_uri(Path::new("\\\\h\\s\\c.pkl")), "file://h/s/c.pkl");
}

#[test]
fn uri_escapes_spaces() {
    assert_eq!(file_uri(Path::new("/a b/c.pkl")), "file:///a%20b/c.pkl");
}

#[test]
fn message_without_length_is_an_error() {
    let mut input = Cursor::new(b"X: 1\r\n\r\n".to_vec());
    let error = read_message(&mut input).unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::InvalidData);
}

#[test]
fn stray_header_line_is_reported() {
    let mut input = Cursor::new(b"Picked up JAVA_TOOL_OPTIONS\r\n\r\n".to_vec());
    let error = read_message(&mut input).unwrap_err();
    assert!(error.to_string().contains("Picked up JAVA_TOOL_OPTIONS"));
}

#[test]
fn stray_output_includes_following_detail_lines() {
    let mut input = Cursor::new(
        b"Error occurred during initialization of VM\r\nCould not reserve heap\r\n".to_vec(),
    );
    let error = read_message(&mut input).unwrap_err().to_string();
    assert!(error.contains("initialization of VM | Could not reserve heap"));
}

#[test]
fn content_type_header_is_accepted() {
    let body = b"{}";
    let mut raw = format!("content-type: x\r\nContent-Length: {}\r\n\r\n", body.len()).into_bytes();
    raw.extend_from_slice(body);
    assert!(read_message(&mut Cursor::new(raw)).unwrap().is_some());
}

#[test]
fn vm_init_error_on_stdout_is_reported() {
    let mut out = Vec::new();
    let input = Cursor::new(b"Error occurred during initialization of VM\n".to_vec());
    let error = check(input, &mut out, &[PathBuf::from("/a.pkl")], &options()).unwrap_err();
    assert!(error.contains("Error occurred during initialization of VM"));
}

#[test]
fn exception_headers_keep_first_causes_without_frames() {
    let stderr = "Nov 15 INFO starting\n\
java.lang.IllegalStateException: boom\n\
\tat org.pkl.lsp.A.b(A.kt:1)\n\
Caused by: java.nio.file.InvalidPathException: bad path\n\
\tat org.pkl.lsp.C.d(C.kt:2)\n\
java.lang.IllegalStateException: boom\n\
kotlin.UninitializedPropertyAccessException: lateinit\n";
    assert_eq!(
        exception_headers(stderr, 2_usize),
        vec![
            "java.lang.IllegalStateException: boom".to_owned(),
            "Caused by: java.nio.file.InvalidPathException: bad path".to_owned(),
        ]
    );
    assert_eq!(exception_headers(stderr, 8_usize).len(), 3_usize);
    assert_eq!(
        exception_headers("\tat x.Error(E.kt:1)\n", 8_usize),
        Vec::<String>::new()
    );
}
