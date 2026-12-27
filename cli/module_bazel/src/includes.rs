use alloc::collections::BTreeSet;
use core::error;
use core::fmt::{Debug, Display, Formatter};

use crate::repo_names::RepoNames;
use crate::types::{ModuleError, Value};
use crate::{MODULE_BAZEL, ModuleFile};
use dx_error::{DxError, Location};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LoadError<E> {
    Parse(DxError),
    Read(E),
}

impl<E> LoadError<E> {
    #[inline]
    #[must_use]
    pub fn into_error<F: FnOnce(DxError) -> E>(self, parse: F) -> E {
        match self {
            Self::Read(error) => error,
            Self::Parse(error) => parse(error),
        }
    }
}

impl<E: Display> Display for LoadError<E> {
    #[inline]
    fn fmt(&self, f: &mut Formatter<'_>) -> core::fmt::Result {
        match *self {
            Self::Read(ref error) => error.fmt(f),
            Self::Parse(ref error) => Display::fmt(error, f),
        }
    }
}

impl<E: Debug + Display> error::Error for LoadError<E> {}

#[inline]
pub fn load_with_includes<E>(
    root_text: &str,
    read_include: &dyn Fn(&str) -> Result<String, E>,
) -> Result<Vec<ModuleFile>, LoadError<E>> {
    Ok(load_with_includes_labeled(root_text, read_include)?
        .into_iter()
        .map(|(_, file)| file)
        .collect())
}

#[inline]
pub fn load_with_includes_labeled<E>(
    root_text: &str,
    read_include: &dyn Fn(&str) -> Result<String, E>,
) -> Result<Vec<(Option<String>, ModuleFile)>, LoadError<E>> {
    let mut files = Vec::new();
    let mut seen = BTreeSet::new();
    collect_module(root_text, None, read_include, &mut seen, &mut files)?;
    RepoNames::share(&mut files);
    Ok(files)
}

pub(crate) fn workspace_label_parts(label: &str) -> Option<Result<(&str, &str), ()>> {
    let (package, file) = label.strip_prefix("//")?.split_once(':')?;
    let bad =
        |part: &str| part.is_empty() || part == "." || part == ".." || part.contains(['\\', ':']);
    let package_bad = !package.is_empty() && package.split('/').any(bad);
    if package_bad || file.split('/').any(bad) {
        return Some(Err(()));
    }
    Some(Ok((package, file)))
}

#[inline]
pub fn label_path(label: &str) -> Result<String, String> {
    if label.starts_with('@') {
        return Err(format!(
            "{label} is not a //package:file label in the main repository"
        ));
    }
    match workspace_label_parts(label) {
        None => Err(format!("{label} is not //package:file")),
        Some(Err(())) => Err(format!("{label} leaves the workspace")),
        Some(Ok(("", file))) => Ok(file.to_owned()),
        Some(Ok((package, file))) => Ok(format!("{package}/{file}")),
    }
}

fn include_parts(label: &str) -> Result<(&str, &str), String> {
    if label.starts_with('@') {
        return Err(format!(
            "include {label} is not a //package:file label; Bazel accepts only // labels in include"
        ));
    }
    let (package, file) = match workspace_label_parts(label) {
        None => return Err(format!("include {label} is not //package:file")),
        Some(Err(())) => return Err(format!("include {label} leaves the workspace")),
        Some(Ok(parts)) => parts,
    };
    let name = file.rsplit('/').next().unwrap_or(file);
    if !name.ends_with(".MODULE.bazel") || name.starts_with('.') {
        return Err(format!("include {label} must name a .MODULE.bazel file"));
    }
    Ok((package, file))
}

#[inline]
pub fn include_rel(module_dir: &str, label: &str) -> Result<String, String> {
    let (package, file) = include_parts(label)?;
    let mut rel = module_dir.to_owned();
    let parts: [&str; 2] = (package, file).into();
    for part in parts {
        if !part.is_empty() {
            if !rel.is_empty() {
                rel.push('/');
            }
            rel.push_str(part);
        }
    }
    Ok(rel)
}

pub(crate) fn module_place(label: Option<&str>) -> Location {
    match label {
        Some(label) => Location::new(label_path(label).unwrap_or_else(|_| label.to_owned())),
        None => Location::new(MODULE_BAZEL),
    }
}

fn collect_module<E>(
    text: &str,
    label: Option<&str>,
    read_include: &dyn Fn(&str) -> Result<String, E>,
    seen: &mut BTreeSet<String>,
    files: &mut Vec<(Option<String>, ModuleFile)>,
) -> Result<(), LoadError<E>> {
    let problem = |message: String, line: Option<usize>| {
        LoadError::Parse(
            DxError::failure(message).with_location(Some(module_place(label).with_line(line))),
        )
    };
    let refused = |error: &ModuleError| {
        let message = match label {
            Some(parent) => format!("{parent}: {error}"),
            None => error.to_string(),
        };
        problem(message, error.line())
    };
    let module = ModuleFile::parse(text).map_err(|error| refused(&error))?;
    if let Some(error) = module.repos.unreadable() {
        return Err(refused(error));
    }
    let mut labels = Vec::new();
    for call in module.calls_named("include") {
        match call
            .positional
            .first()
            .or_else(|| call.arg("label"))
            .and_then(Value::as_str_literal)
        {
            Some(include) => {
                let _unused6 = include_parts(&include.value).map_err(|error| {
                    problem(
                        format!("{error} at MODULE.bazel line {}", call.line),
                        Some(call.line),
                    )
                })?;
                labels.push((include.value.clone(), call.line));
            }
            None => {
                return Err(problem(
                    format!(
                        "include at MODULE.bazel line {} needs a string literal label",
                        call.line
                    ),
                    Some(call.line),
                ));
            }
        }
    }
    files.push((label.map(str::to_owned), module));
    for (include, line) in labels {
        if !seen.insert(include.clone()) {
            return Err(problem(
                format!("MODULE.bazel includes {include} more than once"),
                Some(line),
            ));
        }
        let included = read_include(&include).map_err(LoadError::Read)?;
        collect_module(&included, Some(&include), read_include, seen, files)?;
    }
    Ok(())
}
