use std::fs;
use std::io::{ErrorKind, Write};
use std::path::Path;

use dx_exec_core::common::emit_started;
use dx_import::{Attribute, AttributeValue, Attributes, Rules};
use dx_module_bazel::{Call, ModuleFile, NewAttribute, starlark_string};
use dx_output::{FileWrite, OutputMode};
use dx_plan::args::Invocation;

use crate::import::Done;

const BUILD_FILES: [&str; 2] = ["BUILD.bazel", "BUILD"];

#[must_use]
pub fn execute_attributes(
    invocation: &Invocation,
    root: &Path,
    attributes: &Attributes,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> i32 {
    if invocation.output == OutputMode::Json
        && let Err(exit) = emit_started(invocation, out)
    {
        return exit;
    }
    let mut done = Done::default();
    for (folder, wanted) in attributes {
        match add(root, folder, wanted) {
            Ok(file) => done
                .wrote
                .extend(file.map(|file| (file, FileWrite::Modify))),
            Err(detail) => done.failures.push(detail),
        }
    }
    done.report(invocation, out, err)
}

fn add(root: &Path, folder: &str, wanted: &[Attribute]) -> Result<Option<String>, String> {
    let Some((file, text)) = build_file(root, folder)? else {
        return Ok(None);
    };
    let failed = |error: String| format!("{file}: {error}");
    let build = ModuleFile::parse_build(&text).map_err(|error| failed(error.to_string()))?;
    let added: Vec<NewAttribute> = wanted
        .iter()
        .flat_map(|attribute| absent(&build, attribute))
        .collect();
    if added.is_empty() {
        return Ok(None);
    }
    let edited = build
        .add_attributes(&added)
        .map_err(|error| failed(error.to_string()))?;
    dx_atomic_fs::write_atomic(&root.join(&file), edited.as_bytes())
        .map_err(|error| failed(error.to_string()))?;
    Ok(Some(file))
}

fn build_file(root: &Path, folder: &str) -> Result<Option<(String, String)>, String> {
    for name in BUILD_FILES {
        let file = if folder.is_empty() {
            name.to_owned()
        } else {
            format!("{folder}/{name}")
        };
        match fs::read_to_string(root.join(&file)) {
            Ok(text) => return Ok(Some((file, text))),
            Err(error) if error.kind() == ErrorKind::NotFound => {}
            Err(error) => return Err(format!("{file}: {error}")),
        }
    }
    Ok(None)
}

fn absent(build: &ModuleFile, attribute: &Attribute) -> Vec<NewAttribute> {
    let rules: Vec<&Call> = match &attribute.on {
        Rules::Every(kinds) => kinds
            .iter()
            .flat_map(|kind| build.calls_named(kind))
            .collect(),
        Rules::FirstAlone(kinds) => kinds
            .iter()
            .find_map(|kind| {
                let mut found = build.calls_named(kind);
                found.next().filter(|_| found.next().is_none())
            })
            .into_iter()
            .collect(),
    };
    rules
        .into_iter()
        .filter(|rule| rule.arg(&attribute.name).is_none())
        .map(|rule| NewAttribute {
            line: rule.line,
            name: attribute.name.clone(),
            text: starlark(&attribute.value),
        })
        .collect()
}

fn starlark(value: &AttributeValue) -> String {
    match value {
        AttributeValue::Flag(true) => "True".to_owned(),
        AttributeValue::Flag(false) => "False".to_owned(),
        AttributeValue::Text(text) => starlark_string(text),
        AttributeValue::Names(names) => match names.as_slice() {
            [] => "[]".to_owned(),
            [name] => format!("[{}]", starlark_string(name)),
            many => {
                let quoted: Vec<String> = many.iter().map(|name| starlark_string(name)).collect();
                format!("[\n        {},\n    ]", quoted.join(",\n        "))
            }
        },
    }
}

#[cfg(test)]
mod tests {
    use super::{Attribute, AttributeValue, Attributes, Rules, execute_attributes};
    use crate::test_support::{events_of_kind, invocation, json_events};
    use dx_test_scratch::{TempDir, tempdir, write};
    use std::fs;

    const LIBRARY: &str = "app_library";
    const TEST: &str = "app_test";

    fn attribute(name: &str, on: Rules, value: AttributeValue) -> Attribute {
        Attribute {
            name: name.to_owned(),
            on,
            value,
        }
    }

    fn kinds() -> Vec<String> {
        [TEST, LIBRARY].map(str::to_owned).into()
    }

    fn run(dir: &TempDir, wanted: Vec<Attribute>) -> (i32, String) {
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let code = execute_attributes(
            &invocation(&["init", "--apply", "--output=json"]),
            dir.path(),
            &Attributes::from([("app".to_owned(), wanted)]),
            &mut out,
            &mut err,
        );
        (code, String::from_utf8(out).expect("utf8"))
    }

    #[test]
    fn a_setting_fills_only_the_rules_that_lack_it() {
        let dir = tempdir("dx-attributes-1-");
        write(
            dir.path(),
"app/BUILD.bazel",
            "app_library(\n    name = \"app\",\n    defines = [\"KEPT\"],\n)\n\napp_test(\n    name = \"app_test\",\n)\n",
        ).expect("write");
        let (code, out) = run(
            &dir,
            vec![
                attribute(
                    "defines",
                    Rules::Every(kinds()),
                    AttributeValue::Names(vec!["A".to_owned(), "B".to_owned()]),
                ),
                attribute("unsafe", Rules::Every(kinds()), AttributeValue::Flag(true)),
                attribute(
                    "out",
                    Rules::FirstAlone(kinds()),
                    AttributeValue::Text("App.Tests".to_owned()),
                ),
            ],
        );
        assert_eq!(code, 0);
        assert_eq!(
            fs::read_to_string(dir.path().join("app/BUILD.bazel")).expect("read"),
            "app_library(\n    name = \"app\",\n    defines = [\"KEPT\"],\n    unsafe = True,\n)\n\napp_test(\n    name = \"app_test\",\n    out = \"App.Tests\",\n    defines = [\n        \"A\",\n        \"B\",\n    ],\n    unsafe = True,\n)\n"
        );
        let events = json_events(&out);
        assert_eq!(events_of_kind(&events, "change").len(), 1);
    }

    #[test]
    fn a_name_goes_to_the_first_kind_with_one_rule() {
        let dir = tempdir("dx-attributes-2-");
        write(
            dir.path(),
"app/BUILD",
            "app_library(\n    name = \"app\",\n)\n\napp_test(\n    name = \"a\",\n)\n\napp_test(\n    name = \"b\",\n)\n",
        ).expect("write");
        let (code, _) = run(
            &dir,
            vec![attribute(
                "out",
                Rules::FirstAlone(kinds()),
                AttributeValue::Text("App".to_owned()),
            )],
        );
        assert_eq!(code, 0);
        assert_eq!(
            fs::read_to_string(dir.path().join("app/BUILD")).expect("read"),
            "app_library(\n    name = \"app\",\n    out = \"App\",\n)\n\napp_test(\n    name = \"a\",\n)\n\napp_test(\n    name = \"b\",\n)\n"
        );
    }

    #[test]
    fn a_folder_without_a_build_file_is_left_alone_and_a_broken_one_fails() {
        let wanted = || {
            vec![attribute(
                "unsafe",
                Rules::Every(kinds()),
                AttributeValue::Flag(true),
            )]
        };
        let dir = tempdir("dx-attributes-3-");
        assert_eq!(run(&dir, wanted()).0, 0);
        write(dir.path(), "app/BUILD.bazel", "app_library(\n").expect("write");
        let (code, out) = run(&dir, wanted());
        assert_eq!(code, 1);
        assert!(out.contains("app/BUILD.bazel"));
    }
}
