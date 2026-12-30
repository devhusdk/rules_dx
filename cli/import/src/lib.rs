extern crate alloc;

pub mod code;

use alloc::collections::BTreeMap;
use core::fmt;
use dx_error::stdio;
use dx_lock::Error;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

pub const USAGE: &str = "\
--root <path>  the absolute directory of the workspace
--file <path>  a project file to import, relative to the root; repeatable
--out <path>   the absolute file for the result";

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Request {
    pub files: Vec<String>,
    pub root: PathBuf,
}

pub type Attributes = BTreeMap<String, Vec<Attribute>>;

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Attribute {
    pub name: String,
    pub on: Rules,
    pub value: AttributeValue,
    #[serde(default, skip_serializing_if = "core::ops::Not::not")]
    pub is_file: bool,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Rules {
    Below(Vec<String>),
    Every(Vec<String>),
    FirstAlone(Vec<String>),
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(untagged)]
pub enum AttributeValue {
    Flag(bool),
    Names(Vec<String>),
    Text(String),
    Dict(BTreeMap<String, String>),
}

#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Imported {
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub attributes: Attributes,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub bazelrc: Vec<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub extra: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub files: BTreeMap<String, String>,
    pub manifest: String,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub modules: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub repositories: Vec<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub toolchains: BTreeMap<String, String>,
    pub unmoved: Vec<Unmoved>,
}

#[derive(Clone, Debug, Default, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Unmoved {
    pub file: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<u32>,
    pub what: String,
    pub next: String,
}

impl fmt::Display for Unmoved {
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.file)?;
        if let Some(line) = self.line {
            write!(f, ":{line}")?;
        }
        write!(f, ": {}; {}", self.what, self.next)
    }
}

impl Imported {
    #[inline]
    pub fn read(path: &Path) -> Result<Self, Error> {
        let bytes = fs::read(path)
            .map_err(|error| Error::new(format!("the import wrote no result: {error}")))?;
        serde_json::from_slice(&bytes)
            .map_err(|error| Error::new(format!("the import wrote a broken result: {error}")))
    }

    #[inline]
    pub fn write(&self, path: &Path) -> Result<(), Error> {
        let mut sorted = self.clone();
        sorted.unmoved.sort();
        sorted.unmoved.dedup();
        dx_atomic_fs::json::write_json(path, &sorted).map_err(|error| Error::new(error.to_string()))
    }
}

#[inline]
#[must_use]
pub fn without_login(url: &str) -> String {
    let Some((scheme, rest)) = url.split_once("://") else {
        return url.to_owned();
    };
    let (host, path) = rest.split_once('/').unwrap_or((rest, ""));
    let host = host.rsplit_once('@').map_or(host, |(_, host)| host);
    format!("{scheme}://{host}/{path}")
}

fn parse(args: &[String]) -> Result<(Request, PathBuf), Error> {
    let mut files = Vec::new();
    let (mut root, mut out) = (None, None);
    let mut items = args.iter();
    while let Some(arg) = items.next() {
        let value = items
            .next()
            .ok_or_else(|| Error::new(format!("{arg} needs a value\n{USAGE}")))?;
        match arg.as_str() {
            "--file" => files.push(value.clone()),
            "--root" => root = Some(absolute(arg, value)?),
            "--out" => out = Some(absolute(arg, value)?),
            _ => return Err(Error::new(format!("unknown argument {arg}\n{USAGE}"))),
        }
    }
    let missing = |flag: &str| Error::new(format!("{flag} is missing\n{USAGE}"));
    if files.is_empty() {
        return Err(missing("--file"));
    }
    Ok((
        Request {
            files,
            root: root.ok_or_else(|| missing("--root"))?,
        },
        out.ok_or_else(|| missing("--out"))?,
    ))
}

fn absolute(flag: &str, value: &str) -> Result<PathBuf, Error> {
    let path = PathBuf::from(value);
    if path.is_absolute() {
        Ok(path)
    } else {
        Err(Error::new(format!(
            "{flag} {value} is not absolute\n{USAGE}"
        )))
    }
}

#[must_use]
#[inline]
pub fn run_process(
    name: &str,
    args: &[String],
    adapter: impl FnOnce(&Request) -> Result<Imported, Error>,
) -> i32 {
    let (request, out) = match parse(args) {
        Ok(parsed) => parsed,
        Err(error) => {
            stdio::eprint_line(format_args!("{name}: {error}"));
            return 2;
        }
    };
    match adapter(&request).and_then(|imported| imported.write(&out)) {
        Ok(()) => 0,
        Err(error) => {
            stdio::eprint_line(format_args!("{name}: {error}"));
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Error, Imported, Unmoved, run_process};
    use dx_test_scratch::tempdir;
    use std::path::Path;

    fn unmoved(file: &str, line: Option<u32>) -> Unmoved {
        Unmoved {
            file: file.to_owned(),
            line,
            next: "add it by hand".to_owned(),
            what: "a plugin".to_owned(),
        }
    }

    fn args(root: &Path, more: &[&str]) -> Vec<String> {
        let out = root.join("out.json");
        [
            "--root",
            root.to_str().unwrap(),
            "--out",
            out.to_str().unwrap(),
        ]
        .iter()
        .chain(more)
        .map(|arg| (*arg).to_owned())
        .collect()
    }

    #[test]
    fn the_result_is_written_sorted_and_reads_back() {
        let dir = tempdir("dx-import-");
        let given = args(dir.path(), &["--file", "b.xml", "--file", "a/b.xml"]);
        let code = run_process("demo_import", &given, |request| {
            assert_eq!(request.files, ["b.xml", "a/b.xml"]);
            assert_eq!(request.root, dir.path());
            Ok(Imported {
                manifest: "x = 1\n".to_owned(),
                unmoved: vec![unmoved("b.xml", Some(3)), unmoved("a/b.xml", None)],
                ..Imported::default()
            })
        });
        assert_eq!(code, 0i32);
        let read = Imported::read(&dir.path().join("out.json")).unwrap();
        assert_eq!(read.manifest, "x = 1\n");
        assert_eq!(
            read.unmoved
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>(),
            [
                "a/b.xml: a plugin; add it by hand",
                "b.xml:3: a plugin; add it by hand"
            ]
        );
    }

    #[test]
    fn bad_arguments_exit_2_and_a_failed_import_exits_1() {
        let dir = tempdir("dx-import-bad-");
        let root = dir.path();
        for (more, code) in [
            (&[][..], 2i32),
            (&["--file"][..], 2i32),
            (&["--nope", "x"][..], 2i32),
            (&["--file", "a", "--root", "rel"][..], 2i32),
            (&["--file", "a"][..], 1i32),
        ] {
            let ran = run_process("demo_import", &args(root, more), |_| {
                Err(Error::new("no such parent"))
            });
            assert_eq!(ran, code, "{more:?}");
        }
        let _unread = Imported::read(&root.join("out.json")).unwrap_err();
    }
}
