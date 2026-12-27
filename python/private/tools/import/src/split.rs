use crate::merge::Merged;
use crate::{MANIFEST, Tools, lock, manifest, sources};
use alloc::collections::BTreeMap;
use dx_import::Unmoved;
use dx_import::code::Project;
use dx_lock::Error;
use toml_edit::DocumentMut;

const ROOT: &str = "root";
const SHARED: &str = "shared";

type Files = Vec<(String, Project)>;

struct Set {
    files: Files,
    folders: Vec<String>,
}

pub(crate) fn split(
    tools: &Tools,
    base: &DocumentMut,
    settings: &Merged,
    projects: Files,
) -> Result<Option<(Merged, Vec<Unmoved>)>, Error> {
    let mut folders: BTreeMap<String, Files> = BTreeMap::new();
    for (file, project) in projects {
        let folder = sources::project_folder(&file).to_owned();
        folders.entry(folder).or_default().push((file, project));
    }
    folders.retain(|_, files| {
        files
            .iter()
            .any(|(_, project)| !project.packages.is_empty())
    });
    if folders.len() < 2 {
        return Ok(None);
    }
    let fits = |files: &Files| {
        let (mut part, _) = settings.with(files.clone());
        part.only_this_python = true;
        let text = manifest::text(base.clone(), &part)?;
        match lock::uv_lock(tools, &part, &text) {
            Ok(_) => Ok(true),
            Err(error) if lock::has_no_solution(&error) => Ok(false),
            Err(error) => Err(error),
        }
    };
    let mut sets: Vec<Set> = Vec::new();
    for (folder, files) in folders {
        let mut joined = false;
        for set in &mut sets {
            let both = [set.files.clone(), files.clone()].concat();
            if fits(&both)? {
                set.files = both;
                set.folders.push(folder.clone());
                joined = true;
                break;
            }
        }
        if joined {
            continue;
        }
        if !fits(&files)? {
            return Ok(None);
        }
        sets.push(Set {
            files,
            folders: vec![folder],
        });
    }
    Ok((sets.len() > 1).then(|| groups(settings, sets)))
}

fn groups(settings: &Merged, sets: Vec<Set>) -> (Merged, Vec<Unmoved>) {
    let mut merged = settings.clone();
    let mut unmoved = Vec::new();
    let mut made = Vec::new();
    for set in sets {
        let name = group_name(&set.folders, &merged.conflicts);
        let (part, left) = settings.with(set.files);
        unmoved.extend(left);
        merged.locked.extend(part.locked);
        for mut package in part.packages {
            package.groups = [name.clone()].into();
            merged.packages.push(package);
        }
        let folders: Vec<String> = set
            .folders
            .into_iter()
            .map(|folder| {
                if folder.is_empty() {
                    ".".to_owned()
                } else {
                    folder
                }
            })
            .collect();
        made.push(format!("{name} ({})", folders.join(", ")));
        merged.conflicts.push((name, folders));
    }
    unmoved.push(Unmoved {
        file: MANIFEST.to_owned(),
        line: None,
        next: format!(
            "their versions exclude each other; dx made the dependency groups {}",
            made.join(" and ")
        ),
        what: "one list with the packages of all folders".to_owned(),
    });
    (merged, unmoved)
}

fn group_name(folders: &[String], taken: &[(String, Vec<String>)]) -> String {
    let words = match folders {
        [folder] => folder
            .rsplit('/')
            .next()
            .unwrap_or_default()
            .split(|c: char| !c.is_ascii_alphanumeric())
            .filter(|word| !word.is_empty())
            .collect::<Vec<_>>()
            .join("-")
            .to_ascii_lowercase(),
        _ => SHARED.to_owned(),
    };
    let base = if words.is_empty() { ROOT } else { &words };
    let mut name = base.to_owned();
    let mut count = 2u32;
    while taken.iter().any(|(other, _)| *other == name) {
        name = format!("{base}-{count}");
        count += 1;
    }
    name
}
