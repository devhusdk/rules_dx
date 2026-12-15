pub const LOG_ARGS: [&str; 3] = ["log", "--no-merges", "--format=%H%x00%s%x00%b%x1e"];

pub const DEFAULT_GROUPS: &[(Kind, &str)] = &[
    (Kind::Feat, "Features"),
    (Kind::Fix, "Fixes"),
    (Kind::Perf, "Performance"),
    (Kind::Refactor, "Refactoring"),
    (Kind::Docs, "Documentation"),
    (Kind::Build, "Build"),
    (Kind::Ci, "CI"),
    (Kind::Test, "Tests"),
    (Kind::Revert, "Reverts"),
    (Kind::Other, "Other"),
];

#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Build,
    Chore,
    Ci,
    Docs,
    Feat,
    Fix,
    Other,
    Perf,
    Refactor,
    Revert,
    Style,
    Test,
}

impl Kind {
    fn from_word(word: &str) -> Option<Self> {
        Some(match word {
            "feat" => Self::Feat,
            "fix" => Self::Fix,
            "perf" => Self::Perf,
            "refactor" => Self::Refactor,
            "docs" => Self::Docs,
            "test" => Self::Test,
            "ci" => Self::Ci,
            "build" => Self::Build,
            "chore" => Self::Chore,
            "style" => Self::Style,
            "revert" => Self::Revert,
            _ => return None,
        })
    }
}

#[non_exhaustive]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Commit {
    pub breaking: bool,
    pub hash: String,
    pub kind: Kind,
    pub scope: Option<String>,
    pub subject: String,
}

#[must_use]
#[inline]
pub fn parse(log: &str) -> Vec<Commit> {
    log.split('\x1e')
        .filter_map(|raw| {
            let record = raw.trim_start_matches(['\n', '\r']);
            if record.trim().is_empty() {
                return None;
            }
            let mut fields = record.splitn(3, '\0');
            let hash = fields.next()?.trim();
            let subject = fields.next()?.trim();
            let body = fields.next().unwrap_or("");
            if hash.is_empty() {
                return None;
            }
            Some(parse_commit(hash, subject, body))
        })
        .collect()
}

fn parse_commit(hash: &str, subject: &str, body: &str) -> Commit {
    let footer = body
        .lines()
        .any(|line| line.starts_with("BREAKING CHANGE:") || line.starts_with("BREAKING-CHANGE:"));
    let parsed = parse_subject(subject);
    let breaking = footer || parsed.as_ref().is_some_and(|&(_, _, bang, _)| bang);
    match parsed {
        Some((Some(kind), scope, _, rest)) => Commit {
            breaking,
            hash: hash.to_owned(),
            kind,
            scope,
            subject: rest.to_owned(),
        },
        Some((None, ..)) | None => Commit {
            breaking,
            hash: hash.to_owned(),
            kind: Kind::Other,
            scope: None,
            subject: subject.to_owned(),
        },
    }
}

fn parse_subject(subject: &str) -> Option<(Option<Kind>, Option<String>, bool, &str)> {
    let (prefix, rest) = subject.split_once(": ")?;
    let (head, bang) = prefix
        .strip_suffix('!')
        .map_or((prefix, false), |stripped| (stripped, true));
    let (word, scope) = match head.split_once('(') {
        Some((name, raw_scope)) => {
            let inner = raw_scope.strip_suffix(')')?;
            if inner.is_empty() {
                return None;
            }
            (name, Some(inner.to_owned()))
        }
        None => (head, None),
    };
    if word.is_empty() || !word.chars().all(|letter| letter.is_ascii_lowercase()) {
        return None;
    }
    Some((Kind::from_word(word), scope, bang, rest.trim()))
}

#[must_use]
#[inline]
pub fn lint(log: &str) -> Vec<(String, String)> {
    parse(log)
        .into_iter()
        .filter(|commit| commit.kind == Kind::Other)
        .map(|commit| (commit.hash, commit.subject))
        .collect()
}

#[must_use]
#[inline]
pub fn notes(commits: &[Commit], groups: &[(Kind, &str)]) -> String {
    let mut out = String::new();
    let breaking: Vec<&Commit> = commits.iter().filter(|item| item.breaking).collect();
    section(&mut out, "Breaking changes", &breaking);
    for &(kind, heading) in groups {
        let in_group: Vec<&Commit> = commits.iter().filter(|item| item.kind == kind).collect();
        section(&mut out, heading, &in_group);
    }
    out
}

