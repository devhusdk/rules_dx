use alloc::collections::{BTreeMap, BTreeSet};
use core::fmt::Write as _;

use crate::meta;
use crate::sexp::{Sexp, parse};

const PROJECT: &str = "dune-project";
const PACKAGE_META: &str = "pkg/META";
const SOURCES: [&str; 6] = ["ml", "mli", "mll", "mly", "re", "rei"];
const COMPILER_COMMON: &str = "compiler-libs.common";
const THREADS: &str = "threads";
const TOPLEVEL: &str = "top";
const ENTRY_POINTS: [&str; 2] = ["runner", "runner_as_ppx"];

pub(crate) type Files = BTreeMap<String, Option<String>>;

#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Contents {
    pub dune: Option<String>,
    pub is_unbuildable: bool,
    pub libraries: Vec<String>,
    pub modules: BTreeSet<String>,
    pub stubs: Vec<String>,
    pub toolchain: BTreeSet<String>,
}

#[derive(Debug, Default)]
struct Library {
    implements: Option<String>,
    implementation: Option<String>,
    is_virtual: bool,
    modules: BTreeSet<String>,
    name: String,
    path: String,
    public: String,
    requires: BTreeSet<String>,
    stubs: Vec<String>,
}

type Folders = BTreeMap<String, Vec<Sexp>>;

pub(crate) fn is_wanted(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    let kind = name.rsplit_once('.').map(|(_, kind)| kind);
    path == PACKAGE_META
        || name == "dune"
        || kind.is_some_and(|kind| matches!(kind, "clib" | "inc" | "ml" | "mllib"))
}

pub(crate) fn capitalized(name: &str) -> String {
    let mut module = name.to_owned();
    if let Some(first) = module.get_mut(..1) {
        first.make_ascii_uppercase();
    }
    module
}

pub(crate) fn default_library(package: &str) -> String {
    package.replace(['-', '.'], "_")
}

pub(crate) fn default_contents(package: &str) -> Contents {
    let name = default_library(package);
    Contents {
        modules: BTreeSet::from([capitalized(&name)]),
        libraries: vec![name],
        ..Contents::default()
    }
}

pub(crate) fn contents(package: &str, files: &Files) -> Contents {
    if files.contains_key(PROJECT) {
        return dune_contents(package, files);
    }
    let generated = text(files, PACKAGE_META).and_then(|meta| dune_file(package, meta, files));
    let Some(dune) = generated else {
        return Contents {
            is_unbuildable: true,
            modules: files
                .keys()
                .filter_map(|path| path.strip_suffix(".mli"))
                .filter(|stem| !stem.contains('/'))
                .map(capitalized)
                .collect(),
            ..Contents::default()
        };
    };
    let mut all = files.clone();
    let _none = all.insert("dune".to_owned(), Some(dune.clone()));
    Contents {
        dune: Some(dune),
        ..dune_contents(package, &all)
    }
}

pub(crate) fn required(dune: &str) -> BTreeSet<String> {
    parse(dune)
        .unwrap_or_default()
        .iter()
        .flat_map(Sexp::items)
        .filter_map(|stanza| stanza.named("library"))
        .flat_map(|fields| requires(&Sexp::List(fields.to_vec())))
        .filter_map(|name| name.split('.').next().map(str::to_owned))
        .collect()
}

fn parsed(text: &str) -> Option<Vec<Sexp>> {
    if text.trim_start().starts_with("(*") {
        return None;
    }
    parse(text)
}

fn text<'files>(files: &'files Files, path: &str) -> Option<&'files str> {
    files.get(path)?.as_deref()
}

fn split(path: &str) -> (&str, &str) {
    path.rsplit_once('/').unwrap_or(("", path))
}

fn join(folder: &str, name: &str) -> String {
    let mut parts: Vec<&str> = folder.split('/').filter(|part| !part.is_empty()).collect();
    for part in name.split('/') {
        match part {
            "" | "." => {}
            ".." => drop(parts.pop()),
            _ => parts.push(part),
        }
    }
    parts.join("/")
}

