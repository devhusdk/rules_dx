use alloc::collections::BTreeSet;

use crate::{Error, checked};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Gem<'text> {
    pub name: &'text str,
    pub section: &'text str,
    pub version: &'text str,
}

#[derive(Debug, Default, Eq, PartialEq)]
pub struct GemfileLock<'text> {
    pub bundler: Option<&'text str>,
    pub gems: Vec<Gem<'text>>,
}

#[inline]
pub fn parse(input: &str) -> Result<GemfileLock<'_>, Error> {
    let mut lock = GemfileLock::default();
    let mut seen = BTreeSet::new();
    let (mut section, mut in_specs, mut in_gem, mut has_source) = ("", false, false, false);
    for (index, line) in checked(input)?.lines().enumerate() {
        let number = index.saturating_add(1);
        let body = line.trim();
        if body.is_empty() {
            continue;
        }
        let indent = line.len().saturating_sub(line.trim_start().len());
        let is_read = match (indent, section) {
            (0, _) => {
                (section, in_specs, in_gem) = (body, false, false);
                let is_source = matches!(body, "GEM" | "GIT" | "PATH" | "PLUGIN SOURCE");
                has_source |= is_source;
                is_source
                    || matches!(
                        body,
                        "BUNDLED WITH"
                            | "CHECKSUMS"
                            | "DEPENDENCIES"
                            | "PLATFORMS"
                            | "RUBY VERSION"
                    )
            }
            (_, "") => false,
            (2, "PLATFORMS") => is_word(body),
            (2, "DEPENDENCIES") => is_dependency(body.strip_suffix('!').unwrap_or(body)),
            (2, "CHECKSUMS") => body.split(" sha").next().and_then(pinned).is_some(),
            (2 | 3, "RUBY VERSION") => true,
            (2 | 3, "BUNDLED WITH") => is_version(body) && lock.bundler.replace(body).is_none(),
            (2, _) if !in_specs => {
                in_specs = body == "specs:";
                in_specs || body.split_once(": ").is_some_and(|(key, _)| is_word(key))
            }
            (4, _) if in_specs => {
                let Some((name, version)) = pinned(body) else {
                    return Err(Error::unreadable("line", body, number));
                };
                if !seen.insert((name, version)) {
                    return Err(Error::at(number, &format!("a second entry for {body}")));
                }
                in_gem = true;
                lock.gems.push(Gem {
                    name,
                    section,
                    version,
                });
                true
            }
            (6, _) => in_gem && is_dependency(body),
            _ => false,
        };
        if !is_read {
            return Err(Error::unreadable("line", body, number));
        }
    }
    if has_source {
        Ok(lock)
    } else {
        Err(Error::new("no GEM, GIT or PATH section"))
    }
}

fn is_word(text: &str) -> bool {
    !text.is_empty() && !text.contains(|ch: char| ch.is_whitespace() || "():".contains(ch))
}

fn is_version(text: &str) -> bool {
    is_word(text) && text.starts_with(|ch: char| ch.is_ascii_digit()) && !text.ends_with('-')
}

fn split(body: &str) -> Option<(&str, &str)> {
    let (name, version) = body.strip_suffix(')')?.split_once(" (")?;
    is_word(name).then_some((name, version))
}

fn pinned(body: &str) -> Option<(&str, &str)> {
    split(body).filter(|(_, version)| is_version(version))
}

