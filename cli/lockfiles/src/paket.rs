use alloc::collections::BTreeSet;
use core::{iter, mem};

use crate::{Error, checked};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Entry<'text> {
    Dependency(&'text str),
    File(&'text str, Option<&'text str>),
    Files(&'text str),
    Git(&'text str, &'text str),
    Group(&'text str),
    Package(&'text str, &'text str),
    Remote(&'text str, &'text str),
}

#[inline]
pub fn entries(input: &str) -> Result<Vec<(usize, Entry<'_>)>, Error> {
    let mut found = Vec::new();
    let mut groups = BTreeSet::from(["main".to_owned()]);
    let mut names = BTreeSet::new();
    let (mut section, mut remote, mut in_package) = ("", "", false);
    for (index, line) in checked(input)?.lines().enumerate() {
        let number = index.saturating_add(1);
        let body = line.trim();
        if body.is_empty() {
            continue;
        }
        let unreadable = || Error::unreadable("line", body, number);
        let indent = line.len().saturating_sub(line.trim_start().len());
        let has_package = mem::replace(&mut in_package, indent > 2);
        let entry = match (indent, section) {
            (0, _) => {
                (section, remote) = ("", "");
                if let Some(name) = body.strip_prefix("GROUP ").map(str::trim) {
                    if !groups.insert(name.to_lowercase()) {
                        return Err(Error::at(number, &format!("a second group {name}")));
                    }
                    names.clear();
                    Entry::Group(name)
                } else if matches!(body, "GIST" | "GIT" | "GITHUB" | "HTTP") {
                    section = body;
                    Entry::Files(body)
                } else if body == "NUGET" {
                    section = body;
                    continue;
                } else if is_option(body) {
                    continue;
                } else {
                    return Err(unreadable());
                }
            }
            (_, "") => return Err(unreadable()),
            (2, _) if body == "specs:" => continue,
            (2, _) => {
                remote = body.strip_prefix("remote: ").ok_or_else(unreadable)?.trim();
                Entry::Remote(section, remote)
            }
            (4 | 5, _) if remote.is_empty() => {
                return Err(Error::at(number, "a package before its remote"));
            }
            (4, "NUGET") => {
                let (name, version) = package(body).ok_or_else(unreadable)?;
                if !names.insert(name.to_lowercase()) {
                    return Err(Error::at(number, &format!("a second entry for {name}")));
                }
                Entry::Package(name, version)
            }
            (4, "GIT") => {
                let (name, version) = package(body).ok_or_else(unreadable)?;
                Entry::Git(name, version)
            }
            (5, "GIT") => {
                let hash = body
                    .strip_prefix('(')
                    .and_then(|rest| rest.strip_suffix(')'));
                Entry::Git(
                    remote,
                    hash.filter(|text| is_word(text)).ok_or_else(unreadable)?,
                )
            }
            (4, _) => file(body),
            (6, _) if !has_package => {
                return Err(Error::at(number, "a dependency before its package"));
            }
            (6, "NUGET") => Entry::Dependency(dependency(body).ok_or_else(unreadable)?),
            (6, _) => {
                let is_setting = ["build: ", "os: ", "path: "]
                    .iter()
                    .any(|key| body.starts_with(key));
                if !is_setting && dependency(body).is_none() {
                    return Err(unreadable());
                }
                continue;
            }
            _ => return Err(unreadable()),
        };
        found.push((number, entry));
    }
    Ok(found)
}

#[inline]
#[must_use]
pub fn words(line: &str) -> Vec<(usize, usize, &str)> {
    let body = line.trim_end_matches(['\n', '\r']);
    let mut words: Vec<(usize, usize, &str)> = Vec::new();
    let mut start = None;
    for (index, ch) in body.char_indices().chain(iter::once((body.len(), ' '))) {
        match (start, ch.is_whitespace()) {
            (None, false) => start = Some(index),
            (Some(from), true) => {
                let Some(word) = body.get(from..index) else {
                    return words;
                };
                if word.starts_with('#') || word.starts_with("//") {
                    return words;
                }
                if let Some((lead, _)) = word.split_once('#') {
                    words.push((from, from.saturating_add(lead.len()), lead));
                    return words;
                }
                words.push((from, index, word));
                start = None;
            }
            _ => {}
        }
    }
    words
}

fn is_option(body: &str) -> bool {
    body.split_once(": ").is_some_and(|(key, _)| {
        key.chars()
            .all(|ch| ch.is_ascii_uppercase() || matches!(ch, '-' | '_'))
    })
}

fn is_word(text: &str) -> bool {
    !text.is_empty() && !text.contains(|ch: char| ch.is_whitespace() || "():".contains(ch))
}

fn package(body: &str) -> Option<(&str, &str)> {
    let text = body.split_once(" - ").map_or(body, |(text, _)| text);
    let (name, version) = text.strip_suffix(')')?.split_once(" (")?;
    (is_word(name) && is_word(version)).then_some((name, version))
}

fn file(body: &str) -> Entry<'_> {
    let (name, rest) = body.split_once(" (").unwrap_or((body, ""));
    Entry::File(name, rest.split_once(')').map(|(commit, _)| commit))
}

fn dependency(body: &str) -> Option<&str> {
    let text = body.split_once(" - ").map_or(body, |(text, _)| text);
    let name = match text.split_once(" (") {
        Some((name, range)) => {
            let bounds = range.strip_suffix(')')?;
            if bounds.trim().is_empty() || bounds.contains(['(', ')']) {
                return None;
            }
            name
        }
        None => text,
    };
    is_word(name).then_some(name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{env, fs};

    const LOCK: &str = "\
STORAGE: NONE
RESTRICTION: || (== net10.0) (== net8.0)
NUGET
  remote: https://api.nuget.org/v3/index.json
    A.Core (1.2)
    B (2.0.0-beta.1) - restriction: || (>= net46) (< netstandard1.3)
      A.Core (>= 1.0 < 2.0) - restriction: < net20
      C
GITHUB
  remote: o/r
    src/x.fs (0341a2e)
      A.Core (>= 1.0)

GROUP Build
NUGET
  remote: https://api.nuget.org/v3/index.json
    a.core (1.3)
GIT
  remote: https://example.com/g.git
     (abc123)
      build: build.cmd (x)
    Named (def456)
";

    #[test]
    fn a_lock_lists_every_entry_with_its_line() {
        let api = "https://api.nuget.org/v3/index.json";
        let git = "https://example.com/g.git";
        let want = vec![
            (4, Entry::Remote("NUGET", api)),
            (5, Entry::Package("A.Core", "1.2")),
            (6, Entry::Package("B", "2.0.0-beta.1")),
            (7, Entry::Dependency("A.Core")),
            (8, Entry::Dependency("C")),
            (9, Entry::Files("GITHUB")),
            (10, Entry::Remote("GITHUB", "o/r")),
            (11, Entry::File("src/x.fs", Some("0341a2e"))),
            (14, Entry::Group("Build")),
            (16, Entry::Remote("NUGET", api)),
            (17, Entry::Package("a.core", "1.3")),
            (18, Entry::Files("GIT")),
            (19, Entry::Remote("GIT", git)),
            (20, Entry::Git(git, "abc123")),
            (22, Entry::Git("Named", "def456")),
        ];
        for text in [
            LOCK.to_owned(),
            LOCK.replace('\n', "\r\n"),
            format!("\u{feff}{LOCK}"),
        ] {
            assert_eq!(entries(&text), Ok(want.clone()), "{text}");
        }
        assert_eq!(entries(""), Ok(Vec::new()));
    }

    #[test]
    fn a_lock_that_cannot_be_read_exactly_is_refused_with_its_line() {
        for (from, to, message, line) in [
            ("NUGET", "NUGETS", "cannot read the line \"NUGETS\"", 3),
            (
                "NUGET",
                "RESTRICTION: x",
                "cannot read the line \"remote: ",
                4,
            ),
            ("STORAGE: NONE", "{}", "cannot read the line \"{}\"", 1),
            ("GROUP Build", "GROUP Main", "a second group Main", 14),
            (
                "  remote: https",
                "  source: https",
                "cannot read the line \"source: ",
                4,
            ),
            (
                "  remote: https://api.nuget.org/v3/index.json\n",
                "",
                "a package before its remote",
                4,
            ),
            (
                "A.Core (1.2)",
                "A.Core",
                "cannot read the line \"A.Core\"",
                5,
            ),
            ("A.Core (1.2)", "A.Core ()", "cannot read the line", 5),
            ("A.Core (1.2)", "A.Core (1 .2)", "cannot read the line", 5),
            (
                "A.Core (1.2)",
                "A.Core (1.2) (1.3)",
                "cannot read the line",
                5,
            ),
            (
                "A.Core (1.2)",
                "A.Core (1.2) extra",
                "cannot read the line",
                5,
            ),
            ("A.Core (1.2)", "A.Core )1.2(", "cannot read the line", 5),
            ("A.Core (1.2)", "(1.2)", "cannot read the line", 5),
            ("A.Core (1.2)", "A Core (1.2)", "cannot read the line", 5),
            (
                "A.Core (1.2)",
                "remote:A.Core (1.2)",
                "cannot read the line",
                5,
            ),
            (
                "    A.Core (1.2)",
                "   A.Core (1.2)",
                "cannot read the line",
                5,
            ),
            (
                "    A.Core (1.2)",
                "     A.Core (1.2)",
                "cannot read the line",
                5,
            ),
            (
                "    A.Core (1.2)",
                "\tA.Core (1.2)",
                "cannot read the line",
                5,
            ),
            (
                "    A.Core (1.2)",
                "      A.Core (1.2)",
                "a dependency before its package",
                5,
            ),
            ("    A.Core (1.2)", "    b (1.2)", "a second entry for B", 6),
            ("      C", "      C (", "cannot read the line \"C (\"", 8),
            ("      C", "      C ()", "cannot read the line", 8),
            ("      C", "      C D", "cannot read the line", 8),
            ("      C", "        C", "cannot read the line", 8),
            (
                " (abc123)",
                " abc123",
                "cannot read the line \"abc123\"",
                20,
            ),
            (
                "Named (def456)",
                "Named",
                "cannot read the line \"Named\"",
                22,
            ),
            (
                "build: build.cmd (x)",
                "build build.cmd",
                "cannot read the line",
                21,
            ),
            ("GROUP Build", "<<<<<<< HEAD", "merge conflict marker", 14),
        ] {
            assert!(LOCK.contains(from), "{from}");
            let broken = LOCK.replacen(from, to, 1);
            for text in [broken.replace('\n', "\r\n"), broken] {
                let error = entries(&text).expect_err(&text).to_string();
                assert!(error.starts_with(message), "{text}{error}");
                assert!(error.contains(&format!("on line {line}")), "{text}{error}");
            }
        }
    }

    #[test]
    fn a_lock_that_paket_wrote_is_read() {
        let path = env::var_os("PAKET_LOCK").expect("PAKET_LOCK");
        let text = fs::read_to_string(path).expect("lock");
        let found = entries(&text).expect("entries");
        assert!(
            found
                .iter()
                .any(|(_, entry)| matches!(entry, Entry::Package("Azure.Core", _)))
        );
        assert!(
            found
                .iter()
                .any(|(_, entry)| *entry == Entry::Group("docs_fsharp"))
        );
    }
}