fn is_inside(folder: &str, path: &str) -> bool {
    folder.is_empty()
        || path
            .strip_prefix(folder)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

fn is_source_folder(folder: &str) -> bool {
    !folder
        .split('/')
        .any(|part| part.starts_with(['.', '_']) || part.strip_suffix(".t").is_some())
}

fn add_stanzas(folder: &str, stanzas: Vec<Sexp>, files: &Files, folders: &mut Folders) {
    for stanza in stanzas {
        if let Some([name, inner @ ..]) = stanza.named("subdir") {
            add_stanzas(
                &join(folder, name.atom().unwrap_or_default()),
                inner.to_vec(),
                files,
                folders,
            );
        } else if let Some([Sexp::Atom(name)]) = stanza.named("include") {
            let included = text(files, &join(folder, name))
                .and_then(parsed)
                .unwrap_or_default();
            folders
                .entry(folder.to_owned())
                .or_default()
                .extend(included);
        } else {
            folders.entry(folder.to_owned()).or_default().push(stanza);
        }
    }
}

fn dune_contents(package: &str, files: &Files) -> Contents {
    let mut folders = Folders::new();
    let mut is_read = true;
    for path in files.keys() {
        let (folder, name) = split(path);
        if name != "dune" || !is_source_folder(folder) {
            continue;
        }
        match text(files, path).and_then(parsed) {
            Some(found) => add_stanzas(folder, found, files, &mut folders),
            None => is_read = false,
        }
    }
    let found = libraries(package, files, &folders);
    if found.is_empty() && !is_read {
        return default_contents(package);
    }
    let mut contents = Contents::default();
    let defaults: BTreeSet<&str> = found
        .iter()
        .filter_map(|library| library.implementation.as_deref())
        .collect();
    let virtuals: BTreeSet<&str> = found
        .iter()
        .filter(|library| library.is_virtual)
        .flat_map(|library| [library.public.as_str(), library.name.as_str()])
        .collect();
    for library in ordered(&found) {
        contents.modules.extend(library.modules.iter().cloned());
        let is_left_out = library.is_virtual
            || ENTRY_POINTS.contains(&library.path.as_str())
            || library.implements.as_deref().is_some_and(|name| {
                virtuals.contains(name)
                    && !defaults.contains(library.public.as_str())
                    && !defaults.contains(library.name.as_str())
            });
        if is_left_out {
            continue;
        }
        contents.libraries.push(join(&library.path, &library.name));
        contents
            .stubs
            .extend(library.stubs.iter().map(|name| join(&library.path, name)));
        contents
            .toolchain
            .extend(library.requires.iter().filter_map(|name| {
                match name.split('.').next().unwrap_or(name) {
                    _ if name == COMPILER_COMMON => Some("compiler_libs".to_owned()),
                    part @ ("str" | "unix" | THREADS) => Some(part.to_owned()),
                    _ => None,
                }
            }));
    }
    contents
}

fn ordered(libraries: &[Library]) -> Vec<&Library> {
    fn place<'library>(
        library: &'library Library,
        all: &'library [Library],
        seen: &mut BTreeSet<&'library str>,
        out: &mut Vec<&'library Library>,
    ) {
        if !seen.insert(&library.name) {
            return;
        }
        for name in &library.requires {
            if let Some(found) = all
                .iter()
                .find(|other| other.public == *name || other.name == *name)
            {
                place(found, all, seen, out);
            }
        }
        out.push(library);
    }
    let mut out = Vec::new();
    let mut seen = BTreeSet::new();
    for library in libraries {
        place(library, libraries, &mut seen, &mut out);
    }
    out
}

fn requires(library: &Sexp) -> BTreeSet<String> {
    library
        .field("libraries")
        .unwrap_or_default()
        .iter()
        .flat_map(|item| {
            item.named("select").map_or_else(
                || item.atoms(),
                |choices| {
                    choices
                        .iter()
                        .flat_map(Sexp::items)
                        .take_while(|choice| choice.atom() != Some("->"))
                        .flat_map(Sexp::atoms)
                        .collect()
                },
            )
        })
        .filter(|name| !matches!(*name, "->" | "re_export"))
        .map(str::to_owned)
        .collect()
}

