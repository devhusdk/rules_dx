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
    pub(crate) place: Place,
    pub(crate) separator: String,
    pub(crate) tool: String,
    accepts_errors: bool,
    close: String,
    gap: String,
    item: Option<String>,
    list: String,
    marker: String,
    never: Vec<String>,
    template: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TemplateError(String);

impl fmt::Display for TemplateError {
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "the ignore template `{}` must be a marker, {{rules}}, a space and {{reason}} at the end, or a marker and {{rule}} ({{reason}})",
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
        let item = template.find("{rule}").and_then(|at| template.get(at..));
        let (open, middle) = if let Some(item) = item {
            let open = template.strip_suffix(item).ok_or_else(refused)?;
            if item != "{rule} ({reason})" {
                return Err(refused());
            }
            (open, " ")
        } else {
            let (open, rest) = template.split_once("{rules}").ok_or_else(refused)?;
            (open, rest.strip_suffix("{reason}").ok_or_else(refused)?)
        };
        let marker = open.trim_end_matches(|ch: char| !ch.is_alphanumeric());
        let list = open.strip_prefix(marker).unwrap_or_default().trim();
        let before_gap = middle.trim_end();
        let gap = middle.strip_prefix(before_gap).unwrap_or_default();
        if marker.is_empty() || gap.is_empty() {
            return Err(refused());
        }
        Ok(Self {
            accepts_errors: true,
            item: item.map(str::to_owned),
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

    #[inline]
    #[must_use]
    pub fn without_errors(self) -> Self {
        Self {
            accepts_errors: false,
            ..self
        }
    }

    pub(crate) const fn repeats(&self) -> bool {
        self.item.is_some()
    }

    pub(crate) fn refuses(&self, rule: &str, is_error: bool) -> bool {
        (is_error && !self.accepts_errors) || self.never.iter().any(|never| never == rule)
    }

    fn lists_one_word(&self) -> bool {
        !self.separator.contains(' ')
    }

    #[inline]
    #[must_use]
    pub fn tool(&self) -> &str {
        &self.tool
    }

    pub(crate) fn list(&self, rules: &[&str], reason: &str) -> String {
        let Some(item) = &self.item else {
            return rules.join(&self.separator);
        };
        let items = rules.iter().map(|rule| {
            item.replacen("{rule}", rule, 1)
                .replacen("{reason}", reason, 1)
        });
        items.collect::<Vec<_>>().join(&self.separator)
    }

    pub(crate) fn write(&self, rules: &str, reason: &str) -> String {
        if let Some(open) = self
            .item
            .as_ref()
            .and_then(|item| self.template.strip_suffix(item.as_str()))
        {
            return format!("{open}{rules}");
        }
        self.template
            .replacen("{rules}", rules, 1)
            .replacen("{reason}", reason, 1)
    }

    pub(crate) fn gap(&self) -> &str {
        &self.gap
    }

    pub(crate) fn takes_rule(&self, rule: &str) -> bool {
        if self.repeats() {
            return identifier_length(rule) == rule.len() && !rule.is_empty();
        }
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
        let after = comment.get(marked..)?;
        if self.repeats() && !after.starts_with(char::is_whitespace) {
            return None;
        }
        let list = after.trim_start().strip_prefix(self.list.as_str())?;
        let start = comment.len().saturating_sub(list.len());
        let existing = if self.repeats() {
            read_items(list)?
        } else if self.close.is_empty() && self.lists_one_word() {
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

fn read_items(list: &str) -> Option<Existing<'_>> {
    let mut rules = Vec::new();
    let mut rest = list.trim_start();
    loop {
        let (rule, after) = rest.split_at_checked(identifier_length(rest))?;
        if rule.is_empty() {
            return None;
        }
        rules.push(rule);
        rest = after.trim_start();
        if rest.starts_with('(') {
            rest = after_parentheses(rest)?.trim_start();
        }
        if rest.is_empty() {
            let end = list.trim_end().len();
            return Some(Existing {
                after: end,
                rules,
                rules_end: end,
            });
        }
        rest = rest.strip_prefix(',')?.trim_start();
    }
}

fn after_parentheses(text: &str) -> Option<&str> {
    let mut open = 0_usize;
    for (at, ch) in text.char_indices() {
        match ch {
            '(' => open = open.saturating_add(1),
            ')' => open = open.checked_sub(1)?,
            _ => {}
        }
        if open == 0 {
            return text.get(at..)?.strip_prefix(ch);
        }
    }
    None
}

fn identifier_length(text: &str) -> usize {
    let rest = text.trim_start_matches(|ch: char| ch.is_ascii_alphanumeric() || "._-".contains(ch));
    text.len().saturating_sub(rest.len())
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
        "a reason starts with a word without digits, contains only letters, digits, spaces and {REASON_MARKS}, does not end with a space, closes the parentheses it opens, and names no ignore marker"
    )
}

#[inline]
#[must_use]
pub fn refusing_form<'forms>(reason: &str, forms: &'forms [Form]) -> Option<&'forms Form> {
    let sentence = is_sentence(reason);
    forms.iter().find(|form| {
        !sentence
            || form.find(reason).is_some()
            || (form.repeats() && after_parentheses(&format!("({reason})")) != Some(""))
    })
}