fn section(out: &mut String, heading: &str, commits: &[&Commit]) {
    if commits.is_empty() {
        return;
    }
    if !out.is_empty() {
        out.push('\n');
    }
    out.push_str("## ");
    out.push_str(heading);
    out.push_str("\n\n");
    for commit in commits {
        let short: String = commit.hash.chars().take(7).collect();
        out.push_str("- ");
        if let Some(scope) = commit.scope.as_deref() {
            out.push_str("**");
            out.push_str(scope);
            out.push_str("**: ");
        }
        out.push_str(&commit.subject);
        out.push_str(" (");
        out.push_str(&short);
        out.push_str(")\n");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MINOR: &str = include_str!("../testdata/minor.log");

    const MAJOR: &str = include_str!("../testdata/major.log");

    const QUIET: &str = include_str!("../testdata/quiet.log");

    #[test]
    fn parses_scope_and_kind() {
        let commits = parse(MINOR);
        assert_eq!(commits.len(), 4);
        assert_eq!(commits[0].kind, Kind::Feat);
        assert_eq!(commits[0].scope.as_deref(), Some("cli"));
        assert_eq!(commits[0].subject, "add dx init (#10)");
        assert_eq!(commits[1].scope, None);
        assert!(commits.iter().all(|item| !item.breaking));
    }

    #[test]
    fn bang_and_footer_are_breaking() {
        let commits = parse(MAJOR);
        assert_eq!(commits.len(), 3);
        assert!(commits[0].breaking);
        assert_eq!(commits[0].scope.as_deref(), Some("api"));
        assert!(!commits[1].breaking);
        assert_eq!(commits[2].kind, Kind::Refactor);
        assert!(commits[2].breaking);
    }

    #[test]
    fn merge_and_plain_subjects_are_other() {
        let commits = parse(QUIET);
        assert_eq!(commits.len(), 5);
        assert_eq!(commits[0].kind, Kind::Other);
        assert_eq!(
            commits[0].subject,
            "Merge pull request #30 from devhusdk/topic"
        );
        assert_eq!(commits[1].kind, Kind::Other);
        assert!(!commits[1].breaking);
    }

    #[test]
    fn lint_names_non_conventional_subjects() {
        let log = "aaaa1111\0feat: add a thing\0\x1ebbbb2222\0update stuff\0\x1e";
        assert_eq!(
            lint(log),
            [("bbbb2222".to_owned(), "update stuff".to_owned())]
        );
    }

    #[test]
    fn unknown_type_words_keep_the_whole_subject() {
        let log = "aaaa1111\0core: speed up the walk\0\x1ebbbb2222\0core(api)!: drop v1\0\x1e";
        let commits = parse(log);
        assert_eq!(commits[0].kind, Kind::Other);
        assert_eq!(commits[0].scope, None);
        assert_eq!(commits[0].subject, "core: speed up the walk");
        assert!(!commits[0].breaking);
        assert_eq!(commits[1].subject, "core(api)!: drop v1");
        assert!(commits[1].breaking);
        assert_eq!(
            lint(log),
            [
                ("aaaa1111".to_owned(), "core: speed up the walk".to_owned()),
                ("bbbb2222".to_owned(), "core(api)!: drop v1".to_owned()),
            ]
        );
        let notes = notes(&commits, DEFAULT_GROUPS);
        assert!(
            notes.contains("- core: speed up the walk (aaaa111)\n"),
            "{notes}"
        );
    }

    #[test]
    fn notes_lists_breaking_first_in_group_order() {
        let notes = notes(&parse(MAJOR), DEFAULT_GROUPS);
        let expected = "\
## Breaking changes

- **api**: drop the v1 flag (#20) (5555555)
- rename module (#22) (7777777)

## Features

- **api**: drop the v1 flag (#20) (5555555)

## Fixes

- **release**: pin cosign (#21) (6666666)

## Refactoring

- rename module (#22) (7777777)
";
        assert_eq!(notes, expected);
    }

    #[test]
    fn notes_skip_kinds_outside_the_groups() {
        let notes = notes(&parse(QUIET), DEFAULT_GROUPS);
        assert!(notes.contains("## Other"));
        assert!(notes.contains("## Documentation"));
        assert!(!notes.contains("chore"));
        assert!(notes.find("Documentation") < notes.find("Other"));
    }
}
