use crate::bazel_hint::Hint;
use alloc::collections::{BTreeMap, BTreeSet};
use dx_bep::FailedAction;
use dx_error::code::ErrorCode;
use dx_families::{AllowValue, AllowWarnings, WarningRow, warning_rows};
use dx_process_core::bazel_prints::event_text;
use dx_tool_sys::text::strip_ansi;
use regex::Regex;

const HEADER: &str = r"error executing (\S+) command(?: \(from (\S+) rule target ([^\s\])]+))?";
const INCLUDE: &str = "In file included from ";
const PLACE: &str = r"^(?:In file included from |\s+from )?((?:[A-Za-z]:)?[^\s:(]+\.\w+)[:(]";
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
    allow: BTreeSet<String>,
    external: bool,
    flags: BTreeMap<&'static str, BTreeSet<String>>,
    own: bool,
    partly: bool,
}

pub(crate) fn warnings_as_errors(stderr: &str, actions: &[FailedAction]) -> Option<Hint> {
    let place = Regex::new(PLACE).ok()?;
    let mut answer = Answer::default();
    for failure in failures(stderr, actions)? {
        for row in rows_of(&failure) {
            if stopped_by_warning(row, &failure.output) {
                answer.add(row, &failure, &place);
            }
        }
    }
    answer.hint()
}

fn failures(stderr: &str, actions: &[FailedAction]) -> Option<Vec<Failure>> {
    let header = Regex::new(HEADER).ok()?;
    let mut kinds = BTreeMap::new();
    let mut found = Vec::<Failure>::new();
    let mut reading = false;
    for line in stderr.lines().map(event_text) {
        if let Some(captures) = line
            .starts_with("ERROR: ")
            .then(|| header.captures(&line))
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
            failure.output.push_str(&line);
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

fn rows_of(failure: &Failure) -> Vec<&'static WarningRow> {
    let rows = warning_rows()
        .iter()
        .filter(|row| row.covers(&failure.mnemonic));
    let Some(kind) = failure.kind.as_ref() else {
        return rows.collect();
    };
    rows.filter(|row| kind.starts_with(&row.rules))
        .max_by_key(|row| row.rules.len())
        .into_iter()
        .collect()
}

fn stopped_by_warning(row: &WarningRow, output: &str) -> bool {
    any_match(&row.signs, output) && !any_match(&row.errors, output)
}

fn any_match(patterns: &[String], text: &str) -> bool {
    patterns
        .iter()
        .filter_map(|pattern| Regex::new(pattern).ok())
        .any(|regex| regex.is_match(text))
}

fn warnings_in(row: &WarningRow, output: &str) -> usize {
    row.warning
        .as_ref()
        .and_then(|pattern| Regex::new(pattern).ok())
        .map_or(0, |regex| regex.find_iter(output).count())
}

fn flags_of(row: &WarningRow, output: &str) -> Vec<String> {
    let mut found = Vec::new();
    for (pattern, template) in &row.flags {
        let Ok(regex) = Regex::new(pattern) else {
            continue;
        };
        for captures in regex.captures_iter(output) {
            let mut flag = String::new();
            captures.expand(template, &mut flag);
            found.push(flag);
        }
    }
    found
}

fn compiled_file<'text>(output: &'text str, place: &Regex) -> Option<&'text str> {
    let mut named = output
        .lines()
        .filter_map(|line| Some((line, place.captures(line)?.get(1)?.as_str())));
    let (first, file) = named.next()?;
    let outer = named
        .take_while(|(line, _)| first.starts_with(INCLUDE) && line.starts_with(char::is_whitespace))
        .last();
    Some(outer.map_or(file, |(_, includer)| includer))
}

fn attribute_of(row: &'static WarningRow, output: &str, place: &Regex) -> &'static str {
    compiled_file(output, place)
        .and_then(|path| {
            row.attributes
                .iter()
                .find(|(source, _)| Regex::new(source).is_ok_and(|regex| regex.is_match(path)))
        })
        .map_or(&row.attribute, |(_, attribute)| attribute)
}

impl Answer {
    fn add(&mut self, row: &'static WarningRow, failure: &Failure, place: &Regex) {
        if failure.external {
            self.external = true;
            return;
        }
        self.own = true;
        let flags = flags_of(row, &failure.output);
        if flags.is_empty() || flags.len() < warnings_in(row, &failure.output) {
            self.partly = true;
            self.advice.extend(row.advice.as_deref());
            self.allow.extend(row.allow.as_ref().map(allow_all));
        }
        if !flags.is_empty() {
            self.flags
                .entry(attribute_of(row, &failure.output, place))
                .or_default()
                .extend(flags);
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
                .map(|(attribute, flags)| setting(attribute, flags))
                .collect::<Vec<_>>();
            let which = if self.partly { "some of them" } else { "them" };
            steps.push(format!(
                "or turn {which} off in the BUILD file of their target with {}",
                settings.join(" and ")
            ));
        }
        steps.extend(self.advice.into_iter().map(str::to_owned));
        steps.extend(self.allow);
        if self.external {
            steps.push("update or patch the external dependency that has warnings".to_owned());
        }
        (!steps.is_empty()).then(|| {
            Hint::new(
                ErrorCode::WarningsAsErrors,
                None,
                format!("next: {}; then run the command again.", steps.join("; ")),
            )
        })
    }
}

fn allow_all(allow: &AllowWarnings) -> String {
    let setting = value_of(&allow.attribute, &allow.value);
    let others = allow
        .rule_attributes
        .iter()
        .map(|(other, rules)| {
            format!(
                ", or {} on a {}",
                value_of(other, &allow.value),
                rules.join(" or ")
            )
        })
        .collect::<Vec<_>>()
        .concat();
    let end = if others.is_empty() { "" } else { "," };
    format!(
        "until you can fix the code, set {setting} on the target{others}{end} to let all its warnings pass"
    )
}

fn value_of(attribute: &str, value: &AllowValue) -> String {
    match value {
        AllowValue::Flags(flags) => format!("`{attribute} = [{}]`", quoted(flags)),
        AllowValue::Switch(_) => format!("`{attribute} = False`"),
        AllowValue::Target { attributes, rule } => {
            let inside = attributes
                .iter()
                .map(|(name, text)| format!("`{name} = \"{text}\"`"))
                .collect::<Vec<_>>();
            format!(
                "`{attribute}` to a `{rule}` target with {}",
                inside.join(" and ")
            )
        }
    }
}

fn quoted<'text>(texts: impl IntoIterator<Item = &'text String>) -> String {
    let quoted = texts.into_iter().map(|text| format!("\"{text}\""));
    quoted.collect::<Vec<_>>().join(", ")
}

fn setting(attribute: &str, flags: &BTreeSet<String>) -> String {
    let shown = quoted(flags.iter().take(SHOWN_FLAGS));
    let more = match flags.len().saturating_sub(SHOWN_FLAGS) {
        0 => String::new(),
        left => format!(" and {left} more"),
    };
    format!("`{attribute} = [{shown}]`{more}")
}

#[cfg(test)]
#[path = "warning_hint_tests.rs"]
mod tests;
