use core::fmt::{self, Formatter};
use core::mem;
use dx_output::OutputMode;
use dx_plan::args::Invocation;
use std::io::{self, Write};

#[derive(Clone, Copy, Debug)]
pub struct StreamHead {
    command: &'static str,
    mode: &'static str,
}

impl StreamHead {
    #[must_use]
    #[inline]
    pub fn of(invocation: &Invocation) -> Option<Self> {
        (invocation.output == OutputMode::Json).then(|| {
            let checks = invocation.command.supports_apply() && !invocation.applies();
            Self {
                command: invocation.command.name(),
                mode: if checks { "check" } else { "default" },
            }
        })
    }

    #[must_use]
    #[inline]
    pub const fn failed(command: &'static str) -> Self {
        Self {
            command,
            mode: "default",
        }
    }
}

pub struct FramedStream<'a> {
    head: Option<StreamHead>,
    inner: &'a mut dyn Write,
    line: Vec<u8>,
    open: bool,
    started: bool,
}

impl fmt::Debug for FramedStream<'_> {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        f.debug_struct("FramedStream")
            .field("head", &self.head)
            .finish_non_exhaustive()
    }
}

impl<'a> FramedStream<'a> {
    #[inline]
    pub fn new(inner: &'a mut dyn Write, head: Option<StreamHead>) -> Self {
        Self {
            head,
            inner,
            line: Vec::new(),
            open: false,
            started: false,
        }
    }

    fn open_before(&mut self, head: StreamHead, line: &[u8]) -> io::Result<()> {
        let Ok(value) = serde_json::from_slice::<serde_json::Value>(line) else {
            return Ok(());
        };
        let Some(event) = value.get("event").and_then(serde_json::Value::as_str) else {
            return Ok(());
        };
        if event != "command_started" && !self.open && (!self.started || event == "error") {
            let started =
                dx_output::command_started(head.command, head.mode).map_err(io::Error::other)?;
            let mut opening = Vec::new();
            dx_output::lifecycle::write_event(&mut opening, &started).map_err(io::Error::other)?;
            self.inner.write_all(&opening)?;
            self.open = true;
        }
        self.started = true;
        match event {
            "command_started" => self.open = true,
            "command_finished" => self.open = false,
            _ => {}
        }
        Ok(())
    }
}

impl Write for FramedStream<'_> {
    #[inline]
    fn flush(&mut self) -> io::Result<()> {
        let rest = mem::take(&mut self.line);
        self.inner.write_all(&rest)?;
        self.inner.flush()
    }

    #[inline]
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let Some(head) = self.head else {
            return self.inner.write(buf);
        };
        for piece in buf.split_inclusive(|byte| *byte == b'\n') {
            self.line.extend_from_slice(piece);
            if piece.ends_with(b"\n") {
                let line = mem::take(&mut self.line);
                self.open_before(head, &line)?;
                self.inner.write_all(&line)?;
            }
        }
        Ok(buf.len())
    }
}
