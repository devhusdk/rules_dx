use crate::{Error, checked};

const FORMAT: &str = "# carton snapshot format: version 1.0";

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Distribution {
    pub name: String,
    pub pathname: String,
    pub provides: Vec<Module>,
    pub release: String,
    pub requirements: Vec<Module>,
    pub version: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Module {
    pub name: String,
    pub version: String,
}

#[inline]
pub fn distributions(text: &str) -> Result<Vec<Distribution>, Error> {
    let mut lines = checked(text)?.lines();
    if lines.next().map(str::trim) != Some(FORMAT) {
        return Err(Error::new("is not a carton snapshot of format version 1.0"));
    }
    let mut found: Vec<Distribution> = Vec::new();
    let mut section = "";
    for line in lines {
        let body = line.trim();
        if body.is_empty() || line.starts_with('#') {
            continue;
        }
        let indent = line.len().saturating_sub(line.trim_start().len());
        match indent {
            0 if body == "DISTRIBUTIONS" => {}
            0 => return Err(Error::new(format!("{body:?} is not DISTRIBUTIONS"))),
            2 => {
                section = "";
                found.push(distribution(body)?);
            }
            _ => {
                let current = found
                    .last_mut()
                    .ok_or_else(|| Error::new(format!("{body:?} is outside a distribution")))?;
                if indent == 4 {
                    let (key, value) = body.split_once(':').unwrap_or((body, ""));
                    section = key;
                    if key == "pathname" {
                        value.trim().clone_into(&mut current.pathname);
                    }
                } else if section == "provides" {
                    current.provides.push(module(body));
                } else if section == "requirements" {
                    current.requirements.push(module(body));
                }
            }
        }
    }
    if let Some(bare) = found.iter().find(|item| item.pathname.is_empty()) {
        return Err(Error::new(format!("{} has no pathname", bare.release)));
    }
    if found.is_empty() {
        return Err(Error::new("pins no distribution"));
    }
    Ok(found)
}

fn distribution(release: &str) -> Result<Distribution, Error> {
    let (name, version) = release
        .rmatch_indices('-')
        .filter_map(|(at, _)| Some((release.get(..at)?, release.get(at.saturating_add(1)..)?)))
        .find(|&(name, version)| {
            !name.is_empty()
                && version
                    .trim_start_matches('v')
                    .starts_with(|ch: char| ch.is_ascii_digit())
        })
        .ok_or_else(|| Error::new(format!("{release} has no version")))?;
    Ok(Distribution {
        name: name.to_owned(),
        release: release.to_owned(),
        version: version.to_owned(),
        ..Distribution::default()
    })
}

fn module(body: &str) -> Module {
    let (name, version) = body.split_once(' ').unwrap_or((body, ""));
    Module {
        name: name.to_owned(),
        version: version.trim().to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_distribution_is_read_with_its_modules() {
        let module = |name: &str, version: &str| Module {
            name: name.to_owned(),
            version: version.to_owned(),
        };
        let text = "\u{feff}# carton snapshot format: version 1.0\nDISTRIBUTIONS\n  Text-CSV-2.06\n    pathname: I/Text-CSV-2.06.tar.gz\n    provides:\n      Text::CSV 2.06\n      Text::CSV_PP undef\n    requirements:\n      perl 5.006\n  Try-Tiny-v0.31-TRIAL\n    pathname: E/Try-Tiny-v0.31-TRIAL.tar.gz\n";
        for source in [text.to_owned(), text.replace('\n', "\r\n")] {
            assert_eq!(
                distributions(&source),
                Ok(vec![
                    Distribution {
                        name: "Text-CSV".to_owned(),
                        pathname: "I/Text-CSV-2.06.tar.gz".to_owned(),
                        provides: vec![
                            module("Text::CSV", "2.06"),
                            module("Text::CSV_PP", "undef")
                        ],
                        release: "Text-CSV-2.06".to_owned(),
                        requirements: vec![module("perl", "5.006")],
                        version: "2.06".to_owned(),
                    },
                    Distribution {
                        name: "Try-Tiny".to_owned(),
                        pathname: "E/Try-Tiny-v0.31-TRIAL.tar.gz".to_owned(),
                        release: "Try-Tiny-v0.31-TRIAL".to_owned(),
                        version: "v0.31-TRIAL".to_owned(),
                        ..Distribution::default()
                    },
                ])
            );
        }
    }

    #[test]
    fn a_snapshot_that_cannot_be_read_says_why() {
        for (body, message) in [
            ("", "pins no distribution"),
            ("DISTRIBUTIONS\n", "pins no distribution"),
            ("MODULES\n", "\"MODULES\" is not DISTRIBUTIONS"),
            (
                "DISTRIBUTIONS\n    pathname: A/A-1.tar.gz\n",
                "\"pathname: A/A-1.tar.gz\" is outside a distribution",
            ),
            (
                "DISTRIBUTIONS\n      A 1\n",
                "\"A 1\" is outside a distribution",
            ),
            ("DISTRIBUTIONS\n  A-1\n", "A-1 has no pathname"),
            ("DISTRIBUTIONS\n  A\n", "A has no version"),
            (
                "DISTRIBUTIONS\n  Acme-\u{dc}ber\n",
                "Acme-\u{dc}ber has no version",
            ),
            ("DISTRIBUTIONS\n  -1.0\n", "-1.0 has no version"),
        ] {
            assert_eq!(
                distributions(&format!("{FORMAT}\n{body}")),
                Err(Error::new(message)),
                "{body}"
            );
        }
        for text in ["", "DISTRIBUTIONS\n  A-1\n    pathname: A/A-1.tar.gz\n"] {
            assert_eq!(
                distributions(text),
                Err(Error::new("is not a carton snapshot of format version 1.0"))
            );
        }
    }
}
