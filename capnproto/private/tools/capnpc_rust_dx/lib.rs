#![deny(clippy::indexing_slicing, clippy::string_slice)]

extern crate alloc;

use alloc::collections::{BTreeMap, BTreeSet};
use capnp::message::ReaderOptions;
use capnp::serialize;
use capnpc::codegen::CodeGenerationCommand;
use core::fmt::Write as _;
use core::time::Duration;
use dx_process_core::capture::run_checked;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use capnp::schema_capnp::{code_generator_request, node};

const CAPNP_TIMEOUT: Duration = Duration::from_mins(10);
const STD_PREFIX: &str = "capnp/";
const STD_SCHEMA: &str = "capnp/schema.capnp";

#[derive(Debug, Default)]
struct Args {
    capnp: PathBuf,
    import_paths: Vec<PathBuf>,
    out: PathBuf,
    own: Vec<String>,
    provide: BTreeMap<String, Vec<String>>,
    root: PathBuf,
}

fn parse_args(raw: &[String]) -> Result<Args, String> {
    let mut args = Args::default();
    let mut it = raw.iter();
    while let Some(flag) = it.next() {
        let mut value = |name: &str| {
            it.next()
                .cloned()
                .ok_or_else(|| format!("{name} needs a value"))
        };
        match flag.as_str() {
            "--capnp" => args.capnp = PathBuf::from(value("--capnp")?),
            "--root" => args.root = PathBuf::from(value("--root")?),
            "--import-path" => args
                .import_paths
                .push(PathBuf::from(value("--import-path")?)),
            "--out" => args.out = PathBuf::from(value("--out")?),
            "--own" => args.own.push(value("--own")?),
            "--provide" => {
                let spec = value("--provide")?;
                let (path, krate) = spec
                    .split_once('=')
                    .filter(|entry| {
                        let (path_value, ch) = (&entry.0, &entry.1);
                        !path_value.is_empty() && !ch.is_empty()
                    })
                    .ok_or_else(|| format!("--provide wants IMPORT_PATH=CRATE, got {spec}"))?;
                args.provide
                    .entry(path.into())
                    .or_default()
                    .push(krate.into());
            }
            other => return Err(format!("unknown argument {other}")),
        }
    }
    if args.capnp.as_os_str().is_empty() || args.root.as_os_str().is_empty() {
        return Err("--capnp and --root are required".into());
    }
    if args.out.as_os_str().is_empty() {
        return Err("--out is required".into());
    }
    if args.own.is_empty() {
        return Err("at least one --own schema is required".into());
    }
    if args.import_paths.is_empty() {
        args.import_paths.push(args.root.clone());
    }
    Ok(args)
}

fn module_name(path: &str) -> Result<String, String> {
    let file = path.rsplit('/').next().unwrap_or(path);
    let stem = file
        .strip_suffix(".capnp")
        .ok_or_else(|| format!("{path} is not a .capnp schema"))?;
    if stem.is_empty() {
        return Err(format!("{path} has an empty file stem"));
    }
    Ok(format!("{}_capnp", stem.replace('-', "_")))
}

fn generated_path(path: &str) -> Result<String, String> {
    let module = module_name(path)?;
    let dir = path.rsplit_once('/').map_or("", |(dir_value, _)| dir_value);
    Ok(if dir.is_empty() {
        format!("{module}.rs")
    } else {
        format!("{dir}/{module}.rs")
    })
}

fn owned_modules(own: &[String]) -> Result<Vec<(String, String)>, String> {
    let mut seen: BTreeMap<String, String> = BTreeMap::new();
    for path in own {
        let module = module_name(path)?;
        if let Some(first) = seen.insert(module.clone(), path.clone()) {
            return Err(format!(
                "schemas {first} and {path} in one capnproto_rust_library both generate module {module}; \
                 rename one or split them into separate libraries"
            ));
        }
    }
    Ok(seen
        .into_iter()
        .map(|(map_value, path_value)| (path_value, map_value))
        .collect())
}

