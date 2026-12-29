extern crate alloc;

mod android;
mod builds;
mod bundles;
mod catalog;
mod gradle;
mod merge;
mod projects;
mod sbt;
mod scala;
mod settings;
mod source_tree;

use dx_import::{Imported, Request};
use dx_lock::{Error, RESOLVER_TIMEOUT, Scratch};
pub use gradle::Gradle;
use projects::Output;
pub use sbt::Sbt;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Debug)]
pub struct Tools {
    pub gradle: Gradle,
    pub maven: Maven,
    pub sbt: Sbt,
}

#[derive(Debug)]
pub struct Maven {
    pub home: Option<PathBuf>,
    pub jar: PathBuf,
    pub java: PathBuf,
}

#[inline]
pub fn import(tools: &Tools, request: &Request) -> Result<Imported, Error> {
    let (catalog, builds): (Vec<String>, Vec<String>) = request
        .files
        .iter()
        .cloned()
        .partition(|file| file == merge::CATALOG);
    let existing = catalog
        .first()
        .map(|file| {
            std::fs::read_to_string(request.root.join(file))
                .map_err(|error| Error::new(format!("{file}: {error}")))
        })
        .transpose()?;
    let (gradle, others): (Vec<String>, Vec<String>) = builds
        .into_iter()
        .partition(|file| gradle::is_build_file(file));
    let (sbt, maven): (Vec<String>, Vec<String>) = others
        .into_iter()
        .partition(|file| sbt::is_build_file(file));
    let sbt: Vec<String> = sbt
        .into_iter()
        .filter(|file| sbt::is_project(file))
        .collect();
    let mut projects = maven_projects(&tools.maven, &request.root, &maven)?;
    projects.sort_by_key(|project| project.file.matches('/').count());
    projects.extend(builds::projects(&tools.gradle, &request.root, &gradle)?);
    projects.extend(builds::projects(&tools.sbt, &request.root, &sbt)?);
    let attributes = settings::apply(&mut projects, &settings::private_values());
    let android = android::targets(&request.root, &projects)?;
    let source_tree = source_tree::notes(&request.root, &projects)?;
    let mut imported = merge::imported(Output { projects }, existing.as_deref())?;
    imported.attributes = attributes;
    imported.files = android.files;
    imported.unmoved.extend(android.unmoved);
    imported.unmoved.extend(source_tree);
    Ok(imported)
}

fn maven_projects(
    maven: &Maven,
    root: &Path,
    files: &[String],
) -> Result<Vec<projects::Project>, Error> {
    if files.is_empty() {
        return Ok(Vec::new());
    }
    let scratch = Scratch::new()?;
    let mut command = Command::new(&maven.java);
    if let Some(home) = maven.home.as_deref() {
        let _command = command.arg(format!("-Duser.home={}", home.display()));
    }
    let _command = command
        .arg(format!("-Djava.io.tmpdir={}", scratch.tmp().display()))
        .arg("-jar")
        .arg(&maven.jar)
        .arg(root)
        .args(files);
    let stdout = Scratch::run(&mut command, RESOLVER_TIMEOUT)?;
    let output: Output = serde_json::from_slice(&stdout)
        .map_err(|error| Error::new(format!("the Maven reader wrote a broken result: {error}")))?;
    Ok(output.projects)
}

#[inline]
#[must_use]
pub fn run_process(args: &[String]) -> i32 {
    dx_lock::with_tools(
        "java_import",
        [
            "--gradle-wrapper",
            "--gradle-wrapper-properties",
            "--java",
            "--reader-jar",
            "--sbt-launcher",
        ],
        args,
        |[wrapper_jar, wrapper_properties, java, jar, launcher], rest| {
            let java = match dx_lock::real_path(&java) {
                Ok(java) => java,
                Err(error) => {
                    writeln!(io::stderr().lock(), "java_import: {error}").unwrap_or_default();
                    return 1;
                }
            };
            dx_import::run_process("java_import", rest, |request| {
                let project_java = builds::project_java(java.clone());
                let tools = Tools {
                    gradle: Gradle {
                        home: gradle::user_home(),
                        java: project_java.clone(),
                        wrapper_jar,
                        wrapper_properties,
                    },
                    maven: Maven {
                        home: None,
                        jar,
                        java,
                    },
                    sbt: Sbt {
                        home: sbt::user_home(),
                        java: project_java,
                        launcher,
                    },
                };
                import(&tools, request)
            })
        },
    )
}
