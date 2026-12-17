use dx_plan::resolve::changed::unverified::RunRecord;
use serde_json::Value;
use std::io::{self, Write};
use std::mem;

pub(super) struct Observed<'a> {
    inner: &'a mut dyn Write,
    line: Vec<u8>,
    record: RunRecord,
}

impl<'a> Observed<'a> {
    pub(super) fn new(inner: &'a mut dyn Write) -> Self {
        Observed {
            inner,
            line: Vec::new(),
            record: RunRecord::default(),
        }
    }

    pub(super) fn into_record(self) -> RunRecord {
        self.record
    }

    fn scan(&mut self, bytes: &[u8]) {
        let mut rest = bytes;
        while let Some(end) = rest.iter().position(|byte| *byte == b'\n') {
            let (head, tail) = rest.split_at(end);
            self.line.extend_from_slice(head);
            let line = mem::take(&mut self.line);
            if let Ok(event) = serde_json::from_slice::<Value>(&line) {
                self.record.observe(&event);
            }
            rest = tail.get(1..).unwrap_or_default();
        }
        self.line.extend_from_slice(rest);
    }
}

impl Write for Observed<'_> {
    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }

    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let written = self.inner.write(buf)?;
        self.scan(buf.get(..written).unwrap_or_default());
        Ok(written)
    }
}

pub(super) struct Withheld<'a> {
    event: Option<&'static str>,
    held: Vec<u8>,
    inner: &'a mut dyn Write,
    line: Vec<u8>,
}

impl<'a> Withheld<'a> {
    pub(super) fn new(inner: &'a mut dyn Write, event: Option<&'static str>) -> Self {
        Withheld {
            event,
            held: Vec::new(),
            inner,
            line: Vec::new(),
        }
    }

    pub(super) fn into_held(mut self) -> io::Result<Vec<u8>> {
        let rest = mem::take(&mut self.line);
        self.inner.write_all(&rest)?;
        Ok(self.held)
    }
}

impl Write for Withheld<'_> {
    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }

    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let Some(name) = self.event else {
            return self.inner.write(buf);
        };
        let mut rest = buf;
        while let Some(end) = rest.iter().position(|byte| *byte == b'\n') {
            let (head, tail) = rest.split_at(end.saturating_add(1));
            self.line.extend_from_slice(head);
            let line = mem::take(&mut self.line);
            let named = serde_json::from_slice::<Value>(&line)
                .is_ok_and(|event| event.get("event").and_then(Value::as_str) == Some(name));
            if named {
                self.held.extend_from_slice(&line);
            } else {
                self.inner.write_all(&line)?;
            }
            rest = tail;
        }
        self.line.extend_from_slice(rest);
        Ok(buf.len())
    }
}
