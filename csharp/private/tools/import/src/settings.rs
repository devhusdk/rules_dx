use alloc::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use dx_import::code::Left;
use dx_import::{Attribute, AttributeValue, Attributes, Rules};
use dx_lock::Error;

use crate::evaluate::Evaluation;
use crate::files::{Embedded, RESX, copied, embedded, usings};
use crate::xml::Element;
use crate::{folder, joined, key, read_if_there};

const ALWAYS_DEFINED: [&str; 3] = ["DEBUG", "RELEASE", "TRACE"];
const KINDS: [&str; 4] = ["test", "binary", "library", "bench"];
const NAMED_KINDS: usize = 3;
const NUNIT: &str = "nunit";
const SHOWN: usize = 3;
const USING_FILES: [&str; 2] = ["GlobalUsings.cs", "ImplicitUsings.cs"];
const XUNIT: [(&str, &str); 2] = [("xunit.v3", "xunit"), ("xunit", "xunit_v2")];
const NEWEST: [&str; 4] = ["", "default", "latest", "latestmajor"];

pub(crate) const MSTEST: [&str; 2] = ["mstest", "mstest.testframework"];

#[derive(Default)]
pub(crate) struct Settings {
    attributes: BTreeMap<String, Vec<(String, Vec<Attribute>)>>,
    manual: BTreeMap<(String, &'static str), Vec<String>>,
    usings: BTreeMap<String, BTreeSet<String>>,
}

pub(crate) struct Finished {
    pub(crate) attributes: Attributes,
    pub(crate) extra: BTreeMap<String, String>,
    pub(crate) left: Vec<(String, Left)>,
}

fn is_csharp(file: &str) -> bool {
    file.rsplit_once('.')
        .is_some_and(|(_, extension)| extension.eq_ignore_ascii_case("csproj"))
}

fn on(text: &str) -> bool {
    text.eq_ignore_ascii_case("true") || text.eq_ignore_ascii_case("enable")
}

fn frameworks(evaluation: &Evaluation) -> BTreeSet<&'static str> {
    let has = |name: &str| {
        evaluation
            .items
            .packages
            .iter()
            .any(|package| key(&package.identity) == name)
    };
    let xunit = XUNIT.iter().find(|(package, _)| has(package));
    has(NUNIT)
        .then_some(NUNIT)
        .into_iter()
        .chain(xunit.map(|&(_, runner)| runner))
        .collect()
}

fn runner(chosen: &Evaluation, all: &[Evaluation]) -> Option<&'static str> {
    let every: BTreeSet<&str> = all.iter().flat_map(frameworks).collect();
    let mut here = frameworks(chosen).into_iter();
    here.next()
        .filter(|_| here.next().is_none() && every.contains(NUNIT) && every.len() > 1)
}

fn attributes(
    is_csharp: bool,
    chosen: &Evaluation,
    all: &[Evaluation],
    content: Vec<String>,
    resources: Vec<String>,
) -> Vec<Attribute> {
    let properties = &chosen.properties;
    let language = if is_csharp { "csharp" } else { "fsharp" };
    let kinds = |count: usize| -> Vec<String> {
        KINDS
            .iter()
            .take(count)
            .map(|kind| format!("{language}_{kind}"))
            .collect()
    };
    let every = |name: &str, value| Attribute {
        name: name.to_owned(),
        on: Rules::Every(kinds(KINDS.len())),
        value,
    };
    let one = |name: &str, value| Attribute {
        name: name.to_owned(),
        on: Rules::FirstAlone(kinds(NAMED_KINDS)),
        value,
    };
    let mut defines: Vec<String> = Vec::new();
    for define in properties.define_constants.split([';', ',', ' ']) {
        if !define.is_empty()
            && !ALWAYS_DEFINED.contains(&define)
            && !defines.iter().any(|seen| seen == define)
        {
            defines.push(define.to_owned());
        }
    }
    let version = properties.lang_version.to_ascii_lowercase();
    let is_newest = NEWEST.contains(&version.as_str())
        || version.trim_end_matches(".0")
            == properties.max_supported_lang_version.trim_end_matches(".0");
    let nullable = properties.nullable.to_ascii_lowercase();
    let mut found = Vec::new();
    if !properties.assembly_name.is_empty() {
        found.push(one(
            "out",
            AttributeValue::Text(properties.assembly_name.clone()),
        ));
    }
    if is_csharp && on(&properties.allow_unsafe_blocks) {
        found.push(every("allow_unsafe_blocks", AttributeValue::Flag(true)));
    }
    if !defines.is_empty() {
        found.push(every("defines", AttributeValue::Names(defines)));
    }
    if !is_newest {
        found.push(every("langversion", AttributeValue::Text(version)));
    }
    if is_csharp && nullable != "enable" {
        let value = if nullable.is_empty() {
            "disable".to_owned()
        } else {
            nullable
        };
        found.push(every("nullable", AttributeValue::Text(value)));
    }
    if let Some(runner) = runner(chosen, all) {
        found.push(Attribute {
            name: "runner".to_owned(),
            on: Rules::FirstAlone(kinds(1)),
            value: AttributeValue::Text(runner.to_owned()),
        });
    }
    if !content.is_empty() {
        found.push(one("content_files", AttributeValue::Names(content)));
    }
    if resources.iter().any(|path| key(path).ends_with(RESX)) {
        found.push(one(
            "root_namespace",
            AttributeValue::Text(properties.root_namespace.clone()),
        ));
    }
    if !resources.is_empty() {
        found.push(one("resources", AttributeValue::Names(resources)));
    }
    found
}

