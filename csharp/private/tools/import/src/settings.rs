use alloc::collections::BTreeMap;

use dx_import::code::Left;
use dx_import::{Attribute, AttributeValue, Attributes, Rules};

use crate::evaluate::{Evaluation, Properties};
use crate::folder;
use crate::xml::Element;

const ALWAYS_DEFINED: [&str; 3] = ["DEBUG", "RELEASE", "TRACE"];
const KINDS: [&str; 4] = [
    "csharp_test",
    "csharp_binary",
    "csharp_library",
    "csharp_bench",
];
const NAMED_KINDS: usize = 3;
const NEWEST: [&str; 4] = ["", "default", "latest", "latestmajor"];

pub(crate) const MSTEST: [&str; 2] = ["mstest", "mstest.testframework"];

#[derive(Default)]
pub(crate) struct Settings {
    attributes: BTreeMap<String, Vec<(String, Vec<Attribute>)>>,
    manual: BTreeMap<(String, &'static str), Vec<String>>,
}

pub(crate) fn is_csharp(file: &str) -> bool {
    file.rsplit_once('.')
        .is_some_and(|(_, extension)| extension.eq_ignore_ascii_case("csproj"))
}

fn on(text: &str) -> bool {
    text.eq_ignore_ascii_case("true") || text.eq_ignore_ascii_case("enable")
}

fn names(kinds: &[&str]) -> Vec<String> {
    kinds.iter().map(|&kind| kind.to_owned()).collect()
}

fn attributes(properties: &Properties) -> Vec<Attribute> {
    let every = |name: &str, value| Attribute {
        name: name.to_owned(),
        on: Rules::Every(names(&KINDS)),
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
        || version.trim_end_matches(".0") == properties.max_supported_lang_version.trim_end_matches(".0");
    let nullable = properties.nullable.to_ascii_lowercase();
    let mut found = Vec::new();
    if !properties.assembly_name.is_empty() {
        found.push(Attribute {
            name: "out".to_owned(),
            on: Rules::FirstAlone(names(KINDS.get(..NAMED_KINDS).unwrap_or(&KINDS))),
            value: AttributeValue::Text(properties.assembly_name.clone()),
        });
    }
    if on(&properties.allow_unsafe_blocks) {
        found.push(every("allow_unsafe_blocks", AttributeValue::Flag(true)));
    }
    if !defines.is_empty() {
        found.push(every("defines", AttributeValue::Names(defines)));
    }
    if !is_newest {
        found.push(every("langversion", AttributeValue::Text(version)));
    }
    if nullable != "enable" {
        let value = if nullable.is_empty() {
            "disable".to_owned()
        } else {
            nullable
        };
        found.push(every("nullable", AttributeValue::Text(value)));
    }
    found
}

fn chosen<'all>(framework: &str, all: &'all [Evaluation]) -> Option<&'all Properties> {
    let asked = |evaluation: &&Evaluation| {
        evaluation
            .properties
            .target_framework
            .split('-')
            .next()
            .is_some_and(|name| name.eq_ignore_ascii_case(framework))
    };
    all.iter()
        .find(asked)
        .or_else(|| all.first())
        .map(|evaluation| &evaluation.properties)
}

impl Settings {
    pub(crate) fn project(
        &mut self,
        file: &str,
        framework: &str,
        all: &[Evaluation],
        elements: &[Element],
    ) {
        let Some(properties) = chosen(framework, all) else {
            return;
        };
        self.attributes
            .entry(folder(file).to_owned())
            .or_default()
            .push((file.to_owned(), attributes(properties)));
        if on(&properties.implicit_usings) {
            self.manual(
                file,
                "<ImplicitUsings>",
                "write the `global using` lines that the .NET SDK adds in a C# file of the project",
            );
        }
        if !on(&properties.treat_warnings_as_errors) {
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
                &format!("the files of <Compile Include=\"{included}\">, which are in another folder"),
                "make a `csharp_library` of them and list it in `deps`",
            ),
            Some("using") if !included.is_empty() => self.manual(
                file,
                &format!("<Using Include=\"{included}\">"),
                "write it as a `global using` line in a source file of the project",
            ),
            Some("embeddedresource") if !included.is_empty() => self.manual(
                file,
                &format!("the embedded files {included}"),
                "list them in `resources` of the BUILD target",
            ),
            Some(
                "none/copytooutputdirectory"
                | "content/copytooutputdirectory"
                | "none"
                | "content",
            ) if element.path.ends_with("copytooutputdirectory")
                || !element.attribute("copytooutputdirectory").is_empty() =>
            {
                self.manual(
                    file,
                    "files that it copies beside the program",
                    "list them in `data` of the BUILD target, and open them by their path from the workspace root",
                );
            }
            _ => {}
        }
    }

    pub(crate) fn manual(&mut self, file: &str, what: &str, next: &'static str) {
        let files = self.manual.entry((what.to_owned(), next)).or_default();
        if files.last().is_none_or(|last| last != file) {
            files.push(file.to_owned());
        }
    }

    pub(crate) fn finished(mut self) -> (Attributes, Vec<(String, Left)>) {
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
        (found, left)
    }
}
