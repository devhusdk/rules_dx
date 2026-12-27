use crate::builds::{BuildTool, copy_folder, copy_if_there, file_name};
use dx_atomic_fs::write_scratch;
use dx_lock::Scratch;
use std::env;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;

const BUILD_FILE: &str = "build.sbt";

const SCRIPT: &str = include_str!("dx.import.sbt");

const NOT_PROJECTS: [&str; 2] = ["project", "sbt-test"];

const PROPERTIES: &str = "project/build.properties";

const SWITCHED_OFF: [&str; 3] = ["color", "server.autostart", "supershell"];

#[derive(Debug)]
pub struct Sbt {
    pub home: Option<PathBuf>,
    pub java: PathBuf,
    pub launcher: PathBuf,
}

pub(crate) fn is_build_file(file: &str) -> bool {
    file_name(file) == BUILD_FILE
}

pub(crate) fn is_project(file: &str) -> bool {
    !file.split('/').any(|part| NOT_PROJECTS.contains(&part))
}

pub(crate) fn user_home() -> Option<PathBuf> {
    Some(env::home_dir()?.join(".sbt"))
}

impl BuildTool for Sbt {
    const BUILD_OUTPUT: &'static [&'static str] =
        &["project", "project/project", "project/target", "target"];

    const NAME: &'static str = "sbt";

    fn command(&self, scratch: &Scratch, folder: &Path, out: &Path) -> io::Result<Command> {
        let line = if version(folder)?.is_some_and(|version| version.starts_with("1.")) {
            "1.0"
        } else {
            "2"
        };
        let base = scratch.home().join(line);
        write_scratch(&base.join("dx.import.sbt"), SCRIPT.as_bytes())?;
        if let Some(home) = self.home.as_deref() {
            let own = home.join(line);
            copy_folder(&own, &base, is_settings)?;
            copy_folder(&own.join("plugins"), &base.join("plugins"), is_settings)?;
            copy_if_there(&home.join("repositories"), &base.join("repositories"))?;
        }
        let mut command = Command::new(&self.java);
        let _command = command.current_dir(folder);
        if let Some(home) = self.home.as_deref() {
            let _command = command.arg(format!(
                "-Dsbt.boot.directory={}",
                home.join("boot").display()
            ));
        }
        let _command = command
            .arg(format!("-Dsbt.global.base={}", base.display()))
            .arg(format!("-Ddx.import.out={}", out.display()))
            .args(SWITCHED_OFF.map(|name| format!("-Dsbt.{name}=false")))
            .arg("-jar")
            .arg(&self.launcher)
            .arg("dxImportProject");
        Ok(command)
    }

    fn is_plugin_build(&self, _file: &str) -> bool {
        false
    }

    fn is_root(&self, folder: &Path) -> bool {
        folder.join(PROPERTIES).is_file()
    }

    fn java(&self) -> &Path {
        &self.java
    }

    fn reason(&self, log: &str) -> String {
        let errors: Vec<&str> = log
            .lines()
            .filter_map(|line| line.strip_prefix("[error]"))
            .map(str::trim)
            .filter(|line| !line.starts_with("at "))
            .collect();
        if errors.is_empty() {
            log.trim().to_owned()
        } else {
            errors.join(" ")
        }
    }

    fn refusal(&self, folder: &Path) -> io::Result<Option<String>> {
        Ok(version(folder)?
            .filter(|version| version.starts_with("0."))
            .map(|version| format!("dx reads sbt 1 and newer, and the project uses {version}")))
    }
}

fn is_settings(file: &Path) -> bool {
    file.extension().is_some_and(|extension| extension == "sbt")
}

fn version(folder: &Path) -> io::Result<Option<String>> {
    let properties = match fs::read_to_string(folder.join(PROPERTIES)) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        read => read?,
    };
    Ok(properties.lines().find_map(|line| {
        let (name, value) = line.split_once('=')?;
        (name.trim() == "sbt.version").then(|| value.trim().to_owned())
    }))
}
