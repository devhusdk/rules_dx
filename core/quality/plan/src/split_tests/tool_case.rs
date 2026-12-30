use super::fixtures::slashed;
use super::shard::{KILLED, Out, Planned, Shard, Texts, commands};
use quality_commands::exec;
use quality_exec::schema::{CleanReport, Command};
use quality_result::proto::{Diagnostic, Severity};
use std::collections::BTreeMap;

pub(super) type Pairs = &'static [(&'static str, &'static str)];
pub(super) type Found = (&'static str, &'static str, Severity, &'static str);

#[derive(Clone, Copy)]
pub(super) struct ToolCase {
    pub(super) args: &'static [&'static str],
    pub(super) clean: Out<'static>,
    pub(super) dirty: Out<'static>,
    pub(super) each_file: bool,
    pub(super) env: Pairs,
    pub(super) failures: &'static [(Out<'static>, &'static str)],
    pub(super) fix: Option<ToolFix>,
    pub(super) found: &'static [Found],
    pub(super) shard: Shard,
}

#[derive(Clone, Copy)]
pub(super) struct ToolFix {
    pub(super) args: &'static [&'static str],
    pub(super) changed: Texts,
}

pub(super) fn arguments(command: &Command) -> Vec<String> {
    command
        .argv
        .iter()
        .skip(1)
        .map(|arg| {
            let is_program = arg.contains('\n');
            if is_program {
                arg.clone()
            } else {
                slashed(arg)
            }
        })
        .collect()
}

pub(super) fn tool_env(command: &Command) -> Vec<(&str, String)> {
    command
        .env
        .iter()
        .filter(|pair| {
            let key = pair.0.as_str();
            !["TMPDIR", "TEMP", "TMP", "LANG"].contains(&key)
                && exec::FIXED_ENV.iter().all(|fixed| fixed.0 != key)
        })
        .map(|pair| (pair.0.as_str(), slashed(&pair.1)))
        .collect()
}

pub(super) fn found_in(id: &str, diagnostics: &[Diagnostic]) -> Vec<(String, String, i32, String)> {
    diagnostics
        .iter()
        .map(|found| {
            assert_eq!(found.tool_id, id);
            (
                found.path.clone(),
                found.rule_id.clone(),
                found.severity,
                found.message.clone(),
            )
        })
        .collect()
}

pub(super) fn wanted(found: &[Found]) -> Vec<(String, String, i32, String)> {
    found
        .iter()
        .map(|&(path, rule, severity, message)| {
            (
                path.to_owned(),
                rule.to_owned(),
                i32::from(severity),
                message.to_owned(),
            )
        })
        .collect()
}

impl ToolCase {
    fn first(&self, planned: &Planned, out: Out<'static>) -> Vec<Out<'static>> {
        let mut outs = vec![self.clean; planned.batches().len()];
        outs[0] = out;
        outs
    }

    pub(super) fn assert_plan(&self) {
        let id = self.shard.id;
        let planned = self.shard.planned();
        let stage = &planned.plan.stages[0];
        assert_eq!(stage.checks.len(), 1, "{id}");
        assert!(
            stage.checks[0]
                .files
                .as_ref()
                .is_none_or(|files| *files == stage.files),
            "{id}"
        );
        assert_eq!(stage.check_budget == Some(0), self.each_file, "{id}");
        assert_eq!(arguments(planned.check()), self.args, "{id}");
        if let Some((config, _)) = self.shard.config {
            assert!(planned.tool_files().contains(&config), "{id}");
        }
        for command in commands(&planned.plan) {
            let env = tool_env(command);
            let seen: Vec<(&str, &str)> = env.iter().map(|pair| (pair.0, &*pair.1)).collect();
            assert_eq!(seen, self.env, "{id}");
        }
        assert_eq!(
            stage.fix.as_ref().map(|fix| arguments(&fix.command)),
            self.fix
                .map(|fix| fix.args.iter().map(|&arg| arg.to_owned()).collect()),
            "{id}"
        );
    }

    pub(super) fn assert_findings(&self) {
        let id = self.shard.id;
        let planned = self.shard.planned();
        let dirty = planned.checked(&self.first(&planned, self.dirty)).unwrap();
        assert_eq!(
            found_in(id, &dirty.initial_diagnostics),
            wanted(self.found),
            "{id}"
        );
        let clean = planned.checked(&self.first(&planned, self.clean)).unwrap();
        assert_eq!(clean.initial_diagnostics, [], "{id}");
        self.assert_clean_report(&planned);
    }

    fn assert_clean_report(&self, planned: &Planned) {
        let id = self.shard.id;
        let stage = &planned.plan.stages[0];
        let Some(fix) = stage.fix.as_ref().filter(|_| self.fix.is_some()) else {
            return;
        };
        let texts: BTreeMap<String, String> = self
            .shard
            .files
            .iter()
            .chain(self.fix.iter().flat_map(|case| case.changed))
            .map(|&(rel, text)| (rel.to_owned(), text.to_owned()))
            .collect();
        for run in planned.runs(&self.first(planned, self.dirty)).unwrap() {
            let proven = fix.clean_report.clean_files(&run, &texts);
            let named = self.found.iter().find(|found| {
                fix.clean_report != CleanReport::MessageList && proven.contains(found.0)
            });
            assert_eq!(named, None, "{id}: a file with a finding is not clean");
        }
        if fix.clean_report == CleanReport::None {
            return;
        }
        for run in planned.runs(&self.first(planned, self.clean)).unwrap() {
            let proven: Vec<&str> = fix
                .clean_report
                .clean_files(&run, &texts)
                .into_iter()
                .collect();
            let mut batch: Vec<&str> = run.batch.iter().map(String::as_str).collect();
            batch.sort_unstable();
            assert_eq!(proven, batch, "{id}: a clean run proves its files clean");
        }
    }

    pub(super) fn assert_failures(&self) {
        let id = self.shard.id;
        let planned = self.shard.planned();
        for &(out, wanted) in self.failures.iter().chain(&[(KILLED, "was killed by")]) {
            let error = planned.checked(&self.first(&planned, out)).unwrap_err();
            assert!(slashed(&error).contains(wanted), "{id}: {error}");
        }
    }

    pub(super) fn assert_fix(&self) {
        let Some(fix) = self.fix else {
            return;
        };
        let id = self.shard.id;
        let planned = self.shard.planned();
        let before = self.first(&planned, self.dirty);
        let none: &[Found] = &[];
        let (fixed, left) = if fix.changed.is_empty() {
            (planned.checked(&before), self.found)
        } else {
            let after = self.first(&planned, self.clean);
            (planned.settled(&before, fix.changed, &after), none)
        };
        let fixed = fixed.unwrap();
        assert_eq!(
            found_in(id, &fixed.initial_diagnostics),
            wanted(self.found),
            "{id}"
        );
        assert_eq!(
            found_in(id, &fixed.terminal_diagnostics),
            wanted(left),
            "{id}"
        );
        let rewritten: Vec<&str> = fixed.replacements.iter().map(|file| &*file.path).collect();
        let changed: Vec<&str> = fix.changed.iter().map(|file| file.0).collect();
        assert_eq!(rewritten, changed, "{id}");
    }
}
