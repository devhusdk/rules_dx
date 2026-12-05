use crate::{Handler, main_with, serve};
use serde_json::Value;
use std::env;
use std::fs;
use std::io::Cursor;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::io::{self, Write};

#[derive(Clone, Default)]
struct Shared(Arc<Mutex<Vec<u8>>>);

impl Write for Shared {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.0.lock().expect("lock").write(buf)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

const ECHO: Handler = |args| match args.first().map(String::as_str) {
    Some("ok") => Ok(()),
    _ => Err(format!("bad {args:?}")),
};

fn temp(name: &str) -> PathBuf {
    let base = env::var_os("TEST_TMPDIR").map_or_else(env::temp_dir, PathBuf::from);
    let dir = base.join(name);
    fs::create_dir_all(&dir).expect("temp dir");
    dir
}

#[test]
fn serve_answers_each_request_by_id() {
    let input = "{\"arguments\":[\"ok\"],\"requestId\":3}\n\n{\"arguments\":[\"no\"],\"requestId\":4}\n";
    let shared = Shared::default();
    serve(ECHO, Cursor::new(input), shared.clone()).expect("serve");
    let text = String::from_utf8(shared.0.lock().expect("lock").clone()).expect("utf8");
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
        vec![(3, 0, String::new()), (4, 1, "bad [\"no\"]\n".to_owned())]
    );
}

#[test]
fn serve_rejects_a_request_that_is_not_json() {
    let err = serve(ECHO, Cursor::new("nope\n"), Shared::default()).expect_err("bad json");
    assert_eq!(err.kind(), io::ErrorKind::InvalidData);
}

#[test]
fn params_files_expand_one_argument_per_line() {
    let params = temp("params").join("args.params");
    fs::write(&params, "ok\n\n").expect("params");
    let arg = format!("@{}", params.display());
    assert_eq!(main_with("t", ECHO, &[arg]), 0);
    assert_eq!(main_with("t", ECHO, &["no".to_owned()]), 1);
    assert_eq!(main_with("t", ECHO, &["@/nonexistent/params".to_owned()]), 1);
}