fn resolve_provides(
    request: code_generator_request::Reader<'_>,
    own: &BTreeSet<String>,
    provide: &BTreeMap<String, Vec<String>>,
) -> Result<HashMap<u64, String>, String> {
    let nodes = request
        .get_nodes()
        .map_err(|error_value| error_value.to_string())?;
    let mut names: HashMap<u64, String> = HashMap::new();
    for n in nodes {
        if matches!(n.which(), Ok(node::File(()))) {
            let name = n
                .get_display_name()
                .map_err(|error_value| error_value.to_string())?
                .to_string()
                .map_err(|error_value| error_value.to_string())?;
            let _unused1 = names.insert(n.get_id(), name);
        }
    }
    let requested = request
        .get_requested_files()
        .map_err(|error_value| error_value.to_string())?;
    let mut requested_names = BTreeSet::new();
    let mut map: HashMap<u64, String> = HashMap::new();
    for file in requested {
        let filename = file
            .get_filename()
            .map_err(|error_value| error_value.to_string())?
            .to_string()
            .map_err(|error_value| error_value.to_string())?;
        if !own.contains(&filename) {
            return Err(format!(
                "capnp compiled {filename}, which is not an owned schema"
            ));
        }
        let _unused2 = requested_names.insert(filename.clone());
        for import in file
            .get_imports()
            .map_err(|error_value| error_value.to_string())?
        {
            let id = import.get_id();
            let written = import
                .get_name()
                .map_err(|error_value| error_value.to_string())?
                .to_string()
                .map_err(|error_value| error_value.to_string())?;
            let path = names.get(&id).ok_or_else(|| {
                format!("{filename}: import {written} has no file node in the request")
            })?;
            if own.contains(path) {
                continue;
            }
            if let Some(krates) = provide.get(path) {
                let [krate] = krates.as_slice() else {
                    return Err(format!(
                        "{filename}: import {written} resolves to /{path}, which more than one \
                         dependency provides: {}; keep one",
                        krates.join(", ")
                    ));
                };
                let _unused3 = map.insert(id, krate.clone());
            } else if path == STD_SCHEMA {
                let _unused4 = map.insert(id, "capnp".to_owned());
            } else if path.starts_with(STD_PREFIX) {
            } else {
                return Err(format!(
                    "{filename}: import {written} resolves to /{path}, which is neither owned by this \
                     capnproto_rust_library nor provided by a dependency; add the capnproto_rust_library that \
                     generates it to deps"
                ));
            }
        }
    }
    for want in own {
        if !requested_names.contains(want) {
            return Err(format!("capnp did not compile the owned schema {want}"));
        }
    }
    Ok(map)
}

fn lib_rs(modules: &[(String, String)]) -> Result<String, String> {
    let mut text = String::from("// @generated by capnpc_rust_dx. DO NOT EDIT.\n\n");
    for entry in modules {
        let (path, module) = (&entry.0, &entry.1);
        let generated = generated_path(path)?;
        writeln!(text, "#[path = {generated:?}]\npub mod {module};")
            .map_err(|err| err.to_string())?;
    }
    Ok(text)
}

fn run(args: &Args) -> Result<(), String> {
    let modules = owned_modules(&args.own)?;
    let own: BTreeSet<String> = args.own.iter().cloned().collect();

    let mut command = Command::new(&args.capnp);
    let _unused5 = command
        .env_remove("PWD")
        .args(["compile", "-o", "-", "--no-standard-import"])
        .args(
            args.import_paths
                .iter()
                .map(|path_value| format!("--import-path={}", path_value.display())),
        )
        .arg(format!("--src-prefix={}", args.root.display()));
    for path in &args.own {
        let _unused6 = command.arg(args.root.join(path));
    }
    let output = run_checked(&mut command, CAPNP_TIMEOUT).map_err(|error| error.to_string())?;

    let message = serialize::read_message(output.stdout.as_slice(), ReaderOptions::new()).map_err(
        |error_value| format!("capnp wrote an unreadable CodeGeneratorRequest: {error_value}"),
    )?;
    let request = message
        .get_root::<code_generator_request::Reader<'_>>()
        .map_err(|error_value| {
            format!("capnp wrote an unreadable CodeGeneratorRequest: {error_value}")
        })?;
    let provides = resolve_provides(request, &own, &args.provide)?;

    let mut generator = CodeGenerationCommand::new();
    let _unused7 = generator
        .output_directory(&args.out)
        .crates_provide_map(provides);
    generator
        .run(output.stdout.as_slice())
        .map_err(|error_value| format!("capnpc code generation failed: {error_value}"))?;

    for path in &args.own {
        let generated = args.out.join(generated_path(path)?);
        if !Path::new(&generated).is_file() {
            return Err(format!("capnpc did not write {}", generated.display()));
        }
    }
    fs::write(args.out.join("lib.rs"), lib_rs(&modules)?)
        .map_err(|error_value| format!("cannot write lib.rs: {error_value}"))
}

