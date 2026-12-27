use dx_manifest::{Error, Format, New};

#[derive(Clone, Copy, Debug)]
pub struct Edit<'case> {
    pub before: &'case str,
    pub change: Change<'case>,
    pub after: Result<&'case str, &'case str>,
}

#[derive(Clone, Copy, Debug)]
pub enum Change<'case> {
    Add(&'case str, &'case str, &'case str),
    Require(&'case str, &'case str),
    Remove(&'case str),
}

pub type Entry<'case> = (
    &'case str,
    &'case str,
    &'case str,
    &'case [&'case str],
    usize,
);

fn apply(format: &dyn Format, text: &str, change: Change<'_>) -> Result<String, Error> {
    match change {
        Change::Add(name, requirement, group) => format.add(
            text,
            &New {
                group,
                id: "",
                name,
                requirement,
            },
        ),
        Change::Require(name, requirement) => format.set_requirement(text, name, requirement),
        Change::Remove(name) => format.remove(text, name),
    }
}

#[inline]
pub fn reads(format: &dyn Format, text: &str, wanted: &[Entry<'_>]) {
    let manifest = format.read(text).expect("the manifest reads");
    let found: Vec<(&str, &str, &str, Vec<&str>, usize)> = manifest
        .dependencies
        .iter()
        .map(|found| {
            (
                found.name.as_str(),
                found.requirement.as_str(),
                found.group.as_str(),
                found.options.iter().map(String::as_str).collect(),
                found.line,
            )
        })
        .collect();
    let wanted: Vec<_> = wanted
        .iter()
        .map(|(name, requirement, group, options, line)| {
            (*name, *requirement, *group, options.to_vec(), *line)
        })
        .collect();
    assert_eq!(found, wanted, "{text}");
}

#[inline]
pub fn refuses(format: &dyn Format, cases: &[(&str, Option<usize>, &str)]) {
    for (text, line, message) in cases {
        let error = format.read(text).expect_err(text);
        assert_eq!(error.line, *line, "{text}");
        assert!(error.message.contains(message), "{text}: {}", error.message);
    }
}

#[inline]
pub fn edits(format: &dyn Format, cases: &[Edit<'_>]) {
    for case in cases {
        let found = apply(format, case.before, case.change);
        match (&found, case.after) {
            (Ok(found), Ok(wanted)) => {
                assert_eq!(found, wanted, "{:?} in\n{}", case.change, case.before);
            }
            (Err(error), Err(wanted)) if error.message.contains(wanted) => {}
            _ => panic!("{:?} in\n{}\ngives {found:?}", case.change, case.before),
        }
    }
}

#[inline]
pub fn survives_broken_input(format: &dyn Format, text: &str, new: &str) {
    let name = format
        .read(text)
        .expect("the whole manifest reads")
        .dependencies
        .first()
        .map_or_else(String::new, |first| first.name.clone());
    let mut changes = [
        Change::Add(new, "1.0.0", ""),
        Change::Add(&name, "1.0.0", "dev"),
        Change::Require(&name, "1.0.0"),
        Change::Remove(&name),
    ]
    .into_iter()
    .cycle();
    let mut attempt = |broken: &str| {
        for change in changes.by_ref().take(1) {
            if let Ok(after) = apply(format, broken, change) {
                assert!(format.read(&after).is_ok(), "{change:?} in\n{broken}");
            }
        }
    };
    for (at, ch) in text.char_indices() {
        let (before, rest) = text.split_at(at);
        let after = &rest[ch.len_utf8()..];
        attempt(before);
        attempt(&format!("{before}{after}"));
        attempt(&format!("{before}é{after}"));
    }
    for open in ["(", "[", "{", "\"", "'"] {
        attempt(&open.repeat(100_000));
        attempt(&format!("{text}{}", open.repeat(100_000)));
    }
}
