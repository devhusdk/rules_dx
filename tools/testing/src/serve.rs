use dx_test_scratch::KillOnDrop;
use serde_json::json;
use std::io::{BufRead as _, BufReader, Read as _, Write as _};
use std::path::Path;
use std::process::{ChildStdin, ChildStdout, Command, Stdio};

#[derive(Debug, PartialEq, Eq)]
pub struct Answer {
    pub code: i32,
    pub stdout: String,
    pub stderr: String,
}

#[derive(Debug)]
pub struct ToolServer {
    _child: KillOnDrop,
    requests: ChildStdin,
    answers: BufReader<ChildStdout>,
}

impl ToolServer {
    pub fn start(command: &mut Command) -> Self {
        let mut child = command
            .arg("--dx-serve")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .expect("start the server");
        let requests = child.stdin.take().expect("stdin");
        let answers = BufReader::new(child.stdout.take().expect("stdout"));
        Self {
            _child: KillOnDrop::new(child),
            requests,
            answers,
        }
    }

    pub fn ask(&mut self, cwd: &Path, argv: &[&str]) -> Option<Answer> {
        let request = json!({ "argv": argv, "cwd": cwd });
        writeln!(self.requests, "{request}").expect("send");
        let mut header = String::new();
        let _read = self.answers.read_line(&mut header).expect("header");
        let fields: Vec<&str> = header.split_whitespace().collect();
        let ["ran", code, out, err, ..] = fields.as_slice() else {
            assert_eq!(fields, ["spawn"]);
            return None;
        };
        let stdout = self.read(out);
        let stderr = self.read(err);
        Some(Answer {
            code: code.parse().expect("code"),
            stdout,
            stderr,
        })
    }

    fn read(&mut self, length: &str) -> String {
        let mut bytes = vec![0; length.parse().expect("length")];
        self.answers.read_exact(&mut bytes).expect("body");
        String::from_utf8(bytes).expect("utf-8")
    }
}