#[must_use]
#[inline]
pub fn run_process(raw: &[String]) -> i32 {
    match parse_args(raw).and_then(|args| run(&args)) {
        Ok(()) => 0,
        Err(message) => {
            eprintln!("capnpc_rust_dx: {message}");
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use capnp::message::Builder;
    use capnp::message::HeapAllocator;

    fn request(files: &[(&str, &[(&str, u64)])], extra: &[(&str, u64)]) -> Builder<HeapAllocator> {
        let mut message = Builder::new_default();
        {
            let mut root = message.init_root::<code_generator_request::Builder<'_>>();
            let mut all: Vec<(String, u64)> = extra
                .iter()
                .map(|entry| {
                    let (n, i) = (&entry.0, &entry.1);
                    (n.to_string(), *i)
                })
                .collect();
            for (index, (name, _)) in files.iter().enumerate() {
                all.push((name.to_string(), 1000 + index as u64));
            }
            let mut nodes = root
                .reborrow()
                .init_nodes(u32::try_from(all.len()).expect("node count fits u32"));
            for (index, (name, id)) in all.iter().enumerate() {
                let mut n = nodes
                    .reborrow()
                    .get(u32::try_from(index).expect("index fits u32"));
                n.set_id(*id);
                n.set_display_name(name);
                n.set_file(());
            }
            let mut requested =
                root.init_requested_files(u32::try_from(files.len()).expect("file count fits u32"));
            for (index, (name, imports)) in files.iter().enumerate() {
                let mut field = requested
                    .reborrow()
                    .get(u32::try_from(index).expect("index fits u32"));
                field.set_id(1000 + index as u64);
                field.set_filename(name);
                let mut list = field
                    .init_imports(u32::try_from(imports.len()).expect("import count fits u32"));
                for (j, (iname, iid)) in imports.iter().enumerate() {
                    let mut i = list
                        .reborrow()
                        .get(u32::try_from(j).expect("index fits u32"));
                    i.set_id(*iid);
                    i.set_name(iname);
                }
            }
        }
        message
    }

    fn resolve(
        files: &[(&str, &[(&str, u64)])],
        extra: &[(&str, u64)],
        provide: &[(&str, &str)],
    ) -> Result<HashMap<u64, String>, String> {
        let message = request(files, extra);
        let reader = message
            .get_root_as_reader::<code_generator_request::Reader<'_>>()
            .unwrap();
        let own = files
            .iter()
            .map(|entry| {
                let n = &entry.0;
                n.to_string()
            })
            .collect();
        let mut provided: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for (path, krate) in provide {
            provided
                .entry((*path).to_owned())
                .or_default()
                .push((*krate).to_owned());
        }
        resolve_provides(reader, &own, &provided)
    }

    #[test]
    fn maps_provided_imports_and_schema_capnp() {
        let map = resolve(
            &[(
                "a/shape.capnp",
                &[
                    ("/b/common.capnp", 5),
                    ("/capnp/schema.capnp", 6),
                    ("/capnp/c++.capnp", 7),
                ],
            )],
            &[
                ("b/common.capnp", 5),
                ("capnp/schema.capnp", 6),
                ("capnp/c++.capnp", 7),
            ],
            &[("b/common.capnp", "base_rs")],
        )
        .unwrap();
        assert_eq!(map.get(&5).map(String::as_str), Some("base_rs"));
        assert_eq!(map.get(&6).map(String::as_str), Some("capnp"));
        assert!(!map.contains_key(&7));
    }

    #[test]
    fn owned_imports_need_no_crate() {
        let map = resolve(
            &[
                ("a/kind.capnp", &[]),
                ("a/shape.capnp", &[("kind.capnp", 1000)]),
            ],
            &[],
            &[],
        )
        .unwrap();
        assert!(map.is_empty());
    }

    #[test]
    fn unresolved_import_names_the_import_and_the_fix() {
        let err = resolve(
            &[("a/shape.capnp", &[("/b/common.capnp", 5)])],
            &[("b/common.capnp", 5)],
            &[],
        )
        .unwrap_err();
        assert!(
            err.contains("/b/common.capnp") && err.contains("capnproto_rust_library"),
            "{err}"
        );
    }

    #[test]
    fn a_schema_two_crates_provide_fails_only_when_imported() {
        let two = [("b/common.capnp", "one_rs"), ("b/common.capnp", "two_rs")];
        let map = resolve(&[("a/shape.capnp", &[])], &[("b/common.capnp", 5)], &two).unwrap();
        assert!(map.is_empty());
        let err = resolve(
            &[("a/shape.capnp", &[("/b/common.capnp", 5)])],
            &[("b/common.capnp", 5)],
            &two,
        )
        .unwrap_err();
        assert!(err.contains("one_rs") && err.contains("two_rs"), "{err}");
    }

    #[test]
    fn rejects_a_compiled_file_that_is_not_owned() {
        let message = request(&[("a/other.capnp", &[])], &[]);
        let reader = message
            .get_root_as_reader::<code_generator_request::Reader<'_>>()
            .unwrap();
        let own = BTreeSet::from(["a/mine.capnp".to_owned()]);
        let _error = resolve_provides(reader, &own, &BTreeMap::new()).unwrap_err();
    }

    #[test]
    fn duplicate_module_stems_fail() {
        let own = vec!["a/common.capnp".to_owned(), "b/common.capnp".to_owned()];
        let err = owned_modules(&own).unwrap_err();
        assert!(err.contains("common_capnp"), "{err}");
    }

    #[test]
    fn hyphens_become_underscores() {
        assert_eq!(
            generated_path("p/my-shape.capnp").unwrap(),
            "p/my_shape_capnp.rs"
        );
        let _error = module_name("x.txt").unwrap_err();
    }

    #[test]
    fn parses_arguments_and_rejects_bad_ones() {
        let ok: Vec<String> = [
            "--capnp",
            "c",
            "--root",
            "r",
            "--out",
            "o",
            "--own",
            "a.capnp",
            "--provide",
            "b.capnp=krate",
        ]
        .iter()
        .map(ToString::to_string)
        .collect();
        let args = parse_args(&ok).unwrap();
        assert_eq!(args.provide.get("b.capnp"), Some(&vec!["krate".to_owned()]));
        assert_eq!(args.import_paths, [PathBuf::from("r")]);
        let mut roots = ok.clone();
        roots.extend(["--import-path", "i1", "--import-path", "i2"].map(String::from));
        assert_eq!(
            parse_args(&roots).unwrap().import_paths,
            [PathBuf::from("i1"), PathBuf::from("i2")]
        );
        let _bogus = parse_args(&["--bogus".to_owned()]).unwrap_err();
        let mut shared = ok.clone();
        shared.extend(["--provide", "b.capnp=other"].map(String::from));
        assert_eq!(
            parse_args(&shared).unwrap().provide.get("b.capnp"),
            Some(&vec!["krate".to_owned(), "other".to_owned()])
        );
        let mut bad = ok;
        bad.push("--provide".into());
        bad.push("nocrate".into());
        let _bad = parse_args(&bad).unwrap_err();
    }

    #[test]
    fn lib_rs_lists_modules_with_paths() {
        let modules = owned_modules(&["p/a.capnp".to_owned()]).unwrap();
        let text = lib_rs(&modules).unwrap();
        assert!(
            text.contains("#[path = \"p/a_capnp.rs\"]\npub mod a_capnp;"),
            "{text}"
        );
    }

    #[test]
    fn lib_rs_escapes_quotes_in_paths() {
        let modules = owned_modules(&["q\"d/a.capnp".to_owned()]).unwrap();
        let text = lib_rs(&modules).unwrap();
        assert!(
            text.contains("#[path = \"q\\\"d/a_capnp.rs\"]\npub mod a_capnp;"),
            "{text}"
        );
    }
}