fn libraries(package: &str, files: &Files, folders: &Folders) -> Vec<Library> {
    let mut out: Vec<Library> = Vec::new();
    for (folder, stanzas) in folders {
        for stanza in stanzas {
            let Some(fields) = stanza.named("library") else {
                continue;
            };
            let stanza_fields = Sexp::List(fields.to_vec());
            let found = library_in(package, folder, &stanza_fields, files, folders);
            out.extend(found.filter(|library| out.iter().all(|other| other.name != library.name)));
        }
    }
    out
}

fn library_in(
    package: &str,
    folder: &str,
    library: &Sexp,
    files: &Files,
    folders: &Folders,
) -> Option<Library> {
    let public = library.text("public_name");
    let name = library
        .text("name")
        .map(str::to_owned)
        .or_else(|| public.map(default_library))?;
    let path = match public {
        Some(public) if public == package => String::new(),
        Some(public) => public
            .strip_prefix(package)?
            .strip_prefix('.')?
            .replace('.', "/"),
        None if library.text("package") == Some(package) => format!("__private__/{name}"),
        None => return None,
    };
    let is_implementation = library.field("implements").is_some();
    let is_wrapped = library.text("wrapped") != Some("false");
    let modules = if is_implementation || public.is_none() {
        BTreeSet::new()
    } else if is_wrapped {
        BTreeSet::from([capitalized(&name)])
    } else {
        open_modules(folder, library, files, folders)
    };
    let own_stubs = ["foreign_stubs", "c_names", "cxx_names"]
        .iter()
        .any(|field| library.field(field).is_some())
        .then(|| format!("{name}_stubs"));
    let archives = ["foreign_archives", "self_build_stubs_archive"]
        .iter()
        .filter_map(|field| library.field(field))
        .flatten()
        .flat_map(Sexp::atoms)
        .map(|archive| split(archive).1.to_owned());
    Some(Library {
        implements: library.text("implements").map(str::to_owned),
        implementation: library.text("default_implementation").map(str::to_owned),
        is_virtual: library.field("virtual_modules").is_some(),
        modules,
        path,
        public: public.unwrap_or_default().to_owned(),
        requires: requires(library),
        stubs: own_stubs.into_iter().chain(archives).collect(),
        name,
    })
}

fn module_of(file: &str) -> Option<String> {
    let (stem, kind) = split(file).1.split_once('.')?;
    let is_module = SOURCES.contains(&kind)
        && stem.starts_with(|ch: char| ch.is_ascii_alphabetic())
        && stem
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '_' | '\''));
    is_module.then(|| capitalized(stem))
}

fn copied(folder: &str, pattern: &str, files: &Files) -> BTreeSet<String> {
    let full = join(folder, pattern);
    let (from, name) = split(&full);
    let (start, end) = name.split_once('*').unwrap_or((name, ""));
    files
        .keys()
        .map(|path| split(path))
        .filter(|(place, file)| *place == from && file.starts_with(start) && file.ends_with(end))
        .filter_map(|(_, file)| module_of(file))
        .collect()
}

fn written(stanza: &Sexp) -> BTreeSet<String> {
    [
        "target",
        "targets",
        "with-stdout-to",
        "write-file",
        "copy",
        "copy#",
    ]
    .iter()
    .flat_map(|&key| found_names(stanza, key))
    .filter_map(module_of)
    .collect()
}

fn found_names<'stanza>(stanza: &'stanza Sexp, key: &str) -> Vec<&'stanza str> {
    if let Some(rest) = stanza.named(key) {
        return match key {
            "targets" | "target" => rest.iter().flat_map(Sexp::atoms).collect(),
            "copy" | "copy#" => rest.get(1).and_then(Sexp::atom).into_iter().collect(),
            _ => rest.first().and_then(Sexp::atom).into_iter().collect(),
        };
    }
    stanza
        .items()
        .iter()
        .flat_map(|item| found_names(item, key))
        .collect()
}

