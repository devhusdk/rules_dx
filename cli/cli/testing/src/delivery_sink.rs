use std::io::{self, Write};

#[derive(Clone, Copy, Debug)]
pub enum Fault {
    FlushFails(io::ErrorKind),
    None,
    OneByteWrites,
    WriteFails(io::ErrorKind),
}

#[derive(Debug)]
pub struct Sink {
    bytes: Vec<u8>,
    fail_from_write: usize,
    fault: Fault,
    writes: usize,
}

impl Sink {
    #[must_use]
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    #[must_use]
    pub fn names(&self) -> Vec<String> {
        self.text()
            .lines()
            .map(|line| {
                let value: serde_json::Value = serde_json::from_str(line).expect("event line");
                value["event"].as_str().expect("event name").to_owned()
            })
            .collect()
    }

    #[must_use]
    pub fn new(fault: Fault, fail_from_write: usize) -> Self {
        Self {
            bytes: Vec::new(),
            fail_from_write,
            fault,
            writes: 0,
        }
    }

    #[must_use]
    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.bytes).into_owned()
    }

    #[must_use]
    pub fn writes(&self) -> usize {
        self.writes
    }
}

impl Write for Sink {
    fn flush(&mut self) -> io::Result<()> {
        match self.fault {
            Fault::FlushFails(kind) => Err(io::Error::from(kind)),
            Fault::None | Fault::WriteFails(_) | Fault::OneByteWrites => Ok(()),
        }
    }

    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.writes = self.writes.saturating_add(1);
        match self.fault {
            Fault::WriteFails(kind) if self.writes >= self.fail_from_write => {
                Err(io::Error::from(kind))
            }
            Fault::OneByteWrites if !buf.is_empty() => {
                self.bytes.push(buf[0]);
                Ok(1)
            }
            Fault::None | Fault::WriteFails(_) | Fault::FlushFails(_) | Fault::OneByteWrites => {
                self.bytes.extend_from_slice(buf);
                Ok(buf.len())
            }
        }
    }
}