fn is_dependency(body: &str) -> bool {
    is_word(body)
        || split(body).is_some_and(|(_, wanted)| {
            wanted.split(", ").all(|clause| {
                clause
                    .split_once(' ')
                    .is_some_and(|(sign, version)| is_word(sign) && is_version(version))
            })
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{env, fs};

    const LOCK: &str = "\
GIT
  remote: https://example.com/g.git
  revision: 0123abc
  specs:
    git.lib (1.0.0)

PATH
  remote: .
  specs:
    own (0.1)

PLUGIN SOURCE
  remote: https://example.com/p
  type: custom
  specs:
    plugged (3)

GEM
  remote: https://rubygems.org/
  specs:
    nokogiri (1.16.0)
      racc (>= 1.4, < 2.0)
      stringio
    nokogiri (1.16.0-x86_64-linux)
    racc (1.8.1.pre.1)

PLATFORMS
  x86_64-linux

DEPENDENCIES
  nokogiri (~> 1.16)
  own!

CHECKSUMS
  own (0.1)
  racc (1.8.1.pre.1) sha256=ab12

RUBY VERSION
   ruby 3.3.0p0

BUNDLED WITH
   2.5.0
";

    #[test]
    fn a_lock_lists_its_gems_and_its_bundler() {
        let gem = |section, name, version| Gem {
            name,
            section,
            version,
        };
        for text in [
            LOCK.to_owned(),
            LOCK.replace('\n', "\r\n"),
            format!("\u{feff}{LOCK}"),
            LOCK.replace("   ruby 3", "  ruby 3")
                .replace("   2.5", "  2.5"),
        ] {
            let lock = parse(&text).expect("lock");
            assert_eq!(lock.bundler, Some("2.5.0"), "{text}");
            assert_eq!(
                lock.gems,
                [
                    gem("GIT", "git.lib", "1.0.0"),
                    gem("PATH", "own", "0.1"),
                    gem("PLUGIN SOURCE", "plugged", "3"),
                    gem("GEM", "nokogiri", "1.16.0"),
                    gem("GEM", "nokogiri", "1.16.0-x86_64-linux"),
                    gem("GEM", "racc", "1.8.1.pre.1"),
                ],
                "{text}"
            );
        }
    }

    #[test]
    fn a_lock_that_cannot_be_read_exactly_is_refused_with_its_line() {
        for (from, to, line) in [
            ("GIT\n", "", 1),
            ("GEM\n", "GEMS\n", 18),
            ("CHECKSUMS", "CHECKSUM", 34),
            ("GEM\n", "GEM\n  source\n", 19),
            ("    nokogiri (1.16.0)", "    nokogiri", 21),
            ("nokogiri (1.16.0)", "nokogiri ()", 21),
            ("nokogiri (1.16.0)", "nokogiri (latest)", 21),
            ("nokogiri (1.16.0)", "nokogiri (1.16.0-)", 21),
            ("nokogiri (1.16.0)", "nokogiri (1.16.0) (1.17.0)", 21),
            ("nokogiri (1.16.0)", "nokogiri (1.16.0) extra", 21),
            ("nokogiri (1.16.0)", "noko giri (1.16.0)", 21),
            ("nokogiri (1.16.0)", "(1.16.0)", 21),
            ("    nokogiri (1.16.0)", "  nokogiri (1.16.0)", 21),
            ("    nokogiri (1.16.0)", "   nokogiri (1.16.0)", 21),
            ("    nokogiri (1.16.0)", "\tnokogiri (1.16.0)", 21),
            ("    nokogiri (1.16.0)", "      nokogiri (= 1.16.0)", 21),
            ("(1.16.0-x86_64-linux)", "(1.16.0)", 24),
            ("rubygems.org/\n  specs:\n", "rubygems.org/\n", 20),
            ("racc (>= 1.4, < 2.0)", "racc (1.4)", 22),
            ("racc (>= 1.4, < 2.0)", "racc (>= 1.4", 22),
            ("      stringio", "        stringio", 23),
            ("  x86_64-linux\n", "  x86_64 linux\n", 28),
            ("  own!", "  own !", 32),
            ("  own!", "    own (0.1)", 32),
            ("  own (0.1)\n  racc", "  own\n  racc", 35),
            ("   2.5.0", "   latest", 42),
            ("   2.5.0", "   2.5.0\n   2.6.0", 43),
            ("PLATFORMS", "<<<<<<< HEAD", 27),
            ("PLATFORMS", "=======", 27),
        ] {
            assert!(LOCK.contains(from), "{from}");
            let broken = LOCK.replacen(from, to, 1);
            for text in [broken.replace('\n', "\r\n"), broken] {
                let error = parse(&text).expect_err(&text).to_string();
                assert!(error.contains(&format!("on line {line}")), "{text}{error}");
            }
        }
    }

    #[test]
    fn a_lock_without_a_source_is_refused() {
        for text in ["", "PLATFORMS\n  ruby\n"] {
            let error = parse(text).expect_err(text).to_string();
            assert_eq!(error, "no GEM, GIT or PATH section");
        }
    }

    #[test]
    fn a_lock_that_bundler_wrote_is_read() {
        let path = env::var_os("GEMFILE_LOCK").expect("GEMFILE_LOCK");
        let text = fs::read_to_string(path).expect("lock");
        let lock = parse(&text).expect("lock");
        assert!(lock.gems.iter().any(|gem| gem.name == "rubocop-ast"));
    }
}
