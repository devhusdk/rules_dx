use super::model::AffectedPlan;
use dx_plan::resolve::exclude;
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::io::{self, Write};
use std::mem;

const PASSING: [&str; 3] = ["passed", "flaky", "skipped"];

pub(super) struct ShadowRelay<'a> {
    affected: Value,
    failed: BTreeSet<String>,
    inner: &'a mut dyn Write,
    line: Vec<u8>,
    rebuilt: BTreeSet<String>,
    selected: Vec<String>,
    selected_count: usize,
    whole_repo: bool,
}

impl<'a> ShadowRelay<'a> {
    pub(super) fn finish(&mut self) -> io::Result<()> {
        if self.line.is_empty() {
            return Ok(());
        }
        let rest = mem::take(&mut self.line);
        self.inner.write_all(&rest)
    }

    pub(super) fn new(inner: &'a mut dyn Write, plan: &AffectedPlan, affected: Value) -> Self {
        let mut selected: Vec<String> = plan
            .targets
            .iter()
            .chain(&plan.tests)
            .chain(plan.coverage_tests.iter().flatten())
            .chain(&plan.format)
            .chain(&plan.lint)
            .chain(&plan.typecheck)
            .cloned()
            .collect();
        selected.sort();
        selected.dedup();
        ShadowRelay {
            affected,
            failed: BTreeSet::new(),
            inner,
            line: Vec::new(),
            rebuilt: BTreeSet::new(),
            selected_count: plan.targets.len(),
            selected,
            whole_repo: plan.whole_repo,
        }
    }

    fn missed(&self) -> Vec<Value> {
        if self.whole_repo {
            return Vec::new();
        }
        let outside = |target: &&String| !exclude::covered(&self.selected, target);
        let failed = self
            .failed
            .iter()
            .filter(outside)
            .map(|target| json!({"target": target, "outcome": "failed"}));
        let rebuilt = self
            .rebuilt
            .difference(&self.failed)
            .filter(outside)
            .map(|target| json!({"target": target, "outcome": "rebuilt"}));
        failed.chain(rebuilt).collect()
    }

    fn observe(&mut self, event: &Value) {
        let text = |key: &str| event.get(key).and_then(Value::as_str);
        match text("event") {
            Some("test_outcome") if event.get("final").and_then(Value::as_bool) != Some(false) => {
                let (Some(target), Some(outcome)) = (text("target"), text("outcome")) else {
                    return;
                };
                if !PASSING.contains(&outcome) {
                    let _new = self.failed.insert(target.to_owned());
                } else if event.get("cached").and_then(Value::as_bool) == Some(false) {
                    let _new = self.rebuilt.insert(target.to_owned());
                }
            }
            Some("build_failure") => {
                if let Some(target) = text("target") {
                    let _new = self.failed.insert(target.to_owned());
                }
            }
            Some("diagnostic") if text("severity") == Some("error") => {
                let origins = event.get("origins").and_then(Value::as_array);
                for origin in origins.into_iter().flatten() {
                    if let Some(target) = origin.get("target").and_then(Value::as_str) {
                        let _new = self.failed.insert(target.to_owned());
                    }
                }
            }
            _ => {}
        }
    }

    fn rewrite(&mut self, line: &[u8]) -> Vec<u8> {
        let Ok(Value::Object(mut event)) = serde_json::from_slice::<Value>(line) else {
            return line.to_vec();
        };
        let name = event
            .get("event")
            .and_then(Value::as_str)
            .map(str::to_owned);
        match name.as_deref() {
            Some("command_started") => {
                drop(event.insert("affected".to_owned(), self.affected.clone()));
            }
            Some("command_finished") => {
                let shadow = json!({"selected": self.selected_count, "missed": self.missed()});
                drop(event.insert("shadow".to_owned(), shadow));
            }
            _ => {
                let event = Value::Object(event);
                self.observe(&event);
                return line.to_vec();
            }
        }
        serde_json::to_vec(&Value::Object(event)).unwrap_or_else(|_| line.to_vec())
    }
}

impl Write for ShadowRelay<'_> {
    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }

    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let mut rest = buf;
        while let Some(end) = rest.iter().position(|byte| *byte == b'\n') {
            let (head, tail) = rest.split_at(end);
            self.line.extend_from_slice(head);
            let line = mem::take(&mut self.line);
            let mut rewritten = self.rewrite(&line);
            rewritten.push(b'\n');
            self.inner.write_all(&rewritten)?;
            rest = tail.get(1..).unwrap_or_default();
        }
        self.line.extend_from_slice(rest);
        Ok(buf.len())
    }
}
