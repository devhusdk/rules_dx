use alloc::collections::BTreeSet;

use dx_error::DxError;
use regex::Regex;
use spdx::detection::{LicenseType, Store, TextData};

const CONFIDENT_SCORE: f32 = 0.97;
const DECLARED_PREFIX: &str = "licenses/spdx:";
const TERMS_END: &str = "END OF TERMS AND CONDITIONS";
const VERSION_CHOICES: [&str; 2] = ["-only", "-or-later"];
const NAME_SLOTS: [(&str, &str); 3] = [
    (
        r"(?s)(Neither\s+(?:the\s+)?names?(?:\s+of)?\s+).{1,120}?(\s+nor\s+)",
        "the copyright holder",
    ),
    (
        r#"(?s)(IS\s+PROVIDED\s+BY\s+).{1,120}?(\s+["'`]+AS\s+IS)"#,
        "THE COPYRIGHT HOLDERS AND CONTRIBUTORS",
    ),
    (
        r"(?s)(IN\s+NO\s+EVENT\s+SHALL\s+).{1,120}?(\s+BE\s+LIABLE\s+FOR\s+ANY\s+DIRECT)",
        "THE COPYRIGHT HOLDER OR CONTRIBUTORS",
    ),
];

#[derive(Debug, PartialEq, Eq)]
enum Verdict {
    Exact(String),
    AnyVersionOf(String),
    Unmatched,
}

pub struct LicenseDetector {
    slots: Vec<(Regex, String)>,
    store: Store,
}

impl core::fmt::Debug for LicenseDetector {
    #[inline]
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("LicenseDetector").finish_non_exhaustive()
    }
}

impl LicenseDetector {
    #[inline]
    pub fn new() -> Result<Self, DxError> {
        let mut store = Store::new();
        for listed in spdx::identifiers::LICENSES {
            let Some(id) = spdx::license_id(listed.name).filter(|id| !id.is_deprecated()) else {
                continue;
            };
            let text = id.text();
            store.add_license(listed.name.to_owned(), TextData::new(text));
            if let Some((terms, _appendix)) = text.split_once(TERMS_END) {
                store
                    .add_variant(listed.name, LicenseType::Alternate, TextData::new(terms))
                    .map_err(|error| DxError::infra(error.to_string()))?;
            }
        }
        let slots = NAME_SLOTS
            .iter()
            .map(|(pattern, standard)| {
                Regex::new(pattern)
                    .map(|regex| (regex, format!("${{1}}{standard}${{2}}")))
                    .map_err(|error| DxError::infra(error.to_string()))
            })
            .collect::<Result<_, _>>()?;
        Ok(Self { slots, store })
    }

    #[must_use]
    #[inline]
    pub fn conclude(&self, declared: &BTreeSet<String>, files: &[String]) -> Option<String> {
        let verdicts: Vec<Verdict> = files.iter().map(|text| self.judge(text)).collect();
        let ids: BTreeSet<Option<&str>> = declared.iter().map(|label| declared_id(label)).collect();
        let mut kinds = ids.into_iter();
        match (kinds.next(), kinds.next()) {
            (_, Some(_)) => None,
            (Some(Some(id)), None) => verdicts
                .iter()
                .all(|verdict| match verdict {
                    Verdict::Exact(found) => found == id,
                    Verdict::AnyVersionOf(stem) => id.starts_with(stem.as_str()),
                    Verdict::Unmatched => true,
                })
                .then(|| id.to_owned()),
            (Some(None) | None, None) => agreed(&verdicts),
        }
    }

    fn judge(&self, text: &str) -> Verdict {
        let found = self.store.analyze(&TextData::new(&self.standardized(text)));
        if found.score < CONFIDENT_SCORE {
            return Verdict::Unmatched;
        }
        VERSION_CHOICES
            .iter()
            .find_map(|choice| found.name.strip_suffix(choice))
            .map_or_else(
                || Verdict::Exact(found.name.to_owned()),
                |stem| Verdict::AnyVersionOf(stem.to_owned()),
            )
    }

    fn standardized(&self, text: &str) -> String {
        let unix = text.replace("\r\n", "\n");
        let mut paragraphs: Vec<&str> = unix.trim_end().split("\n\n").collect();
        if paragraphs
            .last()
            .is_some_and(|last| last.contains('@') && last.lines().count() <= 3)
        {
            let _address = paragraphs.pop();
        }
        let kept: Vec<String> = paragraphs
            .join("\n\n")
            .lines()
            .filter(|line| !line.trim().eq_ignore_ascii_case("copyright notice:"))
            .map(str::to_owned)
            .collect();
        self.slots
            .iter()
            .fold(kept.join("\n"), |standard, (slot, filled)| {
                slot.replace_all(&standard, filled.as_str()).into_owned()
            })
    }
}

fn declared_id(label: &str) -> Option<&str> {
    let (_, id) = label.split_once(DECLARED_PREFIX)?;
    spdx::license_id(id).map(|_| id)
}

fn agreed(verdicts: &[Verdict]) -> Option<String> {
    let (first, rest) = verdicts.split_first()?;
    match first {
        Verdict::Exact(id) if rest.iter().all(|other| other == first) => Some(id.clone()),
        Verdict::Exact(_) | Verdict::AnyVersionOf(_) | Verdict::Unmatched => None,
    }
}

#[cfg(test)]
#[path = "license_detect_tests.rs"]
mod license_detect_tests;