fn folder_modules(folder: &str, files: &Files, folders: &Folders) -> BTreeSet<String> {
    let mut modules: BTreeSet<String> = files
        .keys()
        .map(|path| split(path))
        .filter(|(place, _)| *place == folder)
        .filter_map(|(_, file)| module_of(file))
        .collect();
    for stanza in folders.get(folder).into_iter().flatten() {
        if stanza.named("rule").is_some() {
            modules.extend(written(stanza));
        }
        for key in ["copy_files", "copy_files#"] {
            if let Some(rest) = stanza.named(key) {
                let pattern = stanza
                    .text("files")
                    .or_else(|| rest.first().and_then(Sexp::atom));
                modules.extend(copied(folder, pattern.unwrap_or_default(), files));
            }
        }
    }
    modules
}

fn open_modules(
    folder: &str,
    library: &Sexp,
    files: &Files,
    folders: &Folders,
) -> BTreeSet<String> {
    let has_subfolders = folders
        .get(folder)
        .into_iter()
        .flatten()
        .filter_map(|stanza| stanza.named("include_subdirs"))
        .any(|value| value.first().and_then(Sexp::atom) != Some("no"));
    let places: BTreeSet<&str> = files
        .keys()
        .map(|path| split(path).0)
        .filter(|place| *place == folder || (has_subfolders && is_inside(folder, place)))
        .collect();
    let standard: BTreeSet<String> = places
        .into_iter()
        .flat_map(|place| folder_modules(place, files, folders))
        .collect();
    let mut modules = library
        .field("modules")
        .map_or_else(|| standard.clone(), |items| chosen(items, &standard));
    let private = library
        .field("private_modules")
        .map(|items| chosen(items, &standard))
        .unwrap_or_default();
    modules.retain(|module| !private.contains(module));
    modules
}

fn chosen(items: &[Sexp], standard: &BTreeSet<String>) -> BTreeSet<String> {
    let mut modules = BTreeSet::new();
    let mut is_removing = false;
    for item in items {
        let named = match item {
            Sexp::Atom(name) if name == "\\" => {
                is_removing = true;
                continue;
            }
            Sexp::Atom(name) if name == ":standard" => standard.clone(),
            Sexp::Atom(name) => BTreeSet::from([capitalized(name)]),
            Sexp::List(inner) => chosen(inner, standard),
        };
        if is_removing {
            modules.retain(|module| !named.contains(module));
        } else {
            modules.extend(named);
        }
    }
    modules
}

fn dune_file(package: &str, meta: &str, files: &Files) -> Option<String> {
    let sections = meta::sections(package, meta);
    let lists: BTreeMap<&str, &str> = files
        .keys()
        .filter_map(|path| {
            let (folder, name) = split(path);
            Some((name.strip_suffix(".mllib")?, folder))
        })
        .collect();
    let mut out = String::new();
    for section in sections.iter().rev() {
        let last = section.name.rsplit('.').next().unwrap_or_default();
        if last == TOPLEVEL && section.name != package {
            continue;
        }
        let archive = section
            .archives
            .iter()
            .filter_map(|file| file.rsplit_once('.').map(|(stem, _)| stem))
            .find_map(|stem| Some((stem, *lists.get(stem)?)));
        if let Some((name, folder)) = archive {
            add_library(&mut out, section, name, folder, files);
        } else if section.archives.is_empty() && !section.requires.is_empty() {
            add_alias(&mut out, section);
        }
    }
    (!out.is_empty()).then_some(out)
}

fn add_alias(out: &mut String, section: &meta::Section) {
    let name = default_library(&section.name);
    let _written = writeln!(
        out,
        "(library\n (name {name})\n (public_name {})\n (modules)\n (optional)\n (libraries (re_export {})))",
        section.name,
        section.requires.join(") (re_export "),
    );
}

