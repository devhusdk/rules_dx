use crate::spawn::Output;
use core::cell::RefCell;
use std::ffi::OsString;
use std::io::{self, BufRead, Write};

pub(crate) trait Host {
    fn call(&self, argv: &[OsString]) -> io::Result<Option<Output>>;
}

pub(crate) struct Piped<R, W> {
    pipes: RefCell<(R, W)>,
}

impl<R: BufRead, W: Write> Piped<R, W> {
    pub(crate) const fn new(reader: R, writer: W) -> Self {
        Self {
            pipes: RefCell::new((reader, writer)),
        }
    }
}

impl<R: BufRead, W: Write> Host for Piped<R, W> {
    fn call(&self, argv: &[OsString]) -> io::Result<Option<Output>> {
        let Some(words) = argv
            .iter()
            .map(|arg| arg.to_str())
            .collect::<Option<Vec<&str>>>()
        else {
            return Ok(None);
        };
        let mut pipes = self.pipes.borrow_mut();
        let (reader, writer) = &mut *pipes;
        serde_json::to_writer(&mut *writer, &serde_json::json!({ "argv": words }))?;
        writer.write_all(b"\n")?;
        writer.flush()?;
        let mut header = String::new();
        let _read = reader.read_line(&mut header)?;
        let fields: Vec<&str> = header.trim_end_matches('\n').split(' ').collect();
        match fields.as_slice() {
            ["spawn"] => Ok(None),
            ["ran", code, out_len, err_len] => {
                let stdout = read_exact(reader, out_len)?;
                let stderr = read_exact(reader, err_len)?;
                Ok(Some(Output {
                    code: Some(number(code)?),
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
