use core::cell::RefCell;
use dx_plan::resolve::changed::unverified::RunRecord;
use serde_json::Value;
use std::io::{self, Write};
use std::mem;

pub(super) struct Observed<'a> {
    inner: &'a mut dyn Write,
    line: Vec<u8>,
    on_phase: &'a mut dyn FnMut(&str, &RunRecord),
    record: RunRecord,
}

impl<'a> Observed<'a> {
    pub(super) fn new(
        inner: &'a mut dyn Write,
        on_phase: &'a mut dyn FnMut(&str, &RunRecord),
    ) -> Self {
        Observed {
            inner,
            line: Vec::new(),
            on_phase,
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
                let text = |key: &str| event.get(key).and_then(Value::as_str);
                if text("event") == Some("phase_finished")
                    && let Some(phase) = text("phase")
                {
                    (self.on_phase)(phase, &self.record);
                }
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

pub(super) struct Shared<'cell, 'out>(pub(super) &'cell RefCell<&'out mut dyn Write>);

impl Write for Shared<'_, '_> {
    fn flush(&mut self) -> io::Result<()> {
        self.0.borrow_mut().flush()
    }

    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.0.borrow_mut().write(buf)
    }
}
