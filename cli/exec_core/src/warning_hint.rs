use crate::bazel_hint::Hint;
use alloc::collections::{BTreeMap, BTreeSet};
use dx_bep::FailedAction;
use dx_error::code::ErrorCode;
use dx_families::{WarningRow, warning_rows};
use dx_tool_sys::text::strip_ansi;
use regex::Regex;

const HEADER: &str = r"error executing (\S+) command(?: \(from (\S+) rule target ([^\s\])]+))?";
const PLACE: &str = r#"^(?:\s*--> |File "|-- .*Error: )?((?:[A-Za-z]:)?[^\s:"(]+\.\w+)["(:]"#;
const SHOWN_FLAGS: usize = 5;

struct Failure {
    external: bool,
    kind: Option<String>,
    mnemonic: String,
    output: String,
}

#[derive(Default)]
struct Answer {
    advice: BTreeSet<&'static str>,
    external: bool,
    flags: BTreeMap<&'static str, BTreeSet<String>>,
    generated: bool,
    own: bool,
    reasons: BTreeSet<&'static str>,
}

pub(crate) fn warnings_as_errors(stderr: &str, actions: &[FailedAction]) -> Option<Hint> {
    let place = Regex::new(PLACE).ok()?;
    let mut answer = Answer::default();
    for failure in failures(stderr, actions)? {
        if let Some(row) = row_of(&failure).filter(|row| stopped_by_warning(row, &failure.output)) {
            answer.add(row, &failure, &place);
        }
    }
    answer.hint()
}

fn failures(stderr: &str, actions: &[FailedAction]) -> Option<Vec<Failure>> {
    let header = Regex::new(HEADER).ok()?;
    let printed = strip_ansi(stderr);
    let mut kinds = BTreeMap::new();
    let mut found = Vec::<Failure>::new();
    let mut reading = false;
    for line in printed.lines() {
        if let Some(captures) = line
            .starts_with("ERROR: ")
            .then(|| header.captures(line))
            .flatten()
        {
            let part = |at| captures.get(at).map(|text| text.as_str().to_owned());
            let label = part(3).unwrap_or_default();
            let kind = part(2);
            found.push(Failure {
                external: is_external(&label),
                kind: kind.clone(),
                mnemonic: part(1)?,
                output: String::new(),
            });
            let _previous = kind.and_then(|name| kinds.insert(label, name));
            reading = true;
        } else if ["ERROR: ", "INFO: ", "WARNING: "]
            .iter()
            .any(|start| line.starts_with(start))
        {
            reading = false;
        } else if let Some(failure) = found.last_mut().filter(|_| reading) {
            failure.output.push_str(line);
            failure.output.push('\n');
        }
    }
    found.extend(actions.iter().map(|action| Failure {
        external: is_external(&action.label),
        kind: kinds.get(&action.label).cloned(),
        mnemonic: action.mnemonic.clone(),
        output: strip_ansi(&action.output).into_owned(),
    }));
    Some(found)
}

fn is_external(label: &str) -> bool {
    label
        .split_once("//")
        .is_some_and(|(repo, _)| !repo.trim_start_matches('@').is_empty())
}

fn row_of(failure: &Failure) -> Option<&'static WarningRow> {
    warning_rows()
        .iter()
        .filter(|row| {
            row.actions.contains(&failure.mnemonic)
                && failure
                    .kind
                    .as_ref()
                    .map_or(row.rules.is_empty(), |kind| kind.starts_with(&row.rules))
        })
        .max_by_key(|row| row.rules.len())
}

fn stopped_by_warning(row: &WarningRow, output: &str) -> bool {
    row.signs
        .iter()
        .filter_map(|sign| Regex::new(sign).ok())
        .any(|sign| sign.is_match(output))
}

fn flags_of(row: &WarningRow, output: &str) -> Vec<(usize, String)> {
    let mut found = Vec::new();
    for (pattern, template) in &row.flags {
        let Ok(regex) = Regex::new(pattern) else {
            continue;
        };
        for captures in regex.captures_iter(output) {
            let mut flag = String::new();
            captures.expand(template, &mut flag);
            found.push((captures.get_match().end(), flag));
        }
    }
    found
}

fn in_generated_file(output: &str, end: usize, place: &Regex) -> bool {
    output
        .get(..end)
        .and_then(|before| {
            before
                .lines()
                .rev()
                .find_map(|line| place.captures(line)?.get(1))
        })
        .is_some_and(|path| path.as_str().replace('\\', "/").contains("bazel-out/"))
}

impl Answer {
    fn add(&mut self, row: &'static WarningRow, failure: &Failure, place: &Regex) {
        if failure.external {
            self.external = true;
            return;
        }
        let flags = flags_of(row, &failure.output);
        if flags.is_empty() {
            self.own = true;
            self.advice.extend(row.advice.as_deref());
        }
        for (end, flag) in flags {
            if in_generated_file(&failure.output, end, place) {
                self.generated = true;
            } else {
                self.own = true;
                let _new = self.flags.entry(&row.attribute).or_default().insert(flag);
                self.reasons
                    .extend(row.reason.then_some(row.attribute.as_str()));
            }
        }
    }

    fn hint(self) -> Option<Hint> {
        let mut steps = Vec::new();
        if self.own {
            steps.push("fix the compiler warnings above".to_owned());
        }
        if !self.flags.is_empty() {
            let settings = self
                .flags
                .iter()
                .map(|(attribute, flags)| {
                    setting(attribute, flags, self.reasons.contains(attribute))
                })
                .collect::<Vec<_>>();
            steps.push(format!(
                "or turn them off in the BUILD file of their target with {}",
                settings.join(" and ")
            ));
        }
        steps.extend(self.advice.into_iter().map(str::to_owned));
        if self.external {
            steps.push("update or patch the external dependency that has warnings".to_owned());
        }
        if self.generated {
            steps.push("fix what generates the file that has warnings".to_owned());
        }
        (!steps.is_empty()).then(|| Hint {
            code: ErrorCode::WarningsAsErrors,
            next: format!("next: {}; then run the command again.", steps.join("; ")),
        })
    }
}

fn setting(attribute: &str, flags: &BTreeSet<String>, reason: bool) -> String {
    let shown = flags
        .iter()
        .take(SHOWN_FLAGS)
        .map(|flag| format!("\"{flag}\""))
        .collect::<Vec<_>>()
        .join(", ");
    let more = match flags.len().saturating_sub(SHOWN_FLAGS) {
        0 => String::new(),
        left => format!(" and {left} more"),
    };
    let comment = if reason {
        " (give the reason in a comment on the line above)"
    } else {
        ""
    };
    format!("`{attribute} = [{shown}]`{more}{comment}")
}

#[cfg(test)]
#[path = "warning_hint_tests.rs"]
mod tests;
