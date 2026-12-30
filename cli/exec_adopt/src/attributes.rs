use std::fs;
use std::io::{ErrorKind, Write};
use std::path::Path;

use dx_exec_core::common::emit_started;
use dx_import::{Attribute, AttributeValue, Attributes, Rules};
use dx_module_bazel::{Call, ModuleFile, NewAttribute, Value, starlark_string};
use dx_output::{FileWrite, OutputMode};
use dx_path::bazel_package::package_file;
use dx_plan::args::Invocation;

use crate::import::Done;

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
        let added = reachable(root, folder, wanted, &mut done.notes)
            .and_then(|wanted| labelled(root, folder, wanted))
            .and_then(|(wanted, exports)| {
                let mut files = spread(root, folder, wanted, attributes)?;
                for (package, name) in exports {
                    files.extend(export(root, &package, &name)?);
                }
                Ok(files)
            });
        match added {
            Ok(files) => done
                .wrote
                .extend(files.into_iter().map(|file| (file, FileWrite::Modify))),
            Err(detail) => done.failures.push(detail),
        }
    }
    done.report(invocation, out, err)
}

fn reachable(
    root: &Path,
    folder: &str,
    wanted: &[Attribute],
    notes: &mut Vec<String>,
) -> Result<Vec<Attribute>, String> {
    let mut found = Vec::new();
    for attribute in wanted {
        let mut attribute = attribute.clone();
        if let AttributeValue::Names(names) = &mut attribute.value {
            let mut kept = Vec::new();
            for name in names.drain(..) {
                if let Some(package) = package_below(root, folder, &name)? {
                    notes.push(format!(
                        "{folder}/{name}: {package} makes its folder a package; export the file there and list its label in `{}` of the target in {folder}",
                        attribute.name
                    ));
                } else {
                    kept.push(name);
                }
            }
            if kept.is_empty() {
                continue;
            }
            *names = kept;
        }
        found.push(attribute);
    }
    Ok(found)
}

type Exports = Vec<(String, String)>;

fn labelled(
    root: &Path,
    folder: &str,
    wanted: Vec<Attribute>,
) -> Result<(Vec<Attribute>, Exports), String> {
    let mut exports = Vec::new();
    let mut found = Vec::new();
    for mut attribute in wanted {
        if attribute.is_file
            && let AttributeValue::Text(path) = &attribute.value
        {
            let (package, name) = owning_package(root, path)?;
            let is_missing = is_missing(root, folder, &attribute)?;
            attribute.value = AttributeValue::Text(if package == folder {
                name
            } else {
                let label = format!("//{package}:{name}");
                if is_missing {
                    exports.push((package, name));
                }
                label
            });
        }
        found.push(attribute);
    }
    Ok((found, exports))
}

fn is_missing(root: &Path, folder: &str, attribute: &Attribute) -> Result<bool, String> {
    let Some((file, text)) = build_file(root, folder)? else {
        return Ok(false);
    };
    let build = ModuleFile::parse_build(&text).map_err(|error| format!("{file}: {error}"))?;
    Ok(!absent(&build, attribute).is_empty())
}

fn owning_package(root: &Path, path: &str) -> Result<(String, String), String> {
    for (at, _) in path.rmatch_indices('/') {
        let (package, name) = path.split_at(at);
        if build_file(root, package)?.is_some() {
            return Ok((package.to_owned(), name.trim_start_matches('/').to_owned()));
        }
    }
    Ok((String::new(), path.to_owned()))
}

fn export(root: &Path, package: &str, name: &str) -> Result<Option<String>, String> {
    let Some((file, text)) = build_file(root, package)? else {
        return Err(format!(
            "{name}: {package:?} has no BUILD file to export it from"
        ));
    };
    let build = ModuleFile::parse_build(&text).map_err(|error| format!("{file}: {error}"))?;
    let is_exported = build.calls_named("exports_files").any(|call| {
        matches!(
            call.positional.first(),
            Some(Value::List(files))
                if files.iter().any(|one| matches!(one, Value::Str(one) if one.value == name))
        )
    });
    if is_exported {
        return Ok(None);
    }
    let eol = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let gap = if text.ends_with('\n') { eol } else { "" };
    let edited = format!("{text}{gap}exports_files([{}]){eol}", starlark_string(name));
    dx_atomic_fs::write_user_file(&root.join(&file), edited.as_bytes())
        .map_err(|error| format!("{file}: {error}"))?;
    Ok(Some(file))
}

