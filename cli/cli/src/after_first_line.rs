use core::mem;
use std::io::{self, Write};

#[derive(Debug)]
pub struct AfterFirstLine<W: Write> {
    inner: W,
    pending: Vec<u8>,
}

impl<W: Write> AfterFirstLine<W> {
    #[inline]
    pub const fn new(inner: W, pending: Vec<u8>) -> Self {
        Self { inner, pending }
    }
}

impl<W: Write> Write for AfterFirstLine<W> {
    #[inline]
    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }

    #[inline]
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if self.pending.is_empty() {
            return self.inner.write(buf);
        }
        match buf.iter().position(|byte| *byte == b'\n') {
            None => self.inner.write(buf),
            Some(end) => {
                let (line, rest) = buf.split_at(end + 1);
                self.inner.write_all(line)?;
                let pending = mem::take(&mut self.pending);
                self.inner.write_all(&pending)?;
                self.inner.write_all(rest)?;
                Ok(buf.len())
            }
        }
    }
}
