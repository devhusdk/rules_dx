#[cfg(test)]
#[path = "state_loss_output_tests.rs"]
mod state_loss_output_tests;
use dx_output::Severity;
use dx_output::findings::{DiagnosticEvent, FindingRecord, finding_value};
use dx_process_core::state_loss::Loss;
use serde_json::Value;
use std::io::{self, Write};

const FINISHED: &str = "\"command_finished\"";

#[derive(Debug)]
pub struct StateLossOutput<W: Write> {
    inner: W,
    json: bool,
    losses: fn() -> Vec<Loss>,
    partial: Vec<u8>,
}

impl<W: Write> StateLossOutput<W> {
    #[inline]
    pub const fn new(inner: W, json: bool, losses: fn() -> Vec<Loss>) -> Self {
        Self {
            inner,
            json,
            losses,
            partial: Vec::new(),
        }
    }

    fn line(&mut self, line: &[u8]) -> io::Result<()> {
        let finished = line
            .windows(FINISHED.len())
            .any(|window| window == FINISHED.as_bytes())
            .then(|| serde_json::from_slice::<Value>(line).ok())
            .flatten()
            .filter(|event| {
                event.get("event").and_then(Value::as_str) == Some("command_finished")
                    && event.get("correlation").is_none()
            });
        let losses = finished
            .as_ref()
            .map(|_| (self.losses)())
            .unwrap_or_default();
        let Some(mut event) = finished.filter(|_| !losses.is_empty()) else {
            return self.inner.write_all(line);
        };
        for loss in &losses {
            let mut diagnostic = DiagnosticEvent::new(severity(loss), "bazel", loss.message());
            diagnostic.rule = Some(loss.event.kind.code().to_owned());
            let mut text = serde_json::to_vec(&finding_value(&FindingRecord::single(diagnostic)))
                .map_err(io::Error::other)?;
            text.push(b'\n');
            self.inner.write_all(&text)?;
        }
        amend(&mut event, &losses);
        let mut text = serde_json::to_vec(&event).map_err(io::Error::other)?;
        text.push(b'\n');
        self.inner.write_all(&text)
    }
}

const fn severity(loss: &Loss) -> Severity {
    if loss.fails {
        Severity::Error
    } else {
        Severity::Warning
    }
}

fn amend(event: &mut Value, losses: &[Loss]) {
    let fails = losses.iter().any(|loss| loss.fails);
    let Some(fields) = event.as_object_mut() else {
        return;
    };
    if fails && fields.get("exit_code").and_then(Value::as_i64) == Some(0) {
        let _code = fields.insert("exit_code".to_owned(), Value::from(1i32));
        let _status = fields.insert("status".to_owned(), Value::from("failed"));
    }
    let Some(counts) = fields.get_mut("diagnostics") else {
        return;
    };
    for (key, failing) in [("error", true), ("warning", false)] {
        let added = losses.iter().filter(|loss| loss.fails == failing).count();
        if let Some(count) = counts.get_mut(key) {
            *count = Value::from(
                count
                    .as_u64()
                    .unwrap_or(0)
                    .saturating_add(u64::try_from(added).unwrap_or(u64::MAX)),
            );
        }
    }
}

impl<W: Write> Write for StateLossOutput<W> {
    #[inline]
    fn flush(&mut self) -> io::Result<()> {
        let rest = core::mem::take(&mut self.partial);
        self.inner.write_all(&rest)?;
        self.inner.flush()
    }

    #[inline]
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if !self.json {
            return self.inner.write(buf);
        }
        self.partial.extend_from_slice(buf);
        while let Some(end) = self.partial.iter().position(|byte| *byte == b'\n') {
            let line: Vec<u8> = self.partial.drain(..=end).collect();
            self.line(&line)?;
        }
        Ok(buf.len())
    }
}
