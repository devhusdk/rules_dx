use crate::LeftReason;
use core::error;
use core::fmt;
use unicode_properties::{GeneralCategoryGroup, UnicodeGeneralCategory as _};

const REASON_MARKS: &str = ".,;'()/-_!?";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Place {
    LineAbove,
    LineEnd,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Form {
    pub(crate) never: Vec<String>,
    pub(crate) place: Place,
    pub(crate) separator: String,
    pub(crate) tool: String,
    close: String,
    gap: String,
    list: String,
    marker: String,
    template: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TemplateError(String);

impl fmt::Display for TemplateError {
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "the ignore template `{}` must be a marker, {{rules}}, a space and {{reason}} at the end",
            self.0
        )
    }
}

impl error::Error for TemplateError {}

pub(crate) struct Existing<'text> {
    pub(crate) after: usize,
    pub(crate) rules: Vec<&'text str>,
    pub(crate) rules_end: usize,
}

impl Form {
    #[inline]
    pub fn new(
        tool: &str,
        template: &str,
        place: Place,
        never: &[&str],
    ) -> Result<Self, TemplateError> {
        let refused = || TemplateError(template.to_owned());
        let (open, rest) = template.split_once("{rules}").ok_or_else(refused)?;
        let middle = rest.strip_suffix("{reason}").ok_or_else(refused)?;
        let marker = open.trim_end_matches(|ch: char| !ch.is_alphanumeric());
        let list = open.strip_prefix(marker).unwrap_or_default().trim();
        let before_gap = middle.trim_end();
        let gap = middle.strip_prefix(before_gap).unwrap_or_default();
        if marker.is_empty() || gap.is_empty() {
            return Err(refused());
        }
        Ok(Self {
            never: never.iter().map(|&rule| rule.to_owned()).collect(),
            place,
            separator: ", ".to_owned(),
            tool: tool.to_owned(),
            close: before_gap.trim_start().to_owned(),
            gap: gap.to_owned(),
            list: list.to_owned(),
            marker: marker.to_owned(),
            template: template.to_owned(),
        })
    }

    #[inline]
    #[must_use]
    pub fn with_separator(self, separator: &str) -> Self {
        Self {
            separator: separator.to_owned(),
            ..self
        }
    }

    fn lists_one_word(&self) -> bool {
        !self.separator.contains(' ')
    }

    #[inline]
    #[must_use]
    pub fn tool(&self) -> &str {
        &self.tool
    }

    pub(crate) fn write(&self, rules: &str, reason: &str) -> String {
        self.template
            .replacen("{rules}", rules, 1)
            .replacen("{reason}", reason, 1)
    }

    pub(crate) fn gap(&self) -> &str {
        &self.gap
    }

    pub(crate) fn takes_rule(&self, rule: &str) -> bool {
        if self.close.is_empty() && !self.lists_one_word() {
            return code_length(rule) == Some(rule.len());
        }
        !rule.is_empty()
            && (self.close.is_empty() || !rule.contains(&self.close))
            && !rule.contains(|ch: char| ch == ',' || ch.is_whitespace() || ch.is_control())
    }

    pub(crate) fn shares_ignore(&self, other: &Self) -> bool {
        (&self.marker, &self.list, &self.close) == (&other.marker, &other.list, &other.close)
    }

    fn marker_length(&self, text: &str) -> Option<usize> {
        let mut rest = text;
        for wanted in self.marker.chars() {
            if wanted.is_whitespace() {
                rest = rest.trim_start();
            } else {
                let found = rest.chars().next()?;
                if !found.eq_ignore_ascii_case(&wanted) {
                    return None;
                }
                rest = rest.strip_prefix(found)?;
            }
        }
        let ends = !rest.starts_with(|ch: char| ch.is_alphanumeric() || ch == '_');
        ends.then_some(text.len().saturating_sub(rest.len()))
    }

    pub(crate) fn starts(&self, comment: &str) -> bool {
        self.marker_length(comment).is_some()
    }

    fn find(&self, comment: &str) -> Option<(usize, usize)> {
        comment.char_indices().find_map(|(at, _)| {
            let length = self.marker_length(comment.get(at..)?)?;
            Some((at, at.saturating_add(length)))
        })
    }

