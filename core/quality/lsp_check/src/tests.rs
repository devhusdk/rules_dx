use super::*;
use core::slice;
use std::io::Cursor;

fn fake_server(
    publish: impl Fn(&str) -> Vec<Value> + Send + 'static,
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
                    &json!({"jsonrpc": "2.0", "id": 99i32, "method": "client/registerCapability", "params": {}}),
                ));
                if crash_after_initialize {
                    drop(out);
                    while let Ok(Some(_)) = read_message(&mut input) {}
                    return seen;
                }
            }
            if method == "textDocument/didOpen" {
                let uri = message["params"]["textDocument"]["uri"]
                    .as_str()
                    .unwrap_or("");
                for published in publish(uri) {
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
        language_id: "pkl".to_owned(),
        timeout: dx_test_wait::time_left(),
    }
}

fn temp_file(name: &str, text: &str) -> (dx_test_scratch::TempDir, PathBuf) {
    let scratch = dx_test_scratch::tempdir(&format!("lsp_check_{name}"));
    let path = scratch.path().join("a b.pkl");
    fs::write(&path, text).unwrap();
    (scratch, path)
}

#[test]
fn collects_diagnostics_and_shuts_down() {
    let (_scratch, file) = temp_file("collect", "x = 1\n");
    let (writer, reader, handle) = fake_server(
        |uri| {
            vec![note(
                uri,
                &json!([{"range": {"start": {"line": 2i32, "character": 4i32}},
                    "severity": 2i32, "code": "unused", "message": "unused local"}]),
            )]
        },
        false,
    );
    let found = check(reader, writer, slice::from_ref(&file), &options()).unwrap();
    assert_eq!(
        found,
        vec![Diagnostic {
            code: "unused".to_owned(),
            col: 5,
            file,
            line: 3,
            message: "unused local".to_owned(),
            severity: 2,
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
    let (writer, reader, _handle) = fake_server(|uri| vec![note(uri, &json!([]))], false);
    assert_eq!(check(reader, writer, &[file], &options()).unwrap(), vec![]);
}

#[test]
fn missing_position_and_severity_default_to_line_one_error() {
    let (_scratch, file) = temp_file("defaults", "x = 1\n");
    let (writer, reader, _handle) = fake_server(
        |uri| {
            vec![note(
                uri,
                &json!([{"range": {"start": {}}, "message": "m"}]),
            )]
        },
        false,
    );
    let found = check(reader, writer, &[file], &options()).unwrap();
    assert_eq!(
        (found.len(), found[0].line, found[0].col, found[0].severity),
        (1usize, 1u64, 1u64, 1u64)
    );
}

fn check_beside_another_file(
    answers: impl Fn(&str) -> Vec<Value> + Send + 'static,
) -> Result<Vec<String>, String> {
    let (scratch, first) = temp_file("answers", "x = 1\n");
    let second = scratch.path().join("second.pkl");
    fs::write(&second, "y = 2\n").unwrap();
    let (writer, reader, _handle) = fake_server(
        move |uri| {
            if uri.ends_with("second.pkl") {
                vec![note(uri, &json!([]))]
            } else {
                answers(uri)
            }
        },
        false,
    );
    let found = check(reader, writer, &[first, second], &options())?;
    Ok(found.into_iter().map(|item| item.message).collect())
}

#[test]
fn a_second_answer_that_differs_is_an_error() {
    let one = json!({"range": {"start": {}}, "message": "one"});
    let two = json!({"range": {"start": {}}, "message": "two"});
    let error = check_beside_another_file(move |uri| {
        vec![note(uri, &json!([one])), note(uri, &json!([one, two]))]
    })
    .unwrap_err();
    assert!(
        error.contains("a b.pkl") && error.contains("1 and then 2 diagnostics"),
        "{error}"
    );
}

#[test]
fn a_repeated_answer_counts_once() {
    let answer = json!([{"range": {"start": {}}, "message": "m"}]);
    let found = check_beside_another_file(move |uri| vec![note(uri, &answer), note(uri, &answer)]);
    assert_eq!(found, Ok(vec!["m".to_owned()]));
}

#[test]
fn the_check_ends_when_every_file_has_diagnostics() {
    let (_scratch, file) = temp_file("ends", "x = 1\n");
    let uri = dx_path_core::uri(&file).unwrap();
    let mut answers = Vec::new();
    for answer in [
        json!({"jsonrpc": "2.0", "id": 1i32, "result": {"capabilities": {}}}),
        note(&uri, &json!([{"range": {"start": {}}, "message": "m"}])),
    ] {
        write_message(&mut answers, &answer).unwrap();
    }
    let found = check(Cursor::new(answers), Vec::new(), &[file], &options()).unwrap();
    let messages: Vec<&str> = found.iter().map(|item| item.message.as_str()).collect();
    assert_eq!(messages, ["m"]);
}

#[test]
fn a_file_is_opened_after_the_file_before_it_has_its_answer() {
    let scratch = dx_test_scratch::tempdir("lsp_check_order");
    let files = ["a.pkl", "b.pkl", "c.pkl"].map(|name| scratch.path().join(name));
    for file in &files {
        fs::write(file, "x = 1\n").unwrap();
    }
    let (from_client, writer) = io::pipe().expect("pipe");
    let (reader, mut to_client) = io::pipe().expect("pipe");
    let client = thread::spawn(move || check(reader, writer, &files, &options()));
    let mut input = BufReader::new(from_client);
    let mut next = || read_message(&mut input).unwrap().unwrap();
    assert_eq!(next()["method"], "initialize");
    write_message(
        &mut to_client,
        &json!({"jsonrpc": "2.0", "id": 1i32, "result": {"capabilities": {}}}),
    )
    .unwrap();
    assert_eq!(next()["method"], "initialized");
    for name in ["a.pkl", "b.pkl", "c.pkl"] {
        let opened = next();
        let uri = opened["params"]["textDocument"]["uri"].as_str().unwrap();
        assert!(uri.ends_with(name), "{uri}");
        let question = json!({"jsonrpc": "2.0", "id": name, "method": "workspace/configuration"});
        write_message(&mut to_client, &question).unwrap();
        assert_eq!(next()["id"], name);
        write_message(&mut to_client, &note(uri, &json!([]))).unwrap();
    }
    assert_eq!(next()["method"], "shutdown");
    assert_eq!(client.join().unwrap(), Ok(Vec::new()));
}

#[test]
fn silent_server_fails_closed_on_timeout() {
    let (_scratch, file) = temp_file("silent", "x = 1\n");
    let (writer, reader, _handle) = fake_server(|_| Vec::new(), false);
    let mut short = options();
    short.timeout = Duration::ZERO;
    let error = check(reader, writer, &[file], &short).unwrap_err();
    assert!(error.contains("timed out"), "{error}");
}

#[test]
fn crashed_server_fails_closed() {
    let (_scratch, file) = temp_file("crash", "x = 1\n");
    let (writer, reader, _handle) = fake_server(|_| Vec::new(), true);
    let error = check(reader, writer, &[file], &options()).unwrap_err();
    assert!(error.contains("closed"), "{error}");
}

#[test]
fn a_server_may_spell_the_uri_of_an_open_file_its_own_way() {
    let scratch = dx_test_scratch::tempdir("lsp_check_spelling");
    let file = scratch.path().join("a [b]+(c).pkl");
    fs::write(&file, "x = 1\n").unwrap();
    for (sent, answered) in [
        ("%5B", "%5b"),
        ("+", "%2B"),
        ("(c)", "%28c%29"),
        (".pkl", "%2Epkl"),
    ] {
        let (writer, reader, _handle) = fake_server(
            move |uri| {
                let spelled = uri.replace(sent, answered);
                assert_ne!(spelled, uri, "{sent}");
                vec![note(
                    &spelled,
                    &json!([{"range": {"start": {}}, "message": "m"}]),
                )]
            },
            false,
        );
        let found = check(reader, writer, slice::from_ref(&file), &options()).unwrap();
        let files: Vec<&PathBuf> = found.iter().map(|item| &item.file).collect();
        assert_eq!(files, [&file], "{sent} -> {answered}");
    }
}

#[test]
fn a_file_without_a_uri_is_refused_by_name() {
    let scratch = dx_test_scratch::tempdir("lsp_check_no_uri");
    fs::create_dir_all(scratch.path().join("sub")).unwrap();
    fs::write(scratch.path().join("a.pkl"), "x = 1\n").unwrap();
    let file = scratch.path().join("sub").join("..").join("a.pkl");
    let (writer, reader, _handle) = fake_server(|_| Vec::new(), false);
    let error = check(reader, writer, slice::from_ref(&file), &options()).unwrap_err();
    assert_eq!(
        error,
        format!(
            "path {} has no file URI that reads back as the same path",
            file.display()
        )
    );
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
        exception_headers(stderr, 2usize),
        vec![
            "java.lang.IllegalStateException: boom".to_owned(),
            "Caused by: java.nio.file.InvalidPathException: bad path".to_owned(),
        ]
    );
    assert_eq!(exception_headers(stderr, 8usize).len(), 3usize);
    assert_eq!(
        exception_headers("\tat x.Error(E.kt:1)\n", 8usize),
        Vec::<String>::new()
    );
}

fn run_with_fake_server(text: &str) -> i32 {
    let (_scratch, file) = temp_file("process", text);
    let server = dx_testing::env_file("DX_FAKE_LSP_SERVER");
    entry::run_process(&[
        "--language-id".to_owned(),
        "pkl".to_owned(),
        "--timeout-ms".to_owned(),
        dx_test_wait::time_left().as_millis().to_string(),
        "--".to_owned(),
        server.display().to_string(),
        "--".to_owned(),
        file.display().to_string(),
    ])
}

#[test]
fn the_process_exit_code_says_whether_the_server_found_problems() {
    assert_eq!(run_with_fake_server("x = 1\n"), 0i32);
    assert_eq!(run_with_fake_server("x = bad\n"), 1i32);
}

#[test]
fn a_bad_command_line_or_server_exits_two() {
    let absent = dx_test_scratch::tempdir("lsp_check_absent")
        .path()
        .join("absent");
    for args in [
        vec!["--language-id"],
        vec!["--timeout-ms", "later", "--", "server", "--"],
        vec!["--", "server"],
        vec!["--", "--"],
        vec!["--", absent.to_str().unwrap(), "--"],
    ] {
        let owned: Vec<String> = args.iter().map(|arg| (*arg).to_owned()).collect();
        assert_eq!(entry::run_process(&owned), 2i32, "{args:?}");
    }
}