fn package_below(root: &Path, folder: &str, name: &str) -> Result<Option<String>, String> {
    let dirs = name.match_indices('/').filter_map(|(at, _)| name.get(..at));
    for dir in dirs {
        let below = if folder.is_empty() {
            dir.to_owned()
        } else {
            format!("{folder}/{dir}")
        };
        if let Some((file, _)) = build_file(root, &below)? {
            return Ok(Some(file));
        }
    }
    Ok(None)
}

fn spread(
    root: &Path,
    folder: &str,
    wanted: Vec<Attribute>,
    all: &Attributes,
) -> Result<Vec<String>, String> {
    let mut files: Vec<String> = add(root, folder, &wanted)?.into_iter().collect();
    let below: Vec<Attribute> = wanted
        .into_iter()
        .filter(|attribute| matches!(attribute.on, Rules::Below(_)))
        .collect();
    if below.is_empty() {
        return Ok(files);
    }
    let mut pending = subfolders(root, folder)?;
    while let Some(next) = pending.pop() {
        if all.contains_key(&next) {
            continue;
        }
        files.extend(add(root, &next, &below)?);
        pending.extend(subfolders(root, &next)?);
    }
    files.sort();
    Ok(files)
}

fn subfolders(root: &Path, folder: &str) -> Result<Vec<String>, String> {
    let failed = |error: std::io::Error| format!("{folder}: {error}");
    let entries = match fs::read_dir(root.join(folder)) {
        Ok(entries) => entries,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(failed(error)),
    };
    let mut found = Vec::new();
    for entry in entries {
        let entry = entry.map_err(failed)?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if !name.starts_with('.') && entry.file_type().map_err(failed)?.is_dir() {
            found.push(if folder.is_empty() {
                name
            } else {
                format!("{folder}/{name}")
            });
        }
    }
    Ok(found)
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
    dx_atomic_fs::write_user_file(&root.join(&file), edited.as_bytes())
        .map_err(|error| failed(error.to_string()))?;
    Ok(Some(file))
}

fn build_file(root: &Path, folder: &str) -> Result<Option<(String, String)>, String> {
    let Some(name) =
        package_file(&root.join(folder)).map_err(|error| format!("{folder}: {error}"))?
    else {
        return Ok(None);
    };
    let file = if folder.is_empty() {
        name.to_owned()
    } else {
        format!("{folder}/{name}")
    };
    let text = fs::read_to_string(root.join(&file)).map_err(|error| format!("{file}: {error}"))?;
    Ok(Some((file, text)))
}

