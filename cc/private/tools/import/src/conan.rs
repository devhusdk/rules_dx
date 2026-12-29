use super::version::{Range, Want};
use super::{Found, Wish};
use dx_lock::Error;
use dx_manifest_code::{Quote, Reader, Syntax};
use serde::Deserialize;
use std::collections::BTreeMap;

const BY_HAND: &str = "dx reads conanfile.py and does not run it; add a bazel_dep to MODULE.bazel for each package that this line names";
const CHANNEL: &str =
    "it is not a package of Conan Center; build it with a rule of @rules_dx//cc:defs.bzl";
const CONDITION: &str =
    "MODULE.bazel always has it; use select() in the deps that need it only under this condition";
const OPTIONS: &str =
    "options do not move; set the build flags that the modules have for them in .bazelrc";
const TOOL: &str = "tools do not move; dx brings its own compiler and build tools";

const SYNTAX: Syntax = Syntax {
    file: "conanfile.py",
    advice: "Add its packages to MODULE.bazel by hand.",
    line_comments: &["#"],
    block_comments: &[],
    quotes: &[
        Quote {
            mark: "\"\"\"",
            code: &[],
        },
        Quote {
            mark: "'''",
            code: &[],
        },
        Quote {
            mark: "\"",
            code: &[],
        },
        Quote {
            mark: "'",
            code: &[],
        },
    ],
    word_lists: &[],
    symbol: None,
    long_brackets: false,
    sigils: false,
    pairs: &[],
    operators: &[],
    constants: &[],
    calls: false,
    trailing_comma: true,
    indent: "    ",
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Kind {
    Library,
    Tool,
}

impl Kind {
    fn of(name: &str) -> Option<Self> {
        match name {
            "requires" | "test_requires" => Some(Self::Library),
            "build_requires" | "tool_requires" => Some(Self::Tool),
            _ => None,
        }
    }
}

type Locked = BTreeMap<String, String>;

struct Reference<'text> {
    channel: Option<&'text str>,
    name: &'text str,
    version: &'text str,
}

impl<'text> Reference<'text> {
    fn parse(text: &'text str) -> Option<Self> {
        let (name, rest) = text.trim().split_once('/')?;
        let end = rest.find(']').map_or(0, |end| end.saturating_add(1));
        let tail = rest.get(end..)?;
        let cut = |marks: &[char]| {
            tail.find(marks)
                .map_or(rest.len(), |at| at.saturating_add(end))
        };
        let version = rest.get(..cut(&['@', '#', '%']))?.trim();
        let channel = tail
            .split(['#', '%'])
            .next()?
            .split_once('@')
            .map(|(_, channel)| channel.trim())
            .filter(|channel| !matches!(*channel, "" | "_/_"));
        (!name.is_empty() && !name.contains(char::is_whitespace) && !version.is_empty()).then_some(
            Self {
                channel,
                name,
                version,
            },
        )
    }
}

#[derive(Deserialize)]
struct Lock {
    #[serde(default)]
    requires: Vec<String>,
}

pub(crate) fn locked(text: &str) -> Result<Locked, serde_json::Error> {
    let lock: Lock = serde_json::from_str(text)?;
    Ok(lock
        .requires
        .iter()
        .filter_map(|entry| Reference::parse(entry))
        .map(|reference| (reference.name.to_owned(), reference.version.to_owned()))
        .collect())
}

fn add(found: &mut Found, kind: Kind, file: &str, line: usize, text: &str, lock: &Locked) {
    let line = u32::try_from(line).ok();
    let Some(reference) = Reference::parse(text) else {
        found.leave(file, line, text.to_owned(), BY_HAND);
        return;
    };
    let shown = format!("{}/{}", reference.name, reference.version);
    if kind == Kind::Tool {
        found.leave(file, line, shown, TOOL);
        return;
    }
    if let Some(channel) = reference.channel {
        found.leave(file, line, format!("{shown}@{channel}"), CHANNEL);
        return;
    }
    let range = reference
        .version
        .strip_prefix('[')
        .and_then(|range| range.strip_suffix(']'));
    let want = match (range, lock.get(reference.name)) {
        (None, _) => Want::At(reference.version.to_owned()),
        (Some(_), Some(version)) => Want::At(version.clone()),
        (Some(range), None) => {
            Range::conan(range).map_or_else(|| Want::At(reference.version.to_owned()), Want::Within)
        }
    };
    found.wishes.push(Wish {
        file: file.to_owned(),
        line,
        name: reference.name.to_owned(),
        shown,
        want,
    });
}

