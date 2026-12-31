use crate::bundles;
use crate::catalog;
use crate::projects::{Key, Library, Output, Project};
use crate::scala;
use alloc::collections::{BTreeMap, BTreeSet};
use dx_import::{Imported, Unmoved};
use dx_lock::Error;
use mvn_version::ComparableVersion;

const SHOWN: usize = 12;

pub(crate) const CATALOG: &str = "gradle/libs.versions.toml";

const OPTIONS_FILE: &str = "kotlinc/BUILD.bazel";

const OPTIONS_FLAG: &str = "common --@rules_dx//kotlin:kotlinc_opts=//gradle/kotlinc:options";

const GENERATED_COMPILER_PLUGINS: &[&str] = &["kotlin-compose-compiler-plugin"];

const STDLIB: &str = "kotlin.";

const ANDROID_PLUGINS: [&str; 2] = ["com.android.application", "com.android.library"];

const BUILT_IN_PLUGINS: [&str; 9] = [
    "maven-clean-plugin",
    "maven-compiler-plugin",
    "maven-deploy-plugin",
    "maven-failsafe-plugin",
    "maven-install-plugin",
    "maven-jar-plugin",
    "maven-resources-plugin",
    "maven-source-plugin",
    "maven-surefire-plugin",
];

#[derive(Debug)]
pub(crate) struct Entry {
    pub(crate) bom: bool,
    pub(crate) exclusions: BTreeSet<String>,
    pub(crate) key: Key,
    pub(crate) pinned: bool,
    pub(crate) version: String,
}

pub(crate) fn imported(mut output: Output, existing: Option<&str>) -> Result<Imported, Error> {
    let (scala, mut left_out) = scala::settle(&mut output.projects);
    let output = &output;
    let unfetched: BTreeSet<&str> = output
        .projects
        .iter()
        .flat_map(|project| project.unfetched.iter().map(String::as_str))
        .collect();
    if !unfetched.is_empty() {
        return Err(Error::new(format!(
            "the import stopped because it could not fetch these, and what it writes would miss libraries:\n{}\nrun it again when the repository answers",
            unfetched.into_iter().collect::<Vec<_>>().join("\n")
        )));
    }
    let listed = || output.projects.iter().filter(|project| project.listed);
    let failures: Vec<(&Project, &str)> = listed()
        .filter_map(|project| Some((project, project.error.as_deref()?)))
        .collect();
    if failures.len() == listed().count() {
        return Err(Error::new(
            failures
                .iter()
                .map(|(project, error)| format!("{}: {error}", project.file))
                .collect::<Vec<_>>()
                .join("\n"),
        ));
    }
    let mut unmoved: Vec<Unmoved> = failures
        .iter()
        .map(|(project, error)| {
            note(
                &project.file,
                format!("the file could not be read: {error}"),
                "add its libraries by hand",
            )
        })
        .collect();
    unmoved.append(&mut left_out);
    let boms = merged(output, |project| &project.boms, true, &mut unmoved);
    let libraries = merged(output, |project| &project.libraries, false, &mut unmoved);
    let used: BTreeSet<String> = output
        .projects
        .iter()
        .flat_map(|project| &project.libraries)
        .map(Library::module)
        .collect();
    for project in &output.projects {
        notes(project, &used, &mut unmoved);
        unlisted_processors(project, &used, &mut unmoved);
    }
    let entries: Vec<Entry> = boms.into_iter().chain(libraries).collect();
    let bundles = bundles::bundles(output, &entries);
    let excluded = reactor_modules(output);
    let manifest = match existing {
        Some(existing) => catalog::amended(existing, &entries, &bundles, &excluded)
            .map_err(|error| Error::new(format!("{CATALOG}: {error}")))?,
        None => catalog::text(&entries, &bundles, &excluded),
    };
    let declared: BTreeSet<&str> = output
        .projects
        .iter()
        .flat_map(|project| &project.repositories)
        .map(String::as_str)
        .collect();
    let modules =
        java_lock::modules(&manifest).map_err(|error| Error::new(format!("{CATALOG}: {error}")))?;
    let repositories = java_lock::own_repositories(declared, modules.iter().map(String::as_str));
    let options = options(output);
    Ok(Imported {
        bazelrc: options.iter().map(|_| OPTIONS_FLAG.to_owned()).collect(),
        extra: options
            .map(|text| (OPTIONS_FILE.to_owned(), text))
            .into_iter()
            .collect(),
        manifest,
        repositories,
        unmoved,
        toolchains: scala
            .map(|version| ("scala".to_owned(), version))
            .into_iter()
            .collect(),
        ..Imported::default()
    })
}

