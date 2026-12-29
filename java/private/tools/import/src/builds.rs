use crate::projects::Project;
use alloc::collections::{BTreeMap, BTreeSet};
use dx_lock::{Error, RESOLVER_TIMEOUT, Scratch};
use serde::de::DeserializeOwned;
use std::env;
use std::ffi::OsStr;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;

const CENTRAL: [&str; 2] = [
    "https://repo.maven.apache.org/maven2",
    "https://repo1.maven.org/maven2",
];

pub(crate) trait BuildTool {
    const BUILD_OUTPUT: &'static [&'static str];

    const NAME: &'static str;

    fn command(&self, scratch: &Scratch, folder: &Path, out: &Path) -> io::Result<Command>;

    fn copy_user_settings(&self, _scratch: &Scratch) -> io::Result<()> {
        Ok(())
    }

    fn is_plugin_build(&self, file: &str) -> bool;

    fn is_root(&self, folder: &Path) -> bool;

    fn java(&self) -> &Path;

    fn plugin_builds(&self, _out: &Path) -> Result<Vec<PathBuf>, Error> {
        Ok(Vec::new())
    }

    fn reason(&self, log: &str) -> String;

    fn refusal(&self, _folder: &Path) -> io::Result<Option<String>> {
        Ok(None)
    }
}

#[derive(Debug, Default)]
struct Found {
    covered: BTreeSet<String>,
    plugin_builds: Vec<String>,
    projects: Vec<Project>,
}

pub(crate) fn projects<Tool>(
    tool: &Tool,
    root: &Path,
    files: &[String],
) -> Result<Vec<Project>, Error>
where
    Tool: BuildTool,
{
    if files.is_empty() {
        return Ok(Vec::new());
    }
    let root = fs::canonicalize(root)
        .map_err(|error| Error::new(format!("{}: {error}", root.display())))?;
    let scratch = Scratch::new()?;
    let home = fs::canonicalize(scratch.home())
        .map_err(|error| Error::new(format!("{}: {error}", scratch.home().display())))?;
    tool.copy_user_settings(&scratch)
        .map_err(|error| Error::new(format!("copy the {} settings: {error}", Tool::NAME)))?;
    let mut found = Found::default();
    let mut builds: Vec<(String, Vec<&str>)> = builds(tool, &root, files).into_iter().collect();
    builds.sort_by_key(|(folder, _)| (folder.split('/').count(), folder.clone()));
    for (index, (folder, members)) in builds.into_iter().enumerate() {
        let (plugins, wanted): (Vec<&str>, Vec<&str>) = members
            .into_iter()
            .filter(|file| !found.covered.contains(*file))
            .partition(|file| found.is_plugin_build(tool, file));
        found
            .projects
            .extend(plugins.into_iter().map(|file| Project {
                file: file.to_owned(),
                makes_plugins: true,
                ..Project::default()
            }));
        if let Some(first) = wanted.first() {
            let error = found.read(tool, (&scratch, &home), &root, (index, &folder))?;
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
                    let makes_plugins = found.is_plugin_build(tool, file);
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
    fn is_plugin_build<Tool>(&self, tool: &Tool, file: &str) -> bool
    where
        Tool: BuildTool,
    {
        tool.is_plugin_build(file)
            || self.plugin_builds.iter().any(|folder| {
                file.strip_prefix(folder.as_str())
                    .is_some_and(|rest| rest.starts_with('/'))
            })
    }

    fn read<Tool>(
        &mut self,
        tool: &Tool,
        (scratch, home): (&Scratch, &Path),
        root: &Path,
        (index, folder): (usize, &str),
    ) -> Result<Option<String>, Error>
    where
        Tool: BuildTool,
    {
        let at = root.join(folder);
        let failed = |error: io::Error| {
            Error::new(format!(
                "prepare {} for {}: {error}",
                Tool::NAME,
                at.display()
            ))
        };
        if let Some(refusal) = tool.refusal(&at).map_err(failed)? {
            return Ok(Some(refusal));
        }
        let out = scratch.tmp().join(format!("build-{index}"));
        fs::create_dir_all(&out).map_err(failed)?;
        let mut command = tool.command(scratch, &at, &out).map_err(failed)?;
        let new_output: Vec<PathBuf> = Tool::BUILD_OUTPUT
            .iter()
            .map(|name| at.join(name))
            .filter(|path| !path.exists())
            .collect();
        let run = Scratch::run(&mut command, RESOLVER_TIMEOUT);
        for path in new_output.iter().filter(|path| path.is_dir()) {
            fs::remove_dir_all(path)
                .map_err(|error| Error::new(format!("remove {}: {error}", path.display())))?;
        }
        let mut projects: Vec<Project> = reports(&out, "project")?;
        for project in &mut projects {
            project.file = relative(root, Path::new(&project.file));
            project.jars = project
                .jars
                .iter()
                .map(|jar| real(Path::new(jar)))
                .filter(|jar| !jar.starts_with(home))
                .map(|jar| relative(root, &jar))
                .collect();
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
            tool.plugin_builds(&out)?
                .iter()
                .map(|build| relative(root, build)),
        );
        Ok(run.err().map(|error| {
            format!(
                "{}; {} ran with {}, set JAVA_HOME if the project needs another Java",
                tool.reason(&error.to_string()),
                Tool::NAME,
                tool.java().display()
            )
        }))
    }
}

pub(crate) fn file_name(file: &str) -> &str {
    split(file).1
}

fn split(file: &str) -> (&str, &str) {
    file.rsplit_once('/').unwrap_or(("", file))
}

fn builds<'file, Tool>(
    tool: &Tool,
    root: &Path,
    files: &'file [String],
) -> BTreeMap<String, Vec<&'file str>>
where
    Tool: BuildTool,
{
    let mut builds: BTreeMap<String, Vec<&str>> = BTreeMap::new();
    for file in files {
        let (own, _) = split(file);
        let folder = Path::new(own)
            .ancestors()
            .find(|folder| tool.is_root(&root.join(folder)))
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

fn real(path: &Path) -> PathBuf {
    fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

fn relative(root: &Path, path: &Path) -> String {
    let real = real(path);
    real.strip_prefix(root)
        .map_or_else(|_| real.display().to_string(), slashed)
}

pub(crate) fn name_once(projects: &mut [Project]) {
    let mut seen = [const { BTreeSet::new() }; 9];
    for project in projects {
        let lists = [
            &mut project.compiler_plugins,
            &mut project.excluded,
            &mut project.jars,
            &mut project.opt_ins,
            &mut project.options,
            &mut project.plugins,
            &mut project.repositories,
            &mut project.test_options,
            &mut project.unused,
        ];
        for (list, known) in lists.into_iter().zip(&mut seen) {
            list.retain(|name| known.insert(name.clone()));
        }
    }
}

pub(crate) fn copy_folder(from: &Path, to: &Path, is_wanted: fn(&Path) -> bool) -> io::Result<()> {
    if !from.is_dir() {
        return Ok(());
    }
    fs::create_dir_all(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        if is_wanted(&entry.path()) {
            copy_if_there(&entry.path(), &to.join(entry.file_name()))?;
        }
    }
    Ok(())
}

pub(crate) fn copy_if_there(from: &Path, to: &Path) -> io::Result<()> {
    if from.is_file() {
        let _bytes = fs::copy(from, to)?;
    }
    Ok(())
}

pub(crate) fn reports<T>(out: &Path, kind: &str) -> Result<Vec<T>, Error>
where
    T: DeserializeOwned,
{
    let failed =
        |error: &dyn core::fmt::Display| Error::new(format!("read {}: {error}", out.display()));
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