fn with_used_siblings(listed: Vec<String>, folder: &str, files: &Files) -> Vec<String> {
    let elsewhere: BTreeSet<&str> = files
        .iter()
        .filter_map(|(path, text)| path.strip_suffix(".mllib").and(text.as_deref()))
        .flat_map(str::split_whitespace)
        .collect();
    let siblings: BTreeMap<String, &str> = files
        .iter()
        .filter(|(path, _)| split(path).0 == folder)
        .filter_map(|(path, text)| {
            let module = capitalized(split(path).1.strip_suffix(".ml")?);
            Some((module, text.as_deref()?))
        })
        .collect();
    let mut modules = listed;
    let mut next = 0;
    while let Some(module) = modules.get(next) {
        let used: BTreeSet<&str> = siblings
            .get(module)
            .copied()
            .unwrap_or_default()
            .split(|letter: char| !letter.is_alphanumeric() && !matches!(letter, '_' | '\''))
            .filter(|word| siblings.contains_key(*word) && !elsewhere.contains(word))
            .filter(|word| !modules.iter().any(|known| known == word))
            .collect();
        modules.extend(used.into_iter().map(str::to_owned));
        next += 1;
    }
    modules
}

fn add_library(out: &mut String, section: &meta::Section, name: &str, folder: &str, files: &Files) {
    let list = |file: &str| {
        text(files, &join(folder, file))
            .unwrap_or_default()
            .split_whitespace()
            .filter(|item| !item.starts_with('#'))
            .map(|item| split(item).1.to_owned())
            .collect::<Vec<_>>()
    };
    let objects: Vec<String> = list(&format!("lib{name}_stubs.clib"))
        .iter()
        .filter_map(|object| object.strip_suffix(".o").map(str::to_owned))
        .collect();
    let modules = with_used_siblings(list(&format!("{name}.mllib")), folder, files);
    let mut fields = vec![
        format!("(name {name})"),
        format!("(public_name {})", section.name),
        "(wrapped false)".to_owned(),
        format!("(modules {})", modules.join(" ")),
    ];
    if section.name.contains('.') {
        fields.push("(optional)".to_owned());
    }
    if !section.requires.is_empty() {
        fields.push(format!("(libraries {})", section.requires.join(" ")));
    }
    if !objects.is_empty() {
        fields.push(format!(
            "(foreign_stubs (language c) (names {}))",
            objects.join(" ")
        ));
    }
    let place = if folder.is_empty() { "." } else { folder };
    let _written = writeln!(
        out,
        "(subdir {place}\n (library\n  {}))",
        fields.join("\n  ")
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(package: &str, files: &[(&str, &str)]) -> Contents {
        let files = files
            .iter()
            .map(|&(path, text)| (path.to_owned(), Some(text.to_owned())))
            .collect();
        contents(package, &files)
    }

    fn named(names: &[&str]) -> BTreeSet<String> {
        names.iter().map(|&name| name.to_owned()).collect()
    }

    #[test]
    fn modules_follow_the_dune_fields_of_a_library() {
        for (fields, modules) in [
            ("", &["Core"][..]),
            ("(wrapped false)", &["Core", "Lexer", "List", "Made"]),
            ("(wrapped false) (modules core list)", &["Core", "List"]),
            (
                "(wrapped false) (modules :standard \\ made)",
                &["Core", "Lexer", "List"],
            ),
            (
                "(wrapped false) (private_modules lexer made)",
                &["Core", "List"],
            ),
        ] {
            let dune = format!(
                "(library (name core) (public_name core) {fields})\n(rule (targets made.ml) (action (run gen)))"
            );
            let found = read(
                "core",
                &[
                    ("dune-project", ""),
                    ("src/core.ml", ""),
                    ("src/dune", &dune),
                    ("src/lexer.mll", ""),
                    ("src/list.ml", ""),
                    ("src/list.mli", ""),
                    ("src/sub/other.ml", ""),
                ],
            );
            assert_eq!(found.modules, named(modules), "{fields}");
            assert_eq!(found.libraries, ["core"], "{fields}");
        }
    }

    #[test]
    fn every_library_of_a_package_is_listed_after_those_it_needs() {
        let found = read(
            "lwt",
            &[
                ("dune-project", ""),
                (
                    "a/dune",
                    "(library (name lwt_unix) (public_name lwt.unix) (wrapped false) (libraries compiler-libs.common lwt threads.posix unix) (foreign_stubs (language c)))",
                ),
                ("a/lwt_unix.ml", ""),
                ("b/dune", "(library (name lwt) (public_name lwt))"),
                ("c/dune", "(library (name other) (public_name other))"),
                ("c/other.ml", ""),
                ("test/dune", "(library (name helper))"),
            ],
        );
        assert_eq!(
            found,
            Contents {
                libraries: vec!["lwt".to_owned(), "unix/lwt_unix".to_owned()],
                modules: named(&["Lwt", "Lwt_unix"]),
                stubs: vec!["unix/lwt_unix_stubs".to_owned()],
                toolchain: named(&["compiler_libs", "threads", "unix"]),
                ..Contents::default()
            }
        );
    }

    #[test]
    fn a_virtual_library_links_only_its_default_implementation() {
        let found = read(
            "hash",
            &[
                ("dune-project", ""),
                (
                    "c/dune",
                    "(library (name hash_c) (public_name hash.c) (implements hash))",
                ),
                (
                    "o/dune",
                    "(library (name hash_ocaml) (public_name hash.ocaml) (implements hash))",
                ),
                (
                    "src/dune",
                    "(library (name hash) (public_name hash) (virtual_modules hash) (default_implementation hash.c))",
                ),
            ],
        );
        assert_eq!(found.libraries, ["c/hash_c"]);
        assert_eq!(found.modules, named(&["Hash"]));
    }

    #[test]
    fn a_topkg_package_gets_a_dune_file() {
        let found = read(
            "ptime",
            &[
                (
                    "pkg/META",
                    "archive(native) = \"ptime.cmxa\"\npackage \"clock\" (\n requires = \"ptime unix\"\n archive(native) = \"ptime_clock.cmxa\"\n)\n",
                ),
                ("src/clock/libptime_clock_stubs.clib", "clock_stubs.o"),
                ("src/clock/ptime_clock.mllib", "Ptime_clock"),
                ("src/ptime.mllib", "Ptime"),
            ],
        );
        assert_eq!(found.libraries, ["ptime", "clock/ptime_clock"]);
        assert_eq!(found.stubs, ["clock/ptime_clock_stubs"]);
        assert_eq!(found.toolchain, named(&["unix"]));
        let dune = found.dune.expect("a dune file");
        assert_eq!(required(&dune), named(&["ptime", "unix"]));
    }

    #[test]
    fn a_topkg_library_takes_the_unlisted_modules_its_code_uses() {
        let found = read(
            "cmd",
            &[
                ("pkg/META", "archive(native) = \"cmd.cmxa\"\n"),
                ("src/cmd.ml", "let run = Cmd_eval.run"),
                ("src/cmd.mllib", "Cmd"),
                ("src/cmd_base.ml", ""),
                ("src/cmd_eval.ml", "let run () = Cmd_base.x; Cmd_top.y"),
                ("src/cmd_top.ml", ""),
                ("src/cmd_unused.ml", ""),
                ("src/top.mllib", "Cmd_top"),
            ],
        );
        assert_eq!(found.modules, named(&["Cmd", "Cmd_base", "Cmd_eval"]));
    }

    #[test]
    fn a_dune_file_in_ocaml_syntax_leaves_the_main_library() {
        let found = read(
            "camlp-streams",
            &[
                ("dune-project", ""),
                ("src/dune", "(* -*- tuareg -*- *) let x = 1"),
            ],
        );
        assert_eq!(found, default_contents("camlp-streams"));
    }

    #[test]
    fn a_package_without_dune_names_its_top_modules() {
        let found = read(
            "zarith",
            &[("configure", ""), ("src/a.mli", ""), ("z.mli", "")],
        );
        assert!(found.is_unbuildable);
        assert_eq!(found.modules, named(&["Z"]));
    }
}