fn options(output: &Output) -> Option<String> {
    let opt_ins: BTreeSet<&str> = output
        .projects
        .iter()
        .flat_map(|project| &project.opt_ins)
        .map(String::as_str)
        .filter(|name| name.starts_with(STDLIB))
        .collect();
    if opt_ins.is_empty() {
        return None;
    }
    let lines: String = opt_ins
        .iter()
        .flat_map(|name| ["        \"", name, "\",\n"])
        .collect();
    Some(format!(
        "load(\"@rules_dx//kotlin:defs.bzl\", \"kotlinc_options\")\n\n\
         kotlinc_options(\n    \
         name = \"options\",\n    \
         visibility = [\"//visibility:public\"],\n    \
         x_jsr_305 = \"strict\",\n    \
         x_optin = [\n{lines}    ],\n\
         )\n"
    ))
}

fn reactor_modules(output: &Output) -> Vec<String> {
    let maven = output
        .projects
        .iter()
        .filter(|project| project.listed)
        .all(|project| project.file.ends_with("pom.xml"));
    if !maven {
        return Vec::new();
    }
    let used: BTreeSet<&String> = output
        .projects
        .iter()
        .flat_map(|project| &project.test_projects)
        .collect();
    used.into_iter().cloned().collect()
}

fn note(file: &str, what: String, next: &str) -> Unmoved {
    Unmoved {
        file: file.to_owned(),
        line: None,
        next: next.to_owned(),
        what,
    }
}

fn unfixed(version: Option<&str>) -> Option<String> {
    let Some(version) = version else {
        return Some("has no version".to_owned());
    };
    if version.contains("${") {
        return Some(format!("has the version {version}, which nothing sets"));
    }
    if version.ends_with("-SNAPSHOT") {
        return Some(format!("uses the snapshot {version}"));
    }
    let range = version.starts_with(['[', '('])
        || version.ends_with('+')
        || matches!(version, "LATEST" | "RELEASE")
        || version.starts_with("latest.");
    range.then(|| format!("asks for any version in {version}"))
}

fn merged(
    output: &Output,
    pick: fn(&Project) -> &Vec<Library>,
    bom: bool,
    unmoved: &mut Vec<Unmoved>,
) -> Vec<Entry> {
    let own: BTreeSet<&str> = output
        .projects
        .iter()
        .filter_map(|project| project.module.as_deref())
        .collect();
    let mut grouped: BTreeMap<Key, Vec<(&Project, &Library, &str)>> = BTreeMap::new();
    for project in &output.projects {
        for library in pick(project) {
            if own.contains(library.module().as_str()) {
                continue;
            }
            let version = library.version.as_deref();
            if let Some(problem) = unfixed(version) {
                let (cause, next) = library.unresolved.as_deref().map_or_else(
                    || (String::new(), "add it with a fixed version"),
                    |reason| {
                        (
                            format!(", because Gradle could not resolve it: {reason}"),
                            "fix the access to the repository and run this again",
                        )
                    },
                );
                unmoved.push(at(
                    project,
                    library,
                    format!("{} {problem}{cause}", library.module()),
                    next,
                ));
            } else if let Some(version) = version {
                let mut key = library.key();
                if bom {
                    key.packaging = None;
                }
                grouped
                    .entry(key)
                    .or_default()
                    .push((project, library, version));
            }
        }
    }
    grouped
        .into_iter()
        .filter_map(|(key, uses)| {
            let newest = uses
                .iter()
                .map(|&(_, _, version)| version)
                .max_by_key(|version| ComparableVersion::new(version))?;
            let shared = uses
                .iter()
                .map(|(_, library, _)| library.exclusions.iter().cloned().collect::<BTreeSet<_>>())
                .reduce(|left, right| &left & &right)
                .unwrap_or_default();
            for &(project, library, version) in &uses {
                if version != newest {
                    unmoved.push(at(
                        project,
                        library,
                        format!("{} {version} becomes {newest}", key.module),
                        "one catalog holds one version of a library, the newest one",
                    ));
                }
                let dropped: Vec<&str> = library
                    .exclusions
                    .iter()
                    .filter(|exclusion| !shared.contains(*exclusion))
                    .map(String::as_str)
                    .collect();
                if !dropped.is_empty() {
                    unmoved.push(at(
                        project,
                        library,
                        format!(
                            "only this use of {} excludes {}",
                            key.module,
                            list(&dropped)
                        ),
                        "add the exclusion in the catalog if every module can do without it",
                    ));
                }
            }
            Some(Entry {
                bom,
                exclusions: shared,
                pinned: uses.iter().any(|(_, library, _)| library.pinned),
                version: newest.to_owned(),
                key,
            })
        })
        .collect()
}

