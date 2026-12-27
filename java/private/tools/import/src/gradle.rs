use crate::projects::Project;
use alloc::collections::{BTreeMap, BTreeSet};
use dx_atomic_fs::write_scratch;
use dx_lock::{Error, RESOLVER_TIMEOUT, Scratch};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use std::env;
use std::ffi::OsStr;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;

const INIT_SCRIPT: &str = include_str!("dx.init.gradle");

const BUILD_FILES: [&str; 2] = ["build.gradle.kts", "build.gradle"];

const SETTINGS_FILES: [&str; 2] = ["settings.gradle.kts", "settings.gradle"];

const WRAPPER_JAR: &str = "gradle-wrapper.jar";

const WRAPPER_PROPERTIES: &str = "gradle-wrapper.properties";

const USER_FILES: [&str; 3] = ["gradle.properties", "init.gradle", "init.gradle.kts"];

const USER_SCRIPTS: &str = "init.d";

const SWITCHED_OFF: [&str; 5] = [
    "configuration-cache",
    "configureondemand",
    "unsafe.configuration-cache",
    "unsafe.isolated-projects",
    "vfs.watch",
];

const CENTRAL: [&str; 2] = [
    "https://repo.maven.apache.org/maven2",
    "https://repo1.maven.org/maven2",
];

#[derive(Debug)]
pub struct Gradle {
    pub home: Option<PathBuf>,
    pub java: PathBuf,
    pub wrapper_jar: PathBuf,
    pub wrapper_properties: PathBuf,
}

#[derive(Debug, Deserialize)]
struct PluginBuild {
    folder: PathBuf,
}

#[derive(Debug, Default)]
struct Found {
    covered: BTreeSet<String>,
    plugin_builds: Vec<String>,
    projects: Vec<Project>,
}

pub(crate) fn is_build_file(file: &str) -> bool {
    BUILD_FILES.contains(&split(file).1)
}

pub(crate) fn projects(
    gradle: &Gradle,
    root: &Path,
    files: &[String],
) -> Result<Vec<Project>, Error> {
    if files.is_empty() {
        return Ok(Vec::new());
    }
    let root = fs::canonicalize(root)
        .map_err(|error| Error::new(format!("{}: {error}", root.display())))?;
    let scratch = Scratch::new()?;
    copy_user_settings(gradle, &scratch.home())
        .map_err(|error| Error::new(format!("copy the Gradle settings: {error}")))?;
    let mut found = Found::default();
    let mut builds: Vec<(String, Vec<&str>)> = builds(&root, files).into_iter().collect();
    builds.sort_by_key(|(folder, _)| (folder.split('/').count(), folder.clone()));
    for (index, (folder, members)) in builds.into_iter().enumerate() {
        let (plugins, wanted): (Vec<&str>, Vec<&str>) = members
            .into_iter()
            .filter(|file| !found.covered.contains(*file))
            .partition(|file| found.is_plugin_build(file));
        found
            .projects
            .extend(plugins.into_iter().map(|file| Project {
                file: file.to_owned(),
                makes_plugins: true,
                ..Project::default()
            }));
        if let Some(first) = wanted.first() {
            let error = found.read(gradle, &scratch, &root, (index, &folder))?;
            let failed = error.is_some();
            if let Some(error) = error {
                found.projects.push(Project {
                    error: Some(error),
                    file: (*first).to_owned(),
                    listed: true,
                    ..Project::default()
                });
            }
            for file in wanted {
                if !failed && !found.covered.contains(file) {
                    let makes_plugins = found.is_plugin_build(file);
                    found.projects.push(Project {
                        file: file.to_owned(),
                        makes_plugins,
                        ..Project::default()
                    });
                }
            }
        }
    }
    Ok(found.projects)
}

impl Found {
    fn is_plugin_build(&self, file: &str) -> bool {
        file.split('/').any(|part| part == "buildSrc")
            || self.plugin_builds.iter().any(|folder| {
                file.strip_prefix(folder.as_str())
                    .is_some_and(|rest| rest.starts_with('/'))
            })
    }

    fn read(
        &mut self,
        gradle: &Gradle,
        scratch: &Scratch,
        root: &Path,
        (index, folder): (usize, &str),
    ) -> Result<Option<String>, Error> {
        let out = scratch.tmp().join(format!("build-{index}"));
        let mut command = prepare(gradle, scratch, &root.join(folder), &out)
            .map_err(|error| Error::new(format!("prepare Gradle for {folder}: {error}")))?;
        let run = Scratch::run(&mut command, RESOLVER_TIMEOUT);
        let mut projects: Vec<Project> = reports(&out, "project")?;
        for project in &mut projects {
            project.file = relative(root, Path::new(&project.file));
            project
                .jars
                .retain(|jar| !Path::new(jar).starts_with(scratch.home()));
            for jar in &mut project.jars {
                *jar = relative(root, Path::new(jar));
            }
            project
                .repositories
                .retain(|url| !CENTRAL.contains(&url.trim_end_matches('/')));
        }
        projects.sort_by_key(|project| (project.file.split('/').count(), project.file.clone()));
        name_once(&mut projects);
        self.covered
            .extend(projects.iter().map(|project| project.file.clone()));
        self.projects.extend(projects);
        self.plugin_builds.extend(
            reports::<PluginBuild>(&out, "build")?
                .iter()
                .map(|build| relative(root, &build.folder)),
        );
        Ok(run.err().map(|error| {
            format!(
                "{}; Gradle ran with {}, set JAVA_HOME if the project needs another Java",
                reason(&error.to_string()),
                gradle.java.display()
            )
        }))
    }
}

