use crate::{Error, checked};
use std::collections::BTreeMap;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Gem<'text> {
    pub name: &'text str,
    pub remotes: Vec<&'text str>,
    pub revision: Option<&'text str>,
    pub section: &'text str,
    pub sha256: Option<&'text str>,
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
    let (mut section, mut is_source, mut in_specs, mut has_source) = ("", false, false, false);
    let mut remotes = Vec::new();
    let mut revision = None;
    let mut checksums = BTreeMap::new();
    for (index, line) in checked(input)?.lines().enumerate() {
        let body = line.trim();
        if body.is_empty() {
            continue;
        }
        let indent = line.len().saturating_sub(line.trim_start().len());
        let is_read = match (indent, section) {
            (0, _) => {
                (section, remotes, revision, in_specs) = (body, Vec::new(), None, false);
                is_source = matches!(body, "GEM" | "GIT" | "PATH" | "PLUGIN SOURCE");
                has_source |= is_source;
                is_source
                    || matches!(
                        body,
                        "BUNDLED WITH"
                            | "CHECKSUMS"
                            | "CONTENT ADDRESSES"
                            | "DEPENDENCIES"
                            | "OVERRIDES"
                            | "PLATFORMS"
                            | "RUBY ABIS"
                            | "RUBY VERSION"
                    )
            }
            (_, "") => false,
            (2 | 3, "BUNDLED WITH") => lock.bundler.replace(body).is_none() && is_word(body),
            (2 | 3, "CHECKSUMS") => {
                if let Some((gem, sha256)) = checksum(body) {
                    let _earlier = checksums.insert(gem, sha256);
                }
                true
            }
            (2 | 3, _) if !is_source => true,
            (2, _) if !in_specs => {
                in_specs = body == "specs:";
                if let Some(source) = body.strip_prefix("remote:") {
                    remotes.push(source.trim());
                } else if let Some(commit) = body.strip_prefix("revision:") {
                    revision = Some(commit.trim());
                }
                body.contains(':')
            }
            (4, _) if in_specs => pinned(body)
                .map(|(name, version)| {
                    lock.gems.push(Gem {
                        name,
                        remotes: remotes.clone(),
                        revision,
                        section,
                        sha256: None,
                        version,
                    });
                })
                .is_some(),
            (6, _) if in_specs => is_dependency(body),
            _ => false,
        };
        if !is_read {
            return Err(Error::unreadable("line", body, index.saturating_add(1)));
        }
    }
    for gem in &mut lock.gems {
        gem.sha256 = checksums.get(&(gem.name, gem.version)).copied();
    }
    if has_source {
        Ok(lock)
    } else {
        Err(Error::new("no GEM, GIT or PATH section"))
    }
}

#[inline]
#[must_use]
pub fn split_platform(text: &str) -> (&str, Option<&str>) {
    match text.split_once('-') {
        Some((version, platform)) if !platform.is_empty() => (version, Some(platform)),
        _ => (text, None),
    }
}

fn checksum(body: &str) -> Option<((&str, &str), &str)> {
    let (gem, digests) = body.rsplit_once(' ')?;
    let sha256 = digests
        .split(',')
        .find_map(|digest| digest.strip_prefix("sha256="))?;
    Some((pinned(gem)?, sha256))
}

fn is_word(text: &str) -> bool {
    !text.is_empty() && !text.contains(|ch: char| ch.is_whitespace() || "():".contains(ch))
}

fn split(body: &str) -> Option<(&str, &str)> {
    let (name, version) = body.strip_suffix(')')?.split_once(" (")?;
    is_word(name).then_some((name, version))
}

fn pinned(body: &str) -> Option<(&str, &str)> {
    split(body).filter(|(_, version)| is_word(version))
}

fn is_dependency(body: &str) -> bool {
    is_word(body)
        || split(body).is_some_and(|(_, wanted)| wanted.starts_with(['!', '<', '=', '>', '~']))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{env, fs};

    const LOCK: &str = r#"GIT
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

OVERRIDES
  :all, required_ruby_version: :ignore_upper
  "racc", version: "= 1.8.1.pre.1"
  "own", with: "racc", in: "nokogiri", version: ">= 1.4"

CONTENT ADDRESSES
  nokogiri (1.16.0-x86_64-linux) 0123456789abcdef abi=3.3 sha256=cd34

CHECKSUMS
  own (0.1)
  racc (1.8.1.pre.1) sha256=ab12

RUBY ABIS
  3.3

RUBY VERSION
   ruby 3.3.0p0

BUNDLED WITH
   2.5.0
"#;

    #[test]
    fn a_lock_lists_its_gems_and_its_bundler() {
        let gem = |section, remote, name, version| Gem {
            name,
            remotes: vec![remote],
            revision: None,
            section,
            sha256: None,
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
                    Gem {
                        revision: Some("0123abc"),
                        ..gem("GIT", "https://example.com/g.git", "git.lib", "1.0.0")
                    },
                    gem("PATH", ".", "own", "0.1"),
                    gem("PLUGIN SOURCE", "https://example.com/p", "plugged", "3"),
                    gem("GEM", "https://rubygems.org/", "nokogiri", "1.16.0"),
                    gem(
                        "GEM",
                        "https://rubygems.org/",
                        "nokogiri",
                        "1.16.0-x86_64-linux"
                    ),
                    Gem {
                        sha256: Some("ab12"),
                        ..gem("GEM", "https://rubygems.org/", "racc", "1.8.1.pre.1")
                    },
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
            ("CHECKSUMS", "CHECKSUM", 42),
            ("OVERRIDES", "OVERRIDE", 34),
            ("RUBY ABIS", "RUBY ABI", 46),
            ("GEM\n", "GEM\n  source\n", 19),
            ("    nokogiri (1.16.0)", "    nokogiri", 21),
            ("nokogiri (1.16.0)", "nokogiri ()", 21),
            ("nokogiri (1.16.0)", "nokogiri (1.16.0) (1.17.0)", 21),
            ("nokogiri (1.16.0)", "nokogiri (1.16.0) extra", 21),
            ("nokogiri (1.16.0)", "noko giri (1.16.0)", 21),
            ("nokogiri (1.16.0)", "(1.16.0)", 21),
            ("    nokogiri (1.16.0)", "  nokogiri (1.16.0)", 21),
            ("    nokogiri (1.16.0)", "   nokogiri (1.16.0)", 21),
            ("    nokogiri (1.16.0)", "\tnokogiri (1.16.0)", 21),
            ("rubygems.org/\n  specs:\n", "rubygems.org/\n", 20),
            ("racc (>= 1.4, < 2.0)", "racc (1.4)", 22),
            ("racc (>= 1.4, < 2.0)", "racc (1.4", 22),
            ("racc (>= 1.4, < 2.0)", "racc 1.4)", 22),
            ("racc (>= 1.4, < 2.0)", "racc (1.4 .0)", 22),
            ("racc (>= 1.4, < 2.0)", "racc (>= 1.4", 22),
            ("      stringio", "        stringio", 23),
            ("  own!", "    own (0.1)", 32),
            ("   2.5.0", "   2.5.0\n   2.6.0", 54),
            ("PLATFORMS", "<<<<<<< HEAD", 27),
            ("PLATFORMS", "=======", 27),
            ("    racc (1.8.1.pre.1)", "      racc (1.8.1.pre.1)", 25),
            ("   2.5.0", "   2.5 0", 53),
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
        assert!(lock.gems.iter().any(|gem| gem.name == "rspec-core"));
    }
}