fn at(project: &Project, library: &Library, what: String, next: &str) -> Unmoved {
    Unmoved {
        line: library.line,
        ..note(library.file.as_deref().unwrap_or(&project.file), what, next)
    }
}

fn list(names: &[&str]) -> String {
    let shown = names
        .iter()
        .take(SHOWN)
        .copied()
        .collect::<Vec<_>>()
        .join(", ");
    match names.len().saturating_sub(SHOWN) {
        0 => shown,
        more => format!("{shown} and {more} more"),
    }
}

fn unlisted_processors(project: &Project, used: &BTreeSet<String>, unmoved: &mut Vec<Unmoved>) {
    let names: BTreeSet<&str> = project
        .processors
        .iter()
        .chain(&project.test_processors)
        .filter(|name| !used.contains(*name))
        .map(String::as_str)
        .collect();
    if !names.is_empty() {
        let names: Vec<&str> = names.into_iter().collect();
        unmoved.push(note(
            &project.file,
            format!("annotation processors: {}", list(&names)),
            "add each to the version catalog and to its annotationProcessor bundle",
        ));
    }
}

fn notes(project: &Project, used: &BTreeSet<String>, unmoved: &mut Vec<Unmoved>) {
    let file = project.file.as_str();
    if project.makes_plugins {
        unmoved.push(note(
            file,
            format!(
                "{} builds plugins for Gradle or sbt, so it was not imported",
                project.module.as_deref().unwrap_or("it")
            ),
            "use a Bazel rule for the ones you still need",
        ));
        return;
    }
    if !project.listed {
        unmoved.push(note(
            file,
            "no other project lists this one, so it was not imported".to_owned(),
            "add its libraries by hand if you build it",
        ));
        return;
    }
    let plugins: Vec<&str> = project
        .plugins
        .iter()
        .map(String::as_str)
        .filter(|plugin| !BUILT_IN_PLUGINS.contains(plugin))
        .filter(|plugin| project.android.is_none() || !ANDROID_PLUGINS.contains(plugin))
        .collect();
    if !plugins.is_empty() {
        unmoved.push(note(
            file,
            format!("build plugins: {}", list(&plugins)),
            "use a Bazel rule for the ones you still need",
        ));
    }
    if project.native_build {
        unmoved.push(note(
            file,
            "externalNativeBuild was not imported".to_owned(),
            "write cc_library targets for its C and C++ code",
        ));
    }
    if !project.unwired_processors.is_empty() {
        let names: Vec<&str> = project
            .unwired_processors
            .iter()
            .map(String::as_str)
            .collect();
        unmoved.push(note(
            file,
            format!("annotation processors no target runs: {}", list(&names)),
            "declare each with kt_ksp_plugin or java_plugin and list it in plugins of the targets that need it",
        ));
    }
    let compiler_plugins: Vec<&str> = project
        .compiler_plugins
        .iter()
        .map(String::as_str)
        .filter(|plugin| !GENERATED_COMPILER_PLUGINS.contains(plugin))
        .collect();
    if !compiler_plugins.is_empty() {
        unmoved.push(note(
            file,
            format!("Kotlin compiler plugins: {}", list(&compiler_plugins)),
            "declare each with kt_compiler_plugin and list it in plugins of the targets that need it",
        ));
    }
    if !project.options.is_empty() {
        let names: Vec<&str> = project.options.iter().map(String::as_str).collect();
        unmoved.push(note(
            file,
            format!("compiler options: {}", list(&names)),
            "set them as javacopts of the targets that need them",
        ));
    }
    if !project.kotlin_options.is_empty() {
        let names: Vec<&str> = project.kotlin_options.iter().map(String::as_str).collect();
        unmoved.push(note(
            file,
            format!("Kotlin compiler options: {}", list(&names)),
            "set them as kotlinc_opts of the targets that need them",
        ));
    }
    if !project.test_options.is_empty() {
        let names: Vec<&str> = project.test_options.iter().map(String::as_str).collect();
        unmoved.push(note(
            file,
            format!("test JVM settings: {}", list(&names)),
            "set them as jvm_flags or env of the test targets that need them",
        ));
    }
    if !project.filtered.is_empty() {
        let names: Vec<&str> = project.filtered.iter().map(String::as_str).collect();
        unmoved.push(note(
            file,
            format!(
                "Maven fills in the placeholders of {}, and Bazel packs them as written",
                list(&names)
            ),
            "write the values there, or generate the files with a Bazel rule",
        ));
    }
    let library_markers: Vec<&str> = project
        .opt_ins
        .iter()
        .map(String::as_str)
        .filter(|name| !name.starts_with(STDLIB))
        .collect();
    if !library_markers.is_empty() {
        unmoved.push(note(
            file,
            format!("Kotlin opt-ins: {}", list(&library_markers)),
            "set them as x_optin of a kotlinc_options target and name it in kotlinc_opts of the targets that need them",
        ));
    }
    let managed: Vec<&str> = project
        .managed
        .iter()
        .map(String::as_str)
        .filter(|library| {
            library
                .rsplit_once(':')
                .is_none_or(|(module, _)| !used.contains(module))
        })
        .collect();
    if !managed.is_empty() {
        unmoved.push(note(
            file,
            format!(
                "versions of libraries that no project uses directly: {}",
                list(&managed)
            ),
            "add the ones you want to pin",
        ));
    }
    let secret: Vec<&str> = project
        .repositories
        .iter()
        .map(String::as_str)
        .filter(|url| java_lock::has_credentials(url))
        .collect();
    if !secret.is_empty() {
        unmoved.push(note(
            file,
            format!("repositories with credentials in the URL: {}", list(&secret)),
            "dx does not write credentials to MODULE.bazel; add these to repositories of maven.install yourself",
        ));
    }
    let unused: Vec<&str> = project
        .unused
        .iter()
        .map(String::as_str)
        .filter(|module| !used.contains(*module))
        .collect();
    if !unused.is_empty() {
        unmoved.push(note(
            file,
            format!("libraries of build tools: {}", list(&unused)),
            "add the ones a Bazel rule needs",
        ));
    }
    if !project.excluded.is_empty() {
        let names: Vec<&str> = project.excluded.iter().map(String::as_str).collect();
        unmoved.push(note(
            file,
            format!("every library excludes {}", list(&names)),
            "add the exclusions in the catalog to the libraries that bring them in",
        ));
    }
    for jar in &project.jars {
        unmoved.push(note(
            file,
            format!("{jar} is a jar on disk"),
            "add it with java_import",
        ));
    }
    for library in &project.system {
        unmoved.push(at(
            project,
            library,
            format!("{} is a jar on disk", library.module()),
            "add it with java_import",
        ));
    }
    for (profile, libraries) in &project.profiles {
        let names: Vec<&str> = libraries.iter().map(String::as_str).collect();
        unmoved.push(note(
            file,
            format!("the profile {profile} is off and adds {}", list(&names)),
            "add the ones you need",
        ));
    }
}
