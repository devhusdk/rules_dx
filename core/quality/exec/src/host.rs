use crate::spawn::{self, Output};
use core::cell::RefCell;
use core::time::Duration;
use std::ffi::OsString;
use std::io::{self, BufRead, Write};
use std::path::Path;
use std::sync::mpsc;
use std::thread;

type Answer = io::Result<Option<Output>>;

pub(crate) trait Host {
    fn call(&self, argv: &[OsString], cwd: &Path, limit: Duration) -> Answer;
}

pub(crate) struct Piped<W> {
    answers: mpsc::Receiver<Answer>,
    requests: RefCell<W>,
}

impl<W: Write> Piped<W> {
    pub(crate) fn new(mut reader: impl BufRead + Send + 'static, writer: W) -> Self {
        let (sender, answers) = mpsc::channel();
        let _reading = thread::spawn(move || {
            loop {
                let answer = read_answer(&mut reader);
                let last = answer.is_err();
                if sender.send(answer).is_err() || last {
                    break;
                }
            }
        });
        Self {
            answers,
            requests: RefCell::new(writer),
        }
    }
}

impl<W: Write> Host for Piped<W> {
    fn call(&self, argv: &[OsString], cwd: &Path, limit: Duration) -> Answer {
        let words: Option<Vec<&str>> = argv.iter().map(|arg| arg.to_str()).collect();
        let (Some(words), Some(cwd)) = (words, cwd.to_str()) else {
            return Ok(None);
        };
        let mut writer = self.requests.borrow_mut();
        serde_json::to_writer(
            &mut *writer,
            &serde_json::json!({ "argv": words, "cwd": cwd }),
        )?;
        writer.write_all(b"\n")?;
        writer.flush()?;
        spawn::within(&self.answers, limit)?
    }
}

fn read_answer(reader: &mut impl BufRead) -> Answer {
    let mut header = String::new();
    let _read = reader.read_line(&mut header)?;
    let fields: Vec<&str> = header.trim_end_matches('\n').split(' ').collect();
    match fields.as_slice() {
        ["spawn"] => Ok(None),
        ["ran", code, out_len, err_len] => {
            let stdout = read_exact(reader, out_len)?;
            let stderr = read_exact(reader, err_len)?;
            Ok(Some(Output {
                exit: Ok(number(code)?),
                stderr,
                stdout,
            }))
        }
        _ => Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("bad host answer {header:?}"),
        )),
    }
}

fn number<T: core::str::FromStr>(text: &str) -> io::Result<T> {
    text.parse().map_err(|_err| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            format!("bad host number {text:?}"),
        )
    })
}

fn read_exact(reader: &mut impl BufRead, len: &str) -> io::Result<Vec<u8>> {
    let mut bytes = vec![0; number(len)?];
    reader.read_exact(&mut bytes)?;
    Ok(bytes)
}
