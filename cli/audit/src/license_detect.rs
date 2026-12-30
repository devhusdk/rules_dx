use alloc::collections::BTreeSet;

use dx_error::DxError;
use regex::Regex;
use spdx::detection::{LicenseType, Store, TextData};

const CONFIDENT_SCORE: f32 = 0.97;
const DECLARED_PREFIX: &str = "licenses/spdx:";
const TERMS_END: &str = "END OF TERMS AND CONDITIONS";
const NARROWEST_VERSION: &str = "-only";
const SPDX_LINK: &str = "https://spdx.org/licenses/";
const LINK_CHOICE: &str = r"\[[^\]]*\]\([^)\s]+\)(?:\s+OR\s+\[[^\]]*\]\([^)\s]+\))+";
const LINK_TARGET: &str = r"\]\(([^)\s]+)\)";
const IDENTIFIER_CHOICE: &str =
    r"(?m)SPDX-License-Identifier:[ \t]*(\S+(?:[ \t]+OR[ \t]+\S+)+)[ \t\r]*$";
const VERSION_CHOICES: [&str; 2] = ["-only", "-or-later"];
const NAME_SLOTS: [(&str, &str); 3] = [
    (
        r"(?s)(Neither\s+(?:the\s+)?names?)(?:\s+of)?\s+.{1,120}?(\s+nor\s+(?:the\s+)?names\s+of\s)",
        " of the copyright holder",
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

#[derive(Debug)]
pub struct LicenseFile {
    pub name: String,
    pub text: String,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Detected {
    pub candidates: BTreeSet<String>,
    pub license: Option<String>,
}

struct Judged<'input> {
    file: &'input LicenseFile,
    verdict: Verdict,
}

pub struct LicenseDetector {
    identifier_choice: Regex,
    link_choice: Regex,
    link_target: Regex,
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
        let compiled =
            |pattern: &str| Regex::new(pattern).map_err(|error| DxError::infra(error.to_string()));
        let slots = NAME_SLOTS
            .iter()
            .map(|(pattern, standard)| {
                compiled(pattern).map(|regex| (regex, format!("${{1}}{standard}${{2}}")))
            })
            .collect::<Result<_, _>>()?;
        Ok(Self {
            identifier_choice: compiled(IDENTIFIER_CHOICE)?,
            link_choice: compiled(LINK_CHOICE)?,
            link_target: compiled(LINK_TARGET)?,
            slots,
            store,
        })
    }

    #[must_use]
    #[inline]
    pub fn detect(
        &self,
        declared: &BTreeSet<String>,
        files: &[LicenseFile],
        readme: Option<&str>,
    ) -> Detected {
        let judged: Vec<Judged<'_>> = files
            .iter()
            .map(|file| Judged {
                file,
                verdict: self.judge(&file.text),
            })
            .collect();
        Detected {
            candidates: candidates(declared, &judged),
            license: self.conclude(declared, &judged, readme),
        }
    }

    fn conclude(
        &self,
        declared: &BTreeSet<String>,
        judged: &[Judged<'_>],
        readme: Option<&str>,
    ) -> Option<String> {
        let ids: BTreeSet<Option<&str>> = declared.iter().map(|label| declared_id(label)).collect();
        let stated = self.stated_choices(judged, readme);
        if let Some((first, rest)) = stated.split_first() {
            let options = first.as_ref()?;
            let agree = rest.iter().all(|other| other.as_ref() == Some(options))
                && ids.iter().flatten().all(|id| options.contains(*id))
                && judged.iter().all(|one| self.covered(one, options));
            return agree.then(|| joined(options, " OR "));
        }
        let mut kinds = ids.into_iter();
        match (kinds.next(), kinds.next()) {
            (_, Some(_)) => None,
            (Some(Some(id)), None) => judged
                .iter()
                .all(|one| match &one.verdict {
                    Verdict::Exact(found) => found == id,
                    Verdict::AnyVersionOf(stem) => id.starts_with(stem.as_str()),
                    Verdict::Unmatched => true,
                })
                .then(|| id.to_owned()),
            (Some(None) | None, None) => every_one(judged),
        }
    }

    fn stated_choices(
        &self,
        judged: &[Judged<'_>],
        readme: Option<&str>,
    ) -> Vec<Option<BTreeSet<String>>> {
        let mut stated = Vec::new();
        for text in judged.iter().map(|one| one.file.text.as_str()) {
            for chain in self.link_choice.find_iter(text) {
                stated.push(
                    self.targets(chain.as_str())
                        .map(|target| linked_id(target, judged))
                        .collect(),
                );
            }
            for line in self.identifier_choice.captures_iter(text) {
                let (_, [expression]) = line.extract();
                stated.push(
                    expression
                        .split_whitespace()
                        .filter(|word| *word != "OR")
                        .map(|id| spdx::license_id(id).map(|_| id.to_owned()))
                        .collect(),
                );
            }
        }
        for chain in readme
            .into_iter()
            .flat_map(|text| self.link_choice.find_iter(text))
        {
            let targets: Vec<&str> = self.targets(chain.as_str()).collect();
            if !targets.iter().any(|target| named(judged, target).is_some()) {
                continue;
            }
            let every_file_linked = judged
                .iter()
                .all(|one| targets.iter().any(|target| local(target) == one.file.name));
            stated.push(if every_file_linked {
                targets
                    .iter()
                    .map(|target| named(judged, target).and_then(option_of))
                    .collect()
            } else {
                None
            });
        }
        stated
    }

    fn targets<'input>(&'input self, chain: &'input str) -> impl Iterator<Item = &'input str> {
        self.link_target.captures_iter(chain).map(|link| {
            let (_, [target]) = link.extract();
            target
        })
    }

    fn covered(&self, one: &Judged<'_>, options: &BTreeSet<String>) -> bool {
        match &one.verdict {
            Verdict::Exact(found) => options.contains(found),
            Verdict::AnyVersionOf(stem) => options.iter().any(|id| id.starts_with(stem.as_str())),
            Verdict::Unmatched => {
                self.link_choice.is_match(&one.file.text)
                    || self.identifier_choice.is_match(&one.file.text)
            }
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

fn candidates(declared: &BTreeSet<String>, judged: &[Judged<'_>]) -> BTreeSet<String> {
    let mut found: BTreeSet<String> = declared
        .iter()
        .filter_map(|label| declared_id(label))
        .map(str::to_owned)
        .collect();
    for one in judged {
        match &one.verdict {
            Verdict::Exact(id) => found.extend([id.clone()]),
            Verdict::AnyVersionOf(stem) => found.extend(
                VERSION_CHOICES
                    .iter()
                    .map(|choice| format!("{stem}{choice}")),
            ),
            Verdict::Unmatched => {}
        }
    }
    found
}

fn declared_id(label: &str) -> Option<&str> {
    let (_, id) = label.split_once(DECLARED_PREFIX)?;
    spdx::license_id(id).map(|_| id)
}

fn local(target: &str) -> &str {
    target.strip_prefix("./").unwrap_or(target)
}

fn named<'judged>(judged: &'judged [Judged<'_>], target: &str) -> Option<&'judged Verdict> {
    judged
        .iter()
        .find(|one| one.file.name == local(target))
        .map(|one| &one.verdict)
}

fn option_of(verdict: &Verdict) -> Option<String> {
    match verdict {
        Verdict::Exact(id) => Some(id.clone()),
        Verdict::AnyVersionOf(stem) => Some(format!("{stem}{NARROWEST_VERSION}")),
        Verdict::Unmatched => None,
    }
}

fn linked_id(target: &str, judged: &[Judged<'_>]) -> Option<String> {
    let Some(page) = target.strip_prefix(SPDX_LINK) else {
        return named(judged, target).and_then(option_of);
    };
    let id = page.strip_suffix(".html").unwrap_or(page);
    spdx::license_id(id).map(|_| id.to_owned())
}

fn joined(ids: &BTreeSet<String>, operator: &str) -> String {
    ids.iter()
        .map(String::as_str)
        .collect::<Vec<_>>()
        .join(operator)
}

fn every_one(judged: &[Judged<'_>]) -> Option<String> {
    let ids = judged
        .iter()
        .map(|one| match &one.verdict {
            Verdict::Exact(id) => Some(id.clone()),
            Verdict::AnyVersionOf(_) | Verdict::Unmatched => None,
        })
        .collect::<Option<BTreeSet<String>>>()?;
    (!ids.is_empty()).then(|| joined(&ids, " AND "))
}

#[cfg(test)]
#[path = "license_detect_tests.rs"]
mod license_detect_tests;
