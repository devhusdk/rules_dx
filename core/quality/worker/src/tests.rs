use crate::{Handler, main_with, serve};
use serde_json::Value;
use std::fmt::Write as _;
use std::fs::{self, File};
use std::io::{self, Cursor, Write};

const ECHO: Handler = |args, _inputs| match args.first().map(String::as_str) {
    Some("ok") => Ok(()),
    _ => Err(format!("bad {args:?}")),
};

#[test]
fn serve_answers_each_request_by_id() {
    let input =
        "{\"arguments\":[\"ok\"],\"requestId\":3}\n\n{\"arguments\":[\"no\"],\"requestId\":4}\n";
    let scratch = dx_test_scratch::tempdir("dx-worker-serve-");
    let sink = scratch.path().join("responses.jsonl");
    serve(ECHO, Cursor::new(input), File::create(&sink).expect("sink")).expect("serve");
    let text = fs::read_to_string(&sink).expect("responses");
    let mut responses: Vec<(i64, i64, String)> = text
        .lines()
        .map(|line| {
            let value: Value = serde_json::from_str(line).expect("json");
            (
                value["requestId"].as_i64().expect("id"),
                value["exitCode"].as_i64().expect("code"),
                value["output"].as_str().expect("output").to_owned(),
            )
        })
        .collect();
    responses.sort();
    assert_eq!(
        responses,
        vec![
            (3i64, 0i64, String::new()),
            (4i64, 1i64, "bad [\"no\"]\n".to_owned())
        ]
    );
}

#[test]
fn serve_answers_a_request_whose_handler_panics() {
    let panics: Handler = |_args, _inputs| panic!("boom");
    let scratch = dx_test_scratch::tempdir("dx-worker-panic-");
    let sink = scratch.path().join("responses.jsonl");
    serve(
        panics,
        Cursor::new("{\"arguments\":[],\"requestId\":7}\n"),
        File::create(&sink).expect("sink"),
    )
    .expect("serve");
    let text = fs::read_to_string(&sink).expect("responses");
    let response: Value = serde_json::from_str(text.trim()).expect("one response");
    assert_eq!(response["requestId"].as_i64(), Some(7i64));
    assert_eq!(response["exitCode"].as_i64(), Some(1i64));
}

#[test]
fn serve_passes_each_input_path_and_digest_to_the_handler() {
    let echo: Handler = |_args, inputs| Err(format!("{inputs:?}"));
    let scratch = dx_test_scratch::tempdir("dx-worker-inputs-");
    let sink = scratch.path().join("responses.jsonl");
    let request = "{\"inputs\":[{\"path\":\"a\",\"digest\":\"1\"}],\"requestId\":1}\n";
    serve(
        echo,
        Cursor::new(request),
        File::create(&sink).expect("sink"),
    )
    .expect("serve");
    let text = fs::read_to_string(&sink).expect("responses");
    let response: Value = serde_json::from_str(text.trim()).expect("one response");
    assert_eq!(response["output"].as_str(), Some("Some({\"a\": \"1\"})\n"));
}

#[test]
fn serve_rejects_a_request_that_is_not_json() {
    let scratch = dx_test_scratch::tempdir("dx-worker-not-json-");
    let sink = scratch.path().join("responses.jsonl");
    let err = serve(
        ECHO,
        Cursor::new("nope\n"),
        File::create(&sink).expect("sink"),
    )
    .expect_err("bad json");
    assert_eq!(err.kind(), io::ErrorKind::InvalidData);
}

#[test]
fn params_files_expand_one_argument_per_line() {
    let scratch = dx_test_scratch::tempdir("dx-worker-params-");
    let params = scratch.path().join("args.params");
    fs::write(&params, "ok\n\n").expect("params");
    let arg = format!("@{}", params.display());
    assert_eq!(main_with("t", ECHO, &[arg]), 0i32);
    assert_eq!(main_with("t", ECHO, &["no".to_owned()]), 1i32);
    assert_eq!(
        main_with("t", ECHO, &["@/nonexistent/params".to_owned()]),
        1i32
    );
}

struct FailsFirstWrite {
    failed: bool,
}

impl Write for FailsFirstWrite {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if self.failed {
            return Ok(buf.len());
        }
        self.failed = true;
        Err(io::Error::other("disk full"))
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[test]
fn serve_reports_a_write_error_from_any_request() {
    let mut input = String::new();
    for id in 0..64 {
        writeln!(input, "{{\"arguments\":[\"ok\"],\"requestId\":{id}}}").expect("append a request");
    }
    let err = serve(ECHO, Cursor::new(input), FailsFirstWrite { failed: false })
        .expect_err("the failed write surfaces");
    assert_eq!(err.to_string(), "disk full");
}
