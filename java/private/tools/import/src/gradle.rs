use crate::builds::{BuildTool, copy_folder, copy_if_there, file_name, reports};
use dx_atomic_fs::write_scratch;
use dx_lock::{Error, Scratch};
use serde::Deserialize;
use std::env;
use std::ffi::OsString;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;

const INIT_SCRIPT: &str = include_str!("dx.init.gradle");

const ANDROID_SDK: [&str; 2] = ["ANDROID_HOME", "ANDROID_SDK_ROOT"];

const BUILD_FILES: [&str; 2] = ["build.gradle.kts", "build.gradle"];

const SETTINGS_FILES: [&str; 2] = ["settings.gradle.kts", "settings.gradle"];

const WRAPPER_JAR: &str = "gradle-wrapper.jar";

const WRAPPER_PROPERTIES: &str = "gradle-wrapper.properties";

const USER_FILES: [&str; 3] = ["gradle.properties", "init.gradle", "init.gradle.kts"];

const USER_SCRIPTS: &str = "init.d";

const SWITCHED_OFF: [&str; 6] = [
    "configuration-cache",
    "configureondemand",
    "parallel",
    "unsafe.configuration-cache",
    "unsafe.isolated-projects",
    "vfs.watch",
];

const JAVA_OPTIONS: &str = "JDK_JAVA_OPTIONS";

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

pub(crate) fn is_build_file(file: &str) -> bool {
    BUILD_FILES.contains(&file_name(file))
}

impl BuildTool for Gradle {
    const BUILD_OUTPUT: &'static [&'static str] =
        &[".gradle", "build", "buildSrc/.gradle", "buildSrc/build"];

    const NAME: &'static str = "Gradle";

    fn command(&self, scratch: &Scratch, folder: &Path, out: &Path) -> io::Result<Command> {
        let jar = scratch.set().join(WRAPPER_JAR);
        let script = scratch.set().join("dx.init.gradle");
        let own = folder
            .join("gradle")
            .join("wrapper")
            .join(WRAPPER_PROPERTIES);
        let properties = if own.is_file() {
            &own
        } else {
            &self.wrapper_properties
        };
        write_scratch(&jar, &fs::read(&self.wrapper_jar)?)?;
        write_scratch(
            &scratch.set().join(WRAPPER_PROPERTIES),
            &fs::read(properties)?,
        )?;
        write_scratch(&script, INIT_SCRIPT.as_bytes())?;
        let mut command = Command::new(&self.java);
        if ANDROID_SDK.iter().all(|name| env::var_os(name).is_none()) {
            let sdk = scratch.home().join("android-sdk");
            fs::create_dir_all(&sdk)?;
            let _command = command.env(ANDROID_SDK[0], sdk);
        }
        let _command = command
            .current_dir(folder)
            .env("GRADLE_USER_HOME", scratch.home())
            .env(JAVA_OPTIONS, java_options(env::var_os(JAVA_OPTIONS)))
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

    fn copy_user_settings(&self, scratch: &Scratch) -> io::Result<()> {
        let Some(from) = self.home.as_deref() else {
            return Ok(());
        };
        let home = scratch.home();
        for name in USER_FILES {
            copy_if_there(&from.join(name), &home.join(name))?;
        }
        copy_folder(
            &from.join(USER_SCRIPTS),
            &home.join(USER_SCRIPTS),
            Path::is_file,
        )
    }

    fn is_plugin_build(&self, file: &str) -> bool {
        file.split('/').any(|part| part == "buildSrc")
    }

    fn is_root(&self, folder: &Path) -> bool {
        SETTINGS_FILES
            .iter()
            .any(|name| folder.join(name).is_file())
    }

    fn java(&self) -> &Path {
        &self.java
    }

    fn plugin_builds(&self, out: &Path) -> Result<Vec<PathBuf>, Error> {
        Ok(reports::<PluginBuild>(out, "build")?
            .into_iter()
            .map(|build| build.folder)
            .collect())
    }

    fn reason(&self, log: &str) -> String {
        let own = log
            .lines()
            .filter(|line| !line.starts_with("NOTE: Picked up JDK_JAVA_OPTIONS:"))
            .collect::<Vec<_>>()
            .join("\n");
        let text = own
            .split_once("* What went wrong:")
            .map_or(own.as_str(), |(_, rest)| {
                rest.split_once("* Try").map_or(rest, |(text, _)| text)
            });
        text.split_whitespace().collect::<Vec<_>>().join(" ")
    }
}

// Why: the Gradle JVMs live for one import, so C2 compilation costs more than it saves.
// Why: stopping at the first tier shrinks the code cache to 48 MB, which a large build fills.
fn java_options(set: Option<OsString>) -> OsString {
    let mut options = OsString::from("-XX:TieredStopAtLevel=1 -XX:ReservedCodeCacheSize=240m");
    if let Some(set) = set {
        options.push(" ");
        options.push(set);
    }
    options
}

pub(crate) fn user_home() -> Option<PathBuf> {
    env::var_os("GRADLE_USER_HOME")
        .map(PathBuf::from)
        .or_else(|| Some(env::home_dir()?.join(".gradle")))
}