pub(crate) fn list(found: &mut Found, file: &str, text: &str, lock: &Locked) {
    let mut section = "";
    let mut has_options = false;
    for (index, raw) in text.trim_start_matches('\u{feff}').lines().enumerate() {
        let number = index.saturating_add(1);
        let line = raw
            .split_once(" #")
            .map_or(raw, |(before, _)| before)
            .trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some(name) = line
            .strip_prefix('[')
            .and_then(|rest| rest.strip_suffix(']'))
        {
            section = name;
            continue;
        }
        if let Some(kind) = Kind::of(section) {
            add(found, kind, file, number, line, lock);
        } else if section == "options" && !has_options {
            has_options = true;
            found.leave(file, u32::try_from(number).ok(), line.to_owned(), OPTIONS);
        }
    }
}

fn ends(reader: &mut Reader<'_>) -> bool {
    reader.at_mark(",") || reader.at_mark(")") || reader.at_mark("]") || reader.on_new_line()
}

fn text(reader: &mut Reader<'_>) -> Option<String> {
    let found = reader.value().ok()?.text()?.to_owned();
    ends(reader).then_some(found)
}

fn skip_call(reader: &mut Reader<'_>) {
    let mut depth = 1_usize;
    while depth > 0 {
        if reader.at_mark("(") || reader.at_mark("[") || reader.at_mark("{") {
            depth = depth.saturating_add(1);
        } else if reader.at_mark(")") || reader.at_mark("]") || reader.at_mark("}") {
            depth = depth.saturating_sub(1);
        }
        if !reader.skip_closed() {
            return;
        }
    }
}

fn written(source: &str, line: usize) -> String {
    source
        .lines()
        .nth(line.saturating_sub(1))
        .unwrap_or_default()
        .trim()
        .to_owned()
}

fn assigned(reader: &mut Reader<'_>) -> Vec<(usize, Option<String>)> {
    let mut all = Vec::new();
    let open = reader.mark("(") || reader.mark("[");
    loop {
        if open && (reader.mark(")") || reader.mark("]")) {
            break;
        }
        let line = reader.line();
        let nested = reader.mark("(");
        let item = text(reader);
        let is_read = item.is_some();
        all.push((line, item));
        if nested {
            skip_call(reader);
        }
        if !is_read || !(reader.mark(",") || open && !reader.done()) {
            break;
        }
    }
    all
}

fn indent(line: &str) -> usize {
    line.len().saturating_sub(line.trim_start().len())
}

fn branches(line: &str) -> bool {
    ["if ", "if(", "elif ", "else:"]
        .iter()
        .any(|word| line.starts_with(word))
}

fn condition(source: &str, line: usize) -> Option<&str> {
    let mut open: Vec<&str> = Vec::new();
    for raw in source.lines().take(line) {
        let text = raw.trim();
        if text.is_empty() || text.starts_with(['#', ')']) {
            continue;
        }
        while open
            .last()
            .is_some_and(|above| indent(above) >= indent(raw))
        {
            let _closed = open.pop();
        }
        open.push(raw);
    }
    for raw in open.iter().rev() {
        let text = raw.trim();
        if branches(text) {
            return Some(text);
        }
        if text.starts_with("def ") || text.starts_with("class ") {
            break;
        }
    }
    None
}

pub(crate) fn recipe(
    found: &mut Found,
    file: &str,
    source: &str,
    lock: &Locked,
) -> Result<(), Error> {
    let mut reader =
        Reader::new(&SYNTAX, source).map_err(|error| Error::new(format!("{file}: {error}")))?;
    while !reader.done() {
        let line = reader.line();
        let starts = reader.on_new_line();
        let Some(word) = reader.any_word() else {
            if reader.skip_closed() {
                continue;
            }
            return Err(Error::new(format!("{file}: {}", reader.unexpected())));
        };
        let items = if let Some(kind) = word.strip_prefix("self.").and_then(Kind::of) {
            if !reader.mark("(") {
                continue;
            }
            let item = text(&mut reader);
            skip_call(&mut reader);
            Some((kind, vec![(line, item)]))
        } else {
            Kind::of(&word)
                .filter(|_| starts && reader.mark("="))
                .map(|kind| (kind, assigned(&mut reader)))
        };
        let Some((kind, items)) = items else {
            continue;
        };
        let next = if kind == Kind::Tool { TOOL } else { BY_HAND };
        for (at, item) in items {
            if let Some(reference) = item {
                let wishes = found.wishes.len();
                add(found, kind, file, at, &reference, lock);
                if let Some(header) = condition(source, at).filter(|_| found.wishes.len() > wishes)
                {
                    let what = format!("{reference} under `{header}`");
                    found.leave(file, u32::try_from(at).ok(), what, CONDITION);
                }
            } else {
                found.leave(file, u32::try_from(at).ok(), written(source, at), next);
            }
        }
    }
    Ok(())
}
