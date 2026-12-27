extern crate alloc;

mod catalog;
mod gradle;
mod merge;
mod projects;

use dx_import::{Imported, Request};
use dx_lock::{Error, RESOLVER_TIMEOUT, Scratch};
pub use gradle::Gradle;
use projects::Output;
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Debug)]
pub struct Tools {
    pub gradle: Gradle,
    pub maven: Maven,
}

#[derive(Debug)]
pub struct Maven {
    pub home: Option<PathBuf>,
    pub jar: PathBuf,
    pub java: PathBuf,
}

#[inline]
pub fn import(tools: &Tools, request: &Request) -> Result<Imported, Error> {
    let (gradle, maven): (Vec<String>, Vec<String>) = request
        .files
        .iter()
        .cloned()
        .partition(|file| gradle::is_build_file(file));
    let mut projects = maven_projects(&tools.maven, &request.root, &maven)?;
    projects.extend(gradle::projects(&tools.gradle, &request.root, &gradle)?);
    merge::imported(&Output { projects })
}

fn maven_projects(
    maven: &Maven,
    root: &Path,
    files: &[String],
) -> Result<Vec<projects::Project>, Error> {
    if files.is_empty() {
        return Ok(Vec::new());
    }
    let mut command = Command::new(&maven.java);
    if let Some(home) = maven.home.as_deref() {
        let _command = command.arg(format!("-Duser.home={}", home.display()));
    }
    let _command = command.arg("-jar").arg(&maven.jar).arg(root).args(files);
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
        ],
        args,
        |[wrapper_jar, wrapper_properties, java, jar], rest| {
            dx_import::run_process("java_import", rest, |request| {
                let tools = Tools {
                    gradle: Gradle {
                        home: gradle::user_home(),
                        java: gradle::project_java(java.clone()),
                        wrapper_jar,
                        wrapper_properties,
                    },
                    maven: Maven {
                        home: None,
                        jar,
                        java,
                    },
                };
                import(&tools, request)
            })
        },
    )
}
