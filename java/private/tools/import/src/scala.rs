use crate::projects::Project;
use alloc::collections::BTreeMap;
use dx_import::Unmoved;
use mvn_version::ComparableVersion;

const GROUP: &str = "org.scala-lang";

pub(crate) fn settle(projects: &mut [Project]) -> (Option<String>, Vec<Unmoved>) {
    let mut uses: BTreeMap<String, (usize, ComparableVersion, String)> = BTreeMap::new();
    for version in projects.iter().filter(|p| is_built(p)).filter_map(version) {
        let newest = ComparableVersion::new(&version);
        let found = uses
            .entry(binary(&version))
            .or_insert_with(|| (0, ComparableVersion::new(&version), version.clone()));
        found.0 += 1;
        if newest > found.1 {
            found.1 = newest;
            found.2 = version;
        }
    }
    let Some((chosen, (_, _, full))) = uses
        .into_iter()
        .max_by(|(_, left), (_, right)| (left.0, &left.1).cmp(&(right.0, &right.1)))
    else {
        return (None, Vec::new());
    };
    let mut unmoved = Vec::new();
    for project in projects.iter_mut().filter(|p| is_built(p)) {
        let Some(other) = version(project).filter(|found| binary(found) != chosen) else {
            continue;
        };
        unmoved.push(Unmoved {
            file: project.file.clone(),
            line: None,
            what: format!(
                "{} builds with Scala {other}, and the workspace builds with Scala {}, so its libraries were not imported",
                project.module.as_deref().unwrap_or("one project"),
                minor(&full)
            ),
            next: "add the libraries you need for both by hand".to_owned(),
        });
        project.boms.clear();
        project.libraries.clear();
        project.managed.clear();
    }
    (Some(minor(&full)), unmoved)
}

fn is_built(project: &Project) -> bool {
    project.listed && !project.makes_plugins && project.error.is_none()
}

fn version(project: &Project) -> Option<String> {
    let library = |artifact: &str| {
        project
            .libraries
            .iter()
            .find(|library| library.group == GROUP && library.artifact == artifact)
            .and_then(|library| library.version.clone())
    };
    project
        .scala
        .clone()
        .or_else(|| library("scala3-library_3"))
        .or_else(|| library("scala-library"))
        .filter(|version| version.starts_with(|first: char| first.is_ascii_digit()))
}

fn minor(version: &str) -> String {
    version.split('.').take(2).collect::<Vec<_>>().join(".")
}

fn binary(version: &str) -> String {
    if version.starts_with("3.") {
        "3".to_owned()
    } else {
        minor(version)
    }
}