    pub(crate) fn existing<'text>(
        &self,
        comment: &'text str,
    ) -> Result<Option<Existing<'text>>, LeftReason> {
        let Some((_, marked)) = self.find(comment) else {
            return Ok(None);
        };
        self.read_rules(comment, marked)
            .map(Some)
            .ok_or(LeftReason::UnclearIgnore)
    }

    fn read_rules<'text>(&self, comment: &'text str, marked: usize) -> Option<Existing<'text>> {
        let list = comment
            .get(marked..)?
            .trim_start()
            .strip_prefix(self.list.as_str())?;
        let start = comment.len().saturating_sub(list.len());
        let existing = if self.close.is_empty() && self.lists_one_word() {
            read_word(list)?
        } else if self.close.is_empty() {
            read_codes(list)?
        } else {
            read_enclosed(list, &self.close)?
        };
        Some(Existing {
            after: start.saturating_add(existing.after),
            rules_end: start.saturating_add(existing.rules_end),
            ..existing
        })
    }
}

fn read_enclosed<'text>(list: &'text str, close: &str) -> Option<Existing<'text>> {
    let inside = list.get(..list.find(close)?)?;
    let kept = inside.trim_end_matches(|ch: char| ch == ',' || ch.is_whitespace());
    (!kept.is_empty()).then(|| Existing {
        after: inside.len().saturating_add(close.len()),
        rules: kept.split(',').map(str::trim).collect(),
        rules_end: kept.len(),
    })
}

fn read_word(list: &str) -> Option<Existing<'_>> {
    let word = list.split(char::is_whitespace).next()?;
    let kept = word.trim_end_matches(',');
    (!kept.is_empty()).then(|| Existing {
        after: word.len(),
        rules: kept.split(',').collect(),
        rules_end: kept.len(),
    })
}

fn read_codes(list: &str) -> Option<Existing<'_>> {
    let mut rules = Vec::new();
    let mut rules_end = 0;
    let mut rest = list;
    loop {
        rest = rest.trim_start_matches(|ch: char| ch == ',' || ch.is_whitespace());
        let Some(length) = code_length(rest) else {
            break;
        };
        let (code, tail) = rest.split_at_checked(length)?;
        if !tail.is_empty() && !tail.starts_with(|ch: char| ",#".contains(ch) || ch.is_whitespace())
        {
            return None;
        }
        rules.push(code);
        rules_end = list.len().saturating_sub(tail.len());
        rest = tail;
    }
    (!rules.is_empty()).then_some(Existing {
        after: rules_end,
        rules,
        rules_end,
    })
}

fn code_length(text: &str) -> Option<usize> {
    let digits = text.trim_start_matches(|ch: char| ch.is_ascii_uppercase());
    let rest = digits.trim_start_matches(|ch: char| ch.is_ascii_digit());
    (digits.len() < text.len() && rest.len() < digits.len())
        .then(|| text.len().saturating_sub(rest.len()))
}

pub(crate) fn gives_reason(after: &str) -> bool {
    let own = after.split('#').next().unwrap_or_default();
    own.contains(char::is_alphabetic)
}

fn is_combining(ch: char) -> bool {
    ch.general_category_group() == GeneralCategoryGroup::Mark
}

fn is_sentence(reason: &str) -> bool {
    let first = reason.split(' ').next().unwrap_or_default();
    first.starts_with(char::is_alphabetic)
        && !first.contains(char::is_numeric)
        && !reason.ends_with(' ')
        && reason.chars().all(|ch| {
            ch == ' ' || ch.is_alphanumeric() || REASON_MARKS.contains(ch) || is_combining(ch)
        })
}

#[inline]
#[must_use]
pub fn reason_rule() -> String {
    format!(
        "a reason starts with a word without digits, contains only letters, digits, spaces and {REASON_MARKS}, does not end with a space, and names no ignore marker"
    )
}

#[inline]
#[must_use]
pub fn refusing_form<'forms>(reason: &str, forms: &'forms [Form]) -> Option<&'forms Form> {
    let sentence = is_sentence(reason);
    forms
        .iter()
        .find(|form| !sentence || form.find(reason).is_some())
}
