#![deny(clippy::indexing_slicing, clippy::string_slice)]

use dx_process_core::lifecycle::run_command_streamed;
use std::collections::BTreeMap;
use std::env::consts::OS;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;

#[cfg(test)]
mod lib_tests;
mod module_path;
#[cfg(test)]
mod module_path_tests;

const COMPILER: &str = "--compiler=";
const WHOLE_LIBRARY: [&str; 2] = ["cov", "i"];

#[derive(Debug, PartialEq, Eq)]
struct Library {
    archive: String,
    flags: Vec<String>,
    sources: Vec<String>,
}

fn failed<E: ToString>(path: &Path) -> impl Fn(E) -> String + '_ {
    |error| format!("{}: {}", path.display(), error.to_string())
}

fn is_source(arg: &str) -> bool {
    !arg.starts_with('-')
        && Path::new(arg)
            .extension()
            .is_some_and(|extension| extension == "d" || extension == "di")
}

fn needs_whole_library(arg: &str) -> bool {
    arg.strip_prefix('-').is_some_and(|flag| {
        let name = flag.split_once('=').map_or(flag, |(name, _)| name);
        WHOLE_LIBRARY.contains(&name.trim_start_matches('-'))
    })
}

fn separable_library(args: &[String], host: &str) -> Option<Library> {
    let target = args
        .iter()
        .rev()
        .find_map(|arg| arg.strip_prefix("-mtriple="))
        .unwrap_or(host);
    if !target.contains("linux") || args.iter().any(|arg| needs_whole_library(arg)) {
        return None;
    }
    let mut is_library = false;
    let mut archive = None;
    let mut flags = Vec::new();
    let mut sources = Vec::new();
    for arg in args {
        if arg == "-lib" {
            is_library = true;
        } else if let Some(path) = arg.strip_prefix("-of=") {
            archive = Some(path.to_owned());
        } else if is_source(arg) {
            sources.push(arg.clone());
        } else {
            flags.push(arg.clone());
        }
    }
    (is_library && sources.len() > 1).then_some(Library {
        archive: archive?,
        flags,
        sources,
    })
}

fn run(compiler: &str, args: &[String]) -> Result<i32, String> {
    let exit = run_command_streamed(Command::new(compiler).args(args))
        .map_err(failed(Path::new(compiler)))?;
    Ok(exit.code().unwrap_or(1))
}

fn with_original_locations(source: &str, text: &str) -> String {
    let code = text.trim_start_matches('\u{feff}');
    let code = code
        .strip_prefix("#!")
        .map_or_else(|| code.to_owned(), |script| format!("//{script}"));
    format!("#line 1 \"{source}\"\n{code}")
}

fn copy_by_module(sources: &[String], imports: &Path) -> Result<(), String> {
    let mut files = BTreeMap::new();
    for source in sources {
        let file = Path::new(source);
        let text = fs::read_to_string(file).map_err(failed(file))?;
        let module = module_path::module_path(file, &text)
            .ok_or_else(|| format!("{source} has no file name"))?;
        let copy = imports.join(&module);
        let directory = copy.parent().unwrap_or(imports);
        fs::create_dir_all(directory).map_err(failed(directory))?;
        fs::write(&copy, with_original_locations(source, &text)).map_err(failed(&copy))?;
        if let Some(other) = files.insert(module, source) {
            return Err(format!("{other} and {source} are the same module"));
        }
    }
    Ok(())
}

fn objects(directory: &Path) -> io::Result<Vec<String>> {
    let mut paths = fs::read_dir(directory)?
        .map(|entry| Ok(entry?.path().to_string_lossy().into_owned()))
        .collect::<io::Result<Vec<_>>>()?;
    paths.sort();
    Ok(paths)
}

fn compile_modules(compiler: &str, library: &Library, work: &Path) -> Result<i32, String> {
    let imports = work.join("imports");
    copy_by_module(&library.sources, &imports)?;
    let mut archived = library.flags.clone();
    archived.push(String::from("-lib"));
    for (index, source) in library.sources.iter().enumerate() {
        let directory = work.join(index.to_string());
        fs::create_dir_all(&directory).map_err(failed(&directory))?;
        let mut args = library.flags.clone();
        args.extend([
            format!("-I={}", imports.display()),
            source.clone(),
            String::from("-c"),
            String::from("-oq"),
            format!("-od={}", directory.display()),
        ]);
        let code = run(compiler, &args)?;
        if code != 0 {
            return Ok(code);
        }
        archived.extend(objects(&directory).map_err(failed(&directory))?);
    }
    archived.push(format!("-of={}", library.archive));
    run(compiler, &archived)
}

fn remove(directory: &Path) -> Result<(), String> {
    match fs::remove_dir_all(directory) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(failed(directory)(error)),
        _ => Ok(()),
    }
}

fn compile(args: &[String]) -> Result<i32, String> {
    let (first, forwarded) = args
        .split_first()
        .ok_or_else(|| format!("no {COMPILER}<ldmd2>"))?;
    let compiler = first
        .strip_prefix(COMPILER)
        .ok_or_else(|| format!("{first} is not {COMPILER}<ldmd2>"))?;
    let Some(library) = separable_library(forwarded, OS) else {
        return run(compiler, forwarded);
    };
    let work = PathBuf::from(format!("{}.modules", library.archive));
    remove(&work)?;
    let code = compile_modules(compiler, &library, &work);
    remove(&work)?;
    code
}

#[must_use]
#[inline]
pub fn run_process(args: &[String]) -> i32 {
    compile(args).unwrap_or_else(|error| {
        eprintln!("d_compile: {error}");
        1i32
    })
}
