use crate::{Error, checked};

const FORMAT: &str = "# carton snapshot format: version 1.0";

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Distribution {
    pub name: String,
    pub pathname: String,
    pub provides: Vec<Module>,
    pub release: String,
    pub requirements: Vec<Module>,
    pub version: Option<String>,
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
    let mut listed = false;
    let mut section = "";
    for line in lines {
        let body = line.trim();
        if body.is_empty() || line.starts_with('#') {
            continue;
        }
        let unexpected = || Error::new(format!("cannot read {body:?}"));
        let indent = line.len().saturating_sub(line.trim_start().len());
        if indent == 0 && body == "DISTRIBUTIONS" {
            listed = true;
            continue;
        }
        if indent == 2 && listed {
            section = "";
            found.push(distribution(body));
            continue;
        }
        let current = found.last_mut().ok_or_else(unexpected)?;
        match (indent, section) {
            (4, _) => {
                let (key, value) = body.split_once(':').ok_or_else(unexpected)?;
                match key {
                    "pathname" => value.trim().clone_into(&mut current.pathname),
                    "provides" | "requirements" => {}
                    _ => return Err(unexpected()),
                }
                section = key;
            }
            (6, "provides") => current.provides.push(module(body)),
            (6, "requirements") => current.requirements.push(module(body)),
            _ => return Err(unexpected()),
        }
    }
    if !listed {
        return Err(Error::new("has no DISTRIBUTIONS"));
    }
    for item in &mut found {
        if item.pathname.is_empty() {
            return Err(Error::new(format!("{} has no pathname", item.release)));
        }
        if item.version.is_none() {
            item.version = main_module_version(item);
        }
    }
    Ok(found)
}

fn distribution(release: &str) -> Distribution {
    let split = |at: usize| Some((release.get(..at)?, release.get(at.saturating_add(1)..)?));
    let versioned = |&(name, version): &(&str, &str)| {
        !name.is_empty()
            && version
                .trim_start_matches(['V', 'v'])
                .starts_with(|ch: char| ch.is_ascii_digit())
    };
    let dash = release
        .rmatch_indices('-')
        .filter_map(|(at, _)| split(at))
        .find(versioned);
    let dot = release
        .match_indices('.')
        .filter_map(|(at, _)| split(at))
        .filter(|item| item.0.ends_with(|ch: char| ch.is_ascii_alphabetic()))
        .find(versioned);
    let (name, version) = dash
        .or(dot)
        .map_or((release, None), |(name, version)| (name, Some(version)));
    Distribution {
        name: name.to_owned(),
        release: release.to_owned(),
        version: version.map(str::to_owned),
        ..Distribution::default()
    }
}

fn main_module_version(item: &Distribution) -> Option<String> {
    let main = item.name.replace('-', "::");
    item.provides
        .iter()
        .find(|module| module.name == main)
        .map(|module| module.version.clone())
        .filter(|version| version != "undef" && !version.is_empty())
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
                        version: Some("2.06".to_owned()),
                    },
                    Distribution {
                        name: "Try-Tiny".to_owned(),
                        pathname: "E/Try-Tiny-v0.31-TRIAL.tar.gz".to_owned(),
                        release: "Try-Tiny-v0.31-TRIAL".to_owned(),
                        version: Some("v0.31-TRIAL".to_owned()),
                        ..Distribution::default()
                    },
                ])
            );
        }
    }

    #[test]
    fn a_snapshot_without_distributions_is_empty() {
        assert_eq!(
            distributions(&format!("{FORMAT}\nDISTRIBUTIONS\n")),
            Ok(Vec::new())
        );
    }

    #[test]
    fn the_version_comes_from_the_release_or_its_main_module() {
        for (release, provides, name, version) in [
            ("BitTorrent-V0.1", "", "BitTorrent", Some("V0.1")),
            ("Statistics-SPC.v0.1", "", "Statistics-SPC", Some("v0.1")),
            (
                "Unicode-Transliterate.0.3",
                "Unicode::Transliterate 0.2",
                "Unicode-Transliterate",
                Some("0.3"),
            ),
            (
                "Business-BR-CNJ-Format",
                "Business::BR::CNJ::Format 0.02",
                "Business-BR-CNJ-Format",
                Some("0.02"),
            ),
            ("A-B", "A::B undef", "A-B", None),
            ("A-B", "A::C 1", "A-B", None),
            ("Acme-\u{dc}ber", "", "Acme-\u{dc}ber", None),
            ("-1.0", "", "-1.0", None),
        ] {
            let text = format!(
                "{FORMAT}\nDISTRIBUTIONS\n  {release}\n    pathname: A/A.tar.gz\n    provides:\n      {provides}\n"
            );
            let found = distributions(&text).expect(release);
            let read: Vec<_> = found
                .iter()
                .map(|item| {
                    (
                        item.release.as_str(),
                        item.name.as_str(),
                        item.version.as_deref(),
                    )
                })
                .collect();
            assert_eq!(read, [(release, name, version)], "{provides}");
        }
    }

    #[test]
    fn a_snapshot_that_cannot_be_read_says_why() {
        for (body, message) in [
            ("", "has no DISTRIBUTIONS"),
            ("MODULES\n", "cannot read \"MODULES\""),
            ("  A-1\n", "cannot read \"A-1\""),
            (
                "DISTRIBUTIONS\n    pathname: A/A-1.tar.gz\n",
                "cannot read \"pathname: A/A-1.tar.gz\"",
            ),
            ("DISTRIBUTIONS\n      A 1\n", "cannot read \"A 1\""),
            ("DISTRIBUTIONS\n  A-1\n   B-1\n", "cannot read \"B-1\""),
            (
                "DISTRIBUTIONS\n  A-1\n    provided:\n",
                "cannot read \"provided:\"",
            ),
            (
                "DISTRIBUTIONS\n  A-1\n    pathname: A/A-1.tar.gz\n      A 1\n",
                "cannot read \"A 1\"",
            ),
            ("DISTRIBUTIONS\n  A-1\n", "A-1 has no pathname"),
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