fn split(file: &str) -> (&str, &str) {
    file.rsplit_once('/').unwrap_or(("", file))
}

fn builds<'file>(root: &Path, files: &'file [String]) -> BTreeMap<String, Vec<&'file str>> {
    let mut builds: BTreeMap<String, Vec<&str>> = BTreeMap::new();
    for file in files {
        let (own, _) = split(file);
        let folder = Path::new(own)
            .ancestors()
            .find(|folder| {
                SETTINGS_FILES
                    .iter()
                    .any(|name| root.join(folder).join(name).is_file())
            })
            .map_or_else(|| own.to_owned(), slashed);
        builds.entry(folder).or_default().push(file);
    }
    builds
}

fn slashed(path: &Path) -> String {
    path.iter()
        .map(OsStr::to_string_lossy)
        .collect::<Vec<_>>()
        .join("/")
}

fn relative(root: &Path, path: &Path) -> String {
    let real = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    real.strip_prefix(root)
        .map_or_else(|_| real.display().to_string(), slashed)
}

fn name_once(projects: &mut [Project]) {
    let mut seen = [const { BTreeSet::new() }; 5];
    for project in projects {
        let lists = [
            &mut project.excluded,
            &mut project.jars,
            &mut project.plugins,
            &mut project.repositories,
            &mut project.unused,
        ];
        for (list, known) in lists.into_iter().zip(&mut seen) {
            list.retain(|name| known.insert(name.clone()));
        }
    }
}

fn copy_user_settings(gradle: &Gradle, home: &Path) -> io::Result<()> {
    let Some(from) = gradle.home.as_deref() else {
        return Ok(());
    };
    for name in USER_FILES {
        copy_if_there(&from.join(name), &home.join(name))?;
    }
    let scripts = from.join(USER_SCRIPTS);
    if !scripts.is_dir() {
        return Ok(());
    }
    let to = home.join(USER_SCRIPTS);
    fs::create_dir_all(&to)?;
    for entry in fs::read_dir(scripts)? {
        let entry = entry?;
        copy_if_there(&entry.path(), &to.join(entry.file_name()))?;
    }
    Ok(())
}

fn copy_if_there(from: &Path, to: &Path) -> io::Result<()> {
    if from.is_file() {
        let _bytes = fs::copy(from, to)?;
    }
    Ok(())
}

fn prepare(gradle: &Gradle, scratch: &Scratch, folder: &Path, out: &Path) -> io::Result<Command> {
    fs::create_dir_all(out)?;
    let jar = scratch.set().join(WRAPPER_JAR);
    let script = scratch.set().join("dx.init.gradle");
    let own = folder
        .join("gradle")
        .join("wrapper")
        .join(WRAPPER_PROPERTIES);
    let properties = if own.is_file() {
        &own
    } else {
        &gradle.wrapper_properties
    };
    write_scratch(&jar, &fs::read(&gradle.wrapper_jar)?)?;
    write_scratch(
        &scratch.set().join(WRAPPER_PROPERTIES),
        &fs::read(properties)?,
    )?;
    write_scratch(&script, INIT_SCRIPT.as_bytes())?;
    let mut command = Command::new(&gradle.java);
    let _command = command
        .current_dir(folder)
        .env("GRADLE_USER_HOME", scratch.home())
        .arg("-cp")
        .arg(&jar)
        .arg("org.gradle.wrapper.GradleWrapperMain")
        .args(["--no-daemon", "--quiet", "--continue", "--init-script"])
        .arg(&script)
        .arg("--project-cache-dir")
        .arg(scratch.home().join("project-cache"))
        .arg(format!("-Ddx.import.out={}", out.display()))
        .arg("-Dorg.gradle.dependency.verification=off")
        .args(SWITCHED_OFF.map(|name| format!("-Dorg.gradle.{name}=false")))
        .arg("dxImportProject");
    Ok(command)
}

fn reports<T>(out: &Path, kind: &str) -> Result<Vec<T>, Error>
where
    T: DeserializeOwned,
{
    let failed = |error: &dyn core::fmt::Display| {
        Error::new(format!(
            "read what Gradle found in {}: {error}",
            out.display()
        ))
    };
    let mut reports = Vec::new();
    for entry in fs::read_dir(out).map_err(|error| failed(&error))? {
        let entry = entry.map_err(|error| failed(&error))?;
        if entry.file_name().to_string_lossy().starts_with(kind) {
            let text = fs::read(entry.path()).map_err(|error| failed(&error))?;
            reports.push(serde_json::from_slice(&text).map_err(|error| failed(&error))?);
        }
    }
    Ok(reports)
}

fn reason(log: &str) -> String {
    let text = log
        .split_once("* What went wrong:")
        .map_or(log, |(_, rest)| {
            rest.split_once("* Try").map_or(rest, |(text, _)| text)
        });
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub(crate) fn user_home() -> Option<PathBuf> {
    env::var_os("GRADLE_USER_HOME")
        .map(PathBuf::from)
        .or_else(|| Some(env::home_dir()?.join(".gradle")))
}

pub(crate) fn project_java(fallback: PathBuf) -> PathBuf {
    let program = format!("java{}", env::consts::EXE_SUFFIX);
    let home = env::var_os("JAVA_HOME").map(|home| Path::new(&home).join("bin"));
    let path = env::var_os("PATH").unwrap_or_default();
    home.into_iter()
        .chain(env::split_paths(&path))
        .map(|folder| folder.join(&program))
        .find(|java| {
            java.is_file()
                && Scratch::run(Command::new(java).arg("-version"), RESOLVER_TIMEOUT).is_ok()
        })
        .unwrap_or(fallback)
}
