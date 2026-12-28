use std::fs;
use std::io;
use std::path::Path;

use dx_module_bazel::{
    Call, ModuleFile, Value, include_rel, is_release_override, load_with_includes,
};

use dx_error::code::ErrorCode;

use crate::protocol::{LaunchError, Route, SHIM_VERSION, version_is_valid};
use crate::spec::SPEC_FILE;

const RULES_DX: &str = "rules_dx";

fn read(path: &Path) -> io::Result<String> {
    let bytes = fs::read(path)?;
    Ok(String::from_utf8_lossy(&bytes)
        .trim_start_matches('\u{feff}')
        .replace('\t', " "))
}

fn read_module(module: &Path) -> Result<String, LaunchError> {
    read(module)
        .map_err(|error| LaunchError::failure(format!("cannot read {}: {error}", module.display())))
}

pub(crate) fn own_version(module: &Path) -> Result<Option<String>, LaunchError> {
    let Ok(file) = ModuleFile::parse(&read_module(module)?) else {
        return Ok(None);
    };
    Ok(file
        .calls_named("module")
        .find(|call| call.str("name") == Some(RULES_DX))
        .and_then(|call| call.str("version"))
        .filter(|version| version_is_valid(version))
        .map(str::to_owned))
}

pub(crate) fn route(module: &Path, release_base: Option<&str>) -> Result<Route, LaunchError> {
    let text = read_module(module)?;
    let read_include = |label: &str| {
        let rel = include_rel("", label)?;
        read(&module.with_file_name(&rel)).map_err(|error| format!("{rel}: {error}"))
    };
    let Ok(files) = load_with_includes(&text, &read_include) else {
        return Ok(Route::Bazel {
            own: module.with_file_name(SPEC_FILE).is_file(),
        });
    };
    pick(&files, release_base).ok_or_else(|| {
        LaunchError::of(ErrorCode::InvalidConfig, format!(
            "{} has no bazel_dep for rules_dx; add bazel_dep(name = \"{RULES_DX}\", version = \"{SHIM_VERSION}\") to it, then run dx again",
            module.display()
        ))
    })
}

fn pick(files: &[ModuleFile], release_base: Option<&str>) -> Option<Route> {
    let calls = || files.iter().flat_map(ModuleFile::calls);
    let named = |name: &'static str| {
        calls().filter(move |call| call.name == name && call.str("name") == Some(RULES_DX))
    };
    if named("module").next().is_some() {
        return Some(Route::Bazel { own: true });
    }
    let bazel = Some(Route::Bazel { own: false });
    if files.iter().any(computes_a_dep) {
        return bazel;
    }
    let mut deps = named("bazel_dep");
    let dep = deps.next()?;
    if deps.next().is_some() {
        return bazel;
    }
    let mut version = dep.arg("version");
    let mut archives = Vec::new();
    for change in calls().filter(|call| overrides_rules_dx(call)) {
        match change.name.as_str() {
            "single_version_override" => version = change.arg("version").or(version),
            "archive_override" => archives.push(change),
            _ => return bazel,
        }
    }
    version
        .and_then(Value::as_str_literal)
        .map(|literal| literal.value.as_str())
        .filter(|version| {
            version_is_valid(version)
                && archives
                    .iter()
                    .all(|call| is_release_override(call, version, release_base))
        })
        .map_or(bazel, |version| {
            Some(Route::Module {
                version: version.to_owned(),
            })
        })
}

fn computes_a_dep(file: &ModuleFile) -> bool {
    let Ok(reads) = file.identifier_reads() else {
        return true;
    };
    let all: usize = reads
        .iter()
        .filter(|&(name, _)| declares_a_dep(name))
        .map(|(_, count)| count)
        .sum();
    let literal = file
        .calls()
        .iter()
        .filter(|call| declares_a_dep(&call.name))
        .filter_map(|call| call.str("name").or_else(|| call.str("module_name")))
        .count();
    all > literal
}

fn declares_a_dep(name: &str) -> bool {
    name == "bazel_dep" || name.ends_with("_override")
}

fn overrides_rules_dx(call: &Call) -> bool {
    call.name.ends_with("_override") && call.str("module_name") == Some(RULES_DX)
}