fn absent(build: &ModuleFile, attribute: &Attribute) -> Vec<NewAttribute> {
    let rules: Vec<&Call> = match &attribute.on {
        Rules::Below(kinds) | Rules::Every(kinds) => kinds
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
        AttributeValue::Dict(entries) => {
            let lines: Vec<String> = entries
                .iter()
                .map(|(key, text)| {
                    format!(
                        "        {}: {},\n",
                        starlark_string(key),
                        starlark_string(text)
                    )
                })
                .collect();
            format!("{{\n{}    }}", lines.concat())
        }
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
    use super::{Attribute, AttributeValue, Attributes, Rules, build_file, execute_attributes};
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
            is_file: false,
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
    fn a_build_directory_is_not_a_build_file() {
        let dir = tempdir("dx-adopt-attributes-");
        fs::create_dir_all(dir.path().join("app/build")).expect("mkdir");
        fs::create_dir_all(dir.path().join("lib/BUILD")).expect("mkdir");
        for folder in ["app", "lib"] {
            assert_eq!(build_file(dir.path(), folder).expect("read"), None);
        }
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
    fn a_file_setting_names_the_file_by_label_and_exports_it_once() {
        let dir = tempdir("dx-attributes-file-");
        let library = "app_library(\n    name = \"app\",\n)\n";
        for (file, text) in [
            ("BUILD.bazel", "exports_files([\"old.key\"])\n"),
            ("app/BUILD.bazel", library),
            ("lib/BUILD.bazel", library),
        ] {
            write(dir.path(), file, text).expect("write");
        }
        let file = |folder: &str, path: &str| {
            let mut wanted = attribute(
                "keyfile",
                Rules::Every(kinds()),
                AttributeValue::Text(path.to_owned()),
            );
            wanted.is_file = true;
            (folder.to_owned(), vec![wanted])
        };
        for (folder, path, label) in [
            ("app", "app/keys/own.key", "keys/own.key"),
            ("lib", "all.key", "//:all.key"),
        ] {
            let (mut out, mut err) = (Vec::new(), Vec::new());
            let wanted = Attributes::from([file(folder, path)]);
            for _ in 0..2 {
                let code = execute_attributes(
                    &invocation(&["init", "--apply", "--output=json"]),
                    dir.path(),
                    &wanted,
                    &mut out,
                    &mut err,
                );
                assert_eq!(code, 0);
            }
            assert_eq!(
                fs::read_to_string(dir.path().join(folder).join("BUILD.bazel")).expect("read"),
                format!("app_library(\n    name = \"app\",\n    keyfile = \"{label}\",\n)\n")
            );
        }
        assert_eq!(
            fs::read_to_string(dir.path().join("BUILD.bazel")).expect("read"),
            "exports_files([\"old.key\"])\n\nexports_files([\"all.key\"])\n"
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_symlinked_build_file_stays_a_symlink() {
        let dir = tempdir("dx-attributes-link-");
        write(
            dir.path(),
            "shared/app.bazel",
            "app_library(\n    name = \"app\",\n)\n",
        )
        .expect("write");
        fs::create_dir_all(dir.path().join("app")).expect("mkdir");
        let link = dir.path().join("app/BUILD.bazel");
        std::os::unix::fs::symlink("../shared/app.bazel", &link).expect("link");
        let flag = attribute("unsafe", Rules::Every(kinds()), AttributeValue::Flag(true));
        assert_eq!(run(&dir, vec![flag]).0, 0);
        assert!(fs::symlink_metadata(&link).expect("meta").is_symlink());
        assert!(
            fs::read_to_string(dir.path().join("shared/app.bazel"))
                .expect("read")
                .contains("unsafe = True")
        );
    }

    #[test]
    fn a_setting_below_a_folder_stops_at_folders_with_their_own() {
        let dir = tempdir("dx-attributes-below-");
        let empty = "app_test(\n    name = \"app_test\",\n)\n";
        for file in [
            "app/src/deep/BUILD.bazel",
            "app/other/BUILD.bazel",
            "app/.hidden/BUILD.bazel",
        ] {
            write(dir.path(), file, empty).expect("write");
        }
        let env = [("ZONE".to_owned(), "north".to_owned())].into();
        let mut out = Vec::new();
        let code = execute_attributes(
            &invocation(&["init", "--apply", "--output=json"]),
            dir.path(),
            &Attributes::from([
                (
                    "app".to_owned(),
                    vec![attribute(
                        "env",
                        Rules::Below(kinds()),
                        AttributeValue::Dict(env),
                    )],
                ),
                ("app/other".to_owned(), Vec::new()),
            ]),
            &mut out,
            &mut Vec::new(),
        );
        assert_eq!(code, 0);
        let read = |file: &str| fs::read_to_string(dir.path().join(file)).expect("read");
        assert_eq!(
            read("app/src/deep/BUILD.bazel"),
            "app_test(\n    name = \"app_test\",\n    env = {\n        \"ZONE\": \"north\",\n    },\n)\n"
        );
        assert_eq!(read("app/other/BUILD.bazel"), empty);
        assert_eq!(read("app/.hidden/BUILD.bazel"), empty);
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
    fn a_file_of_a_package_below_is_left_to_the_person() {
        let dir = tempdir("dx-attributes-4-");
        write(
            dir.path(),
            "app/BUILD.bazel",
            "app_library(\n    name = \"app\",\n)\n",
        )
        .expect("write");
        write(dir.path(), "app/sub/BUILD.bazel", "").expect("write");
        let files =
            |names: &[&str]| AttributeValue::Names(names.iter().map(|&n| n.to_owned()).collect());
        let (code, out) = run(
            &dir,
            vec![
                attribute(
                    "data",
                    Rules::Every(kinds()),
                    files(&["a.txt", "sub/deep/b.txt"]),
                ),
                attribute("resources", Rules::Every(kinds()), files(&["sub/c.txt"])),
            ],
        );
        assert_eq!(code, 0);
        assert_eq!(
            fs::read_to_string(dir.path().join("app/BUILD.bazel")).expect("read"),
            "app_library(\n    name = \"app\",\n    data = [\"a.txt\"],\n)\n"
        );
        for file in ["app/sub/deep/b.txt", "app/sub/c.txt"] {
            assert!(out.contains(file), "{out}");
        }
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