fn chosen<'all>(framework: &str, all: &'all [Evaluation]) -> Option<&'all Evaluation> {
    let asked = |evaluation: &&Evaluation| {
        evaluation
            .properties
            .target_framework
            .split('-')
            .next()
            .is_some_and(|name| name.eq_ignore_ascii_case(framework))
    };
    all.iter().find(asked).or_else(|| all.first())
}

fn some(files: &[String]) -> String {
    let shown: Vec<&str> = files.iter().take(SHOWN).map(String::as_str).collect();
    let others = files.len().saturating_sub(shown.len());
    if others == 0 {
        shown.join(", ")
    } else {
        format!("{} and {others} more", shown.join(", "))
    }
}

fn using_file(
    root: &Path,
    dir: &str,
    lines: &BTreeSet<String>,
) -> Result<Option<(String, String)>, Error> {
    let mut missing: Vec<&str> = lines.iter().map(String::as_str).collect();
    let mut free = None;
    for name in USING_FILES {
        let file = joined(dir, name);
        if let Some(text) = read_if_there(root, &file)? {
            missing.retain(|line| !text.lines().any(|written| written.trim() == *line));
        } else {
            free = free.or(Some(file));
        }
    }
    missing.sort_by_key(|line| using_order(line));
    if missing.is_empty() {
        return Ok(None);
    }
    missing.push("");
    Ok(free.map(|file| (file, missing.join("\n"))))
}

fn using_order(line: &str) -> (bool, bool, bool, &str) {
    let name = line
        .trim_start_matches("global using ")
        .trim_end_matches(';');
    let is_system = name == "System" || name.starts_with("System.");
    (
        name.contains('='),
        name.starts_with("static "),
        !is_system,
        name,
    )
}

impl Settings {
    pub(crate) fn project(
        &mut self,
        root: &Path,
        file: &str,
        framework: &str,
        all: &[Evaluation],
        elements: &[Element],
    ) {
        let Some(chosen) = chosen(framework, all) else {
            return;
        };
        let is_csharp = is_csharp(file);
        let dir = folder(file);
        let project = root.join(dir);
        let content = copied(&project, &chosen.items);
        let Embedded { resources, unnamed } = embedded(&project, chosen);
        self.attributes.entry(dir.to_owned()).or_default().push((
            file.to_owned(),
            attributes(is_csharp, chosen, all, content.kept, resources),
        ));
        if is_csharp {
            self.usings
                .entry(dir.to_owned())
                .or_default()
                .extend(usings(&chosen.items.usings));
        }
        if !content.elsewhere.is_empty() {
            self.manual(
                file,
                &format!(
                    "the files {}, which it copies beside the program from another folder or under another name",
                    some(&content.elsewhere)
                ),
                "list them in `content_files` of the BUILD target",
            );
        }
        if !unnamed.is_empty() {
            self.manual(
                file,
                &format!("the embedded files {}", some(&unnamed)),
                "list them in `resources` of the BUILD target, where each name starts with the assembly name",
            );
        }
        if !on(&chosen.properties.treat_warnings_as_errors) {
            self.manual(
                file,
                "compiler warnings, which fail the build here",
                "fix them, or set `warnings_as_errors = False` on the BUILD target",
            );
        }
        for element in elements {
            self.element(file, element);
        }
    }

    fn element(&mut self, file: &str, element: &Element) {
        let kind = element.path.strip_prefix("project/itemgroup/");
        let (included, removed) = (element.attribute("include"), element.attribute("remove"));
        match kind {
            Some("compile") if !removed.is_empty() => self.manual(
                file,
                &format!("the files that <Compile Remove=\"{removed}\"> leaves out"),
                "take them out of `srcs` of the BUILD target",
            ),
            Some("compile") if included.starts_with("..") => self.manual(
                file,
                &format!(
                    "the files of <Compile Include=\"{included}\">, which are in another folder"
                ),
                "make a library target of them and list it in `deps`",
            ),
            _ => {}
        }
    }

    pub(crate) fn manual(&mut self, file: &str, what: &str, next: &'static str) {
        let files = self.manual.entry((what.to_owned(), next)).or_default();
        if files.last().is_none_or(|last| last != file) {
            files.push(file.to_owned());
        }
    }

    pub(crate) fn finished(mut self, root: &Path) -> Result<Finished, Error> {
        let mut found = Attributes::new();
        for (dir, mut projects) in core::mem::take(&mut self.attributes) {
            match projects.pop() {
                Some((_, attributes)) if projects.is_empty() => {
                    if !attributes.is_empty() {
                        let _new = found.insert(dir, attributes);
                    }
                }
                Some((file, _)) => self.manual(
                    &file,
                    "its compiler settings, because the folder has more than one project",
                    "set `defines`, `langversion` and `out` on the BUILD targets",
                ),
                None => {}
            }
        }
        let left = self
            .manual
            .into_iter()
            .filter_map(|((what, next), files)| {
                let others = files.len().saturating_sub(1);
                let what = match others {
                    0 => what,
                    1 => format!("{what} (1 more project has the same)"),
                    many => format!("{what} ({many} more projects have the same)"),
                };
                Some((
                    files.into_iter().next()?,
                    Left {
                        line: None,
                        next: next.to_owned(),
                        what,
                    },
                ))
            })
            .collect();
        let mut extra = BTreeMap::new();
        for (dir, lines) in self.usings {
            if let Some((file, text)) = using_file(root, &dir, &lines)? {
                let _new = extra.insert(file, text);
            }
        }
        Ok(Finished {
            attributes: found,
            extra,
            left,
        })
    }
}
