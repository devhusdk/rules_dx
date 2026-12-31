use crate::server::Servers;
use crate::spawn::{self, Output, Service};
use core::cell::{Cell, RefCell};
use core::time::Duration;
use std::collections::BTreeMap;
use std::ffi::OsString;
use std::io::{self, BufRead, Write};
use std::path::Path;
use std::sync::mpsc;
use std::thread;

type Answer = io::Result<Option<Output>>;
type Reply = io::Result<(Option<Output>, u16)>;

#[derive(Clone, Copy)]
pub(crate) struct Call<'call> {
    pub(crate) argv: &'call [OsString],
    pub(crate) cwd: &'call Path,
    pub(crate) env: &'call [(OsString, OsString)],
    pub(crate) limit: Duration,
    pub(crate) serve: Option<&'call [String]>,
}

pub(crate) trait Host {
    fn call(&self, call: &Call<'_>) -> Answer;
}

pub(crate) struct Backends<'host> {
    pub(crate) hosted: Option<&'host dyn Host>,
    pub(crate) servers: Option<Servers<'host>>,
}

impl Host for Backends<'_> {
    fn call(&self, call: &Call<'_>) -> Answer {
        match (&self.servers, self.hosted) {
            (Some(servers), _) if call.serve.is_some() => servers.call(call),
            (_, Some(hosted)) if call.serve.is_none() => hosted.call(&Call { env: &[], ..*call }),
            _ => Ok(None),
        }
    }
}

pub(crate) struct Piped<W> {
    answers: mpsc::Receiver<Reply>,
    held: Cell<u16>,
    requests: RefCell<W>,
    process: Option<Service>,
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
            held: Cell::new(0),
            requests: RefCell::new(writer),
            process: None,
        }
    }

    pub(crate) fn served_by(self, process: Service) -> Self {
        Self {
            process: Some(process),
            ..self
        }
    }

    fn cpu_time(&self) -> io::Result<Duration> {
        self.process
            .as_ref()
            .map_or(Ok(Duration::ZERO), Service::cpu_time)
    }

    pub(crate) const fn held(&self) -> u16 {
        self.held.get()
    }
}

impl<W: Write> Host for Piped<W> {
    fn call(&self, call: &Call<'_>) -> Answer {
        let words: Option<Vec<&str>> = call.argv.iter().map(|arg| arg.to_str()).collect();
        let env: Option<BTreeMap<&str, &str>> = call
            .env
            .iter()
            .map(|pair| pair.0.to_str().zip(pair.1.to_str()))
            .collect();
        let (Some(words), Some(cwd), Some(env)) = (words, call.cwd.to_str(), env) else {
            return Ok(None);
        };
        let mut request = serde_json::json!({ "argv": words, "cwd": cwd });
        if let (false, Some(fields)) = (env.is_empty(), request.as_object_mut()) {
            let _new = fields.insert("env".to_owned(), serde_json::json!(env));
        }
        let mut writer = self.requests.borrow_mut();
        serde_json::to_writer(&mut *writer, &request)?;
        writer.write_all(b"\n")?;
        writer.flush()?;
        let (answer, held) = spawn::within(&self.answers, call.limit, &|| self.cpu_time())??;
        self.held.set(held);
        Ok(answer)
    }
}

fn read_answer(reader: &mut impl BufRead) -> Reply {
    let mut header = String::new();
    let _read = reader.read_line(&mut header)?;
    let fields: Vec<&str> = header.trim_end_matches('\n').split(' ').collect();
    match fields.as_slice() {
        ["spawn"] => Ok((None, 0)),
        ["ran", code, out_len, err_len, held @ ..] if held.len() <= 1 => {
            let stdout = read_exact(reader, out_len)?;
            let stderr = read_exact(reader, err_len)?;
            let output = Output {
                exit: Ok(number(code)?),
                stderr,
                stdout,
            };
            let held = held.first().map_or(Ok(0), |text| number(text))?;
            Ok((Some(output), held))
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
