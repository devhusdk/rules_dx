use core::mem;
use dx_adopt::dependency_sets;
use dx_exec_core::common::set_field;
use dx_plan::args::Command;
use dx_plan::resolve::{AffectedSelection, RuleGraph, WidenedScope};
use serde_json::{Value, json};
use std::io;
use std::io::Write;
use std::path::Path;

pub(super) const SUMMARY_WIDENED_LIMIT: usize = 3;
pub(super) const WHY_CHAIN_LIMIT: usize = 6;
pub(super) const WHY_LINES_SHOWN: usize = 20;
pub(super) const BAZEL_LOCK: &str = "MODULE.bazel.lock";
pub(super) const BUILD_FILE_NAMES: [&str; 2] = ["BUILD.bazel", "BUILD"];

pub(crate) struct AffectedPlan {
    pub base: String,
    pub changed_files: Vec<String>,
    pub coverage_tests: Option<Vec<String>>,
    pub format: Vec<String>,
    pub generate: Vec<String>,
    pub graph: Option<RuleGraph>,
    pub lint: Vec<String>,
    pub queried_bazel: bool,
    pub skipped_packages: Vec<String>,
    pub targets: Vec<String>,
    pub tests: Vec<String>,
    pub typecheck: Vec<String>,
    pub unscoped: bool,
    pub whole_repo: bool,
    pub why: Vec<Why>,
    pub widened: Vec<WidenedScope>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Cause {
    Path(String),
    Repo(String),
    Scope(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Why {
    pub cause: Option<Cause>,
    pub chain: Vec<String>,
    pub reason: String,
    pub target: String,
}

impl Why {
    pub(super) fn json(&self) -> Value {
        let mut value = json!({"target": self.target, "reason": self.reason, "chain": self.chain});
        let from = match self.cause.as_ref() {
            Some(Cause::Path(path)) => Some(json!({"path": path})),
            Some(Cause::Repo(repo)) => Some(json!({"repo": repo})),
            Some(Cause::Scope(scope)) => Some(json!({"scope": scope})),
            None => None,
        };
        if let Some(from) = from {
            set_field(&mut value, "from", from);
        }
        value
    }

    pub(super) fn line(&self) -> String {
        let mut steps: Vec<String> = Vec::new();
        match self.cause.as_ref() {
            Some(Cause::Path(name) | Cause::Repo(name)) => steps.push(name.clone()),
            Some(Cause::Scope(scope)) if self.chain.first().is_some_and(|first| first != scope) => {
                steps.push(scope.clone());
            }
            Some(Cause::Scope(_)) | None => {}
        }
        let skip = usize::from(match (self.cause.as_ref(), self.chain.first()) {
            (Some(Cause::Path(path)), Some(first)) => label_path(first).as_deref() == Some(path),
            _ => false,
        });
        let kept: Vec<&String> = self.chain.iter().skip(skip).collect();
        if kept.len() > WHY_CHAIN_LIMIT {
            let tail = kept.len() - 2;
            steps.extend(kept.iter().take(2).map(|label| (*label).clone()));
            steps.push("...".to_owned());
            steps.extend(kept.iter().skip(tail).map(|label| (*label).clone()));
        } else {
            steps.extend(kept.into_iter().cloned());
        }
        if steps.is_empty() || steps == [self.target.clone()] {
            return format!("dx: affected: {} ({})", self.target, self.reason);
        }
        format!(
            "dx: affected: {}: {} ({})",
            self.target,
            steps.join(" -> "),
            self.reason
        )
    }
}

impl AffectedPlan {
    pub(super) const fn empty(&self) -> bool {
        self.targets.is_empty() && !self.unscoped
    }

    pub(super) fn json(&self, command: Command) -> Value {
        let widened: Vec<Value> = self
            .widened
            .iter()
            .map(|entry| {
                let mut value = json!({"scope": entry.scope, "reason": entry.reason});
                if !entry.repos.is_empty() {
                    set_field(&mut value, "repos", json!(entry.repos));
                }
                value
            })
            .collect();
        let mut value = json!({
            "base": self.base,
            "changed_files": self.changed_files,
            "targets": self.targets,
            "widened": widened,
            "whole_repo": self.whole_repo,
            "why": self.why.iter().map(Why::json).collect::<Vec<_>>(),
            "resolved_by": if self.queried_bazel { "bazel" } else { "files" },
        });
        if !self.skipped_packages.is_empty() {
            set_field(&mut value, "skipped_packages", json!(self.skipped_packages));
        }
        if command == Command::Check {
            set_field(&mut value, "tests", json!(self.tests));
            if let Some(coverage_tests) = self.coverage_tests.as_ref() {
                set_field(&mut value, "coverage_tests", json!(coverage_tests));
            }
        }
        value
    }

    pub(super) fn skipped_warning(&self) -> Option<String> {
        (!self.skipped_packages.is_empty()).then(|| {
            format!(
                "dx: warning: skipped {} packages that fail to load: {}",
                self.skipped_packages.len(),
                self.skipped_packages.join(", ")
            )
        })
    }

    pub(super) fn summary(&self) -> String {
        let base = short_base(&self.base);
        let mut widened: Vec<(bool, String)> = Vec::new();
        for entry in &self.widened {
            let item = (
                entry.scope != "//...",
                format!("{} ({})", entry.scope, entry.reason),
            );
            if !widened.contains(&item) {
                widened.push(item);
            }
        }
        widened.sort_by_key(|item| item.0);
        let widened_2: Vec<String> = widened.into_iter().map(|item| item.1).collect();
        let suffix = if widened_2.is_empty() {
            String::new()
        } else {
            let shown = widened_2
                .iter()
                .take(SUMMARY_WIDENED_LIMIT)
                .cloned()
                .collect::<Vec<_>>()
                .join(", ");
            match widened_2.len().saturating_sub(SUMMARY_WIDENED_LIMIT) {
                0 => format!("; widened to {shown}"),
                more => format!("; widened to {shown} and {more} more"),
            }
        };
        format!(
            "dx: affected: {} targets from {} changed files since baseline {base}{suffix}",
            self.targets.len(),
            self.changed_files.len()
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum LintScope {
    Dependents,
    DirectUsers,
}

pub(super) struct InjectAffected<'a> {
    affected: Value,
    done: bool,
    first: Vec<u8>,
    inner: &'a mut dyn Write,
}

impl<'a> InjectAffected<'a> {
    pub(super) fn finish(&mut self) -> io::Result<()> {
        if !self.done && !self.first.is_empty() {
            self.done = true;
            let pending = mem::take(&mut self.first);
            self.inner.write_all(&pending)?;
        }
        Ok(())
    }

    pub(super) fn new(inner: &'a mut dyn Write, affected: Value) -> Self {
        InjectAffected {
            affected,
            done: false,
            first: Vec::new(),
            inner,
        }
    }

    fn rewrite(&self, line: &[u8]) -> Vec<u8> {
        let Ok(Value::Object(mut event)) = serde_json::from_slice::<Value>(line) else {
            return line.to_vec();
        };
        if event.get("event").and_then(Value::as_str) != Some("command_started") {
            return line.to_vec();
        }
        drop(event.insert("affected".to_owned(), self.affected.clone()));
        serde_json::to_vec(&Value::Object(event)).unwrap_or_else(|_| line.to_vec())
    }
}

impl Write for InjectAffected<'_> {
    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }

    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if self.done {
            return self.inner.write(buf);
        }
        match buf
            .iter()
            .position(|byte| *byte == b'\n')
            .and_then(|end| buf.split_at_checked(end))
        {
            None => self.first.extend_from_slice(buf),
            Some((head, rest)) => {
                self.first.extend_from_slice(head);
                let line = mem::take(&mut self.first);
                self.done = true;
                let mut rewritten = self.rewrite(&line);
                rewritten.push(b'\n');
                self.inner.write_all(&rewritten)?;
                self.inner
                    .write_all(rest.strip_prefix(b"\n").unwrap_or(rest))?;
            }
        }
        Ok(buf.len())
    }
}

pub(super) fn label_path(label: &str) -> Option<String> {
    let (package, name) = label.strip_prefix("//")?.split_once(':')?;
    Some(if package.is_empty() {
        name.to_owned()
    } else {
        format!("{package}/{name}")
    })
}

pub(super) fn short_base(base: &str) -> String {
    base.chars().take(12).collect()
}

pub(super) fn resolving_line(base: &str) -> String {
    format!(
        "dx: affected: resolving changes since baseline {}",
        short_base(base)
    )
}

pub(super) const fn tests_only(command: Command) -> bool {
    matches!(command, Command::Test | Command::Coverage)
}

pub(super) fn audit_owned(workspace: &Path, target: &str) -> bool {
    match dependency_sets::load(workspace) {
        Ok(Some(registry)) => !dependency_sets::owning_sets(&registry, target).is_empty(),
        _ => false,
    }
}

pub(super) fn lint_scope(selection: &AffectedSelection, requested: LintScope) -> LintScope {
    if requested == LintScope::Dependents
        || selection
            .widened
            .iter()
            .any(|entry| !entry.repos.is_empty())
    {
        LintScope::Dependents
    } else {
        LintScope::DirectUsers
    }
}
