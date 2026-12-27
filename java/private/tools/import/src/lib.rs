extern crate alloc;

mod catalog;
mod merge;
mod projects;

use dx_import::{Imported, Request};
use dx_lock::{Error, RESOLVER_TIMEOUT, Scratch};
use projects::Output;
use std::path::PathBuf;
use std::process::Command;

#[derive(Debug)]
pub struct Tools {
    pub home: Option<PathBuf>,
    pub jar: PathBuf,
    pub java: PathBuf,
}

#[inline]
pub fn import(tools: &Tools, request: &Request) -> Result<Imported, Error> {
    let mut command = Command::new(&tools.java);
    if let Some(home) = tools.home.as_deref() {
        let _command = command.arg(format!("-Duser.home={}", home.display()));
    }
    let _command = command
        .arg("-jar")
        .arg(&tools.jar)
        .arg(&request.root)
        .args(&request.files);
    let stdout = Scratch::run(&mut command, RESOLVER_TIMEOUT)?;
    let output: Output = serde_json::from_slice(&stdout)
        .map_err(|error| Error::new(format!("the Maven reader wrote a broken result: {error}")))?;
    merge::imported(&output)
}

#[inline]
#[must_use]
pub fn run_process(args: &[String]) -> i32 {
    dx_lock::with_tools(
        "java_import",
        ["--java", "--reader-jar"],
        args,
        |[java, jar], rest| {
            let tools = Tools {
                home: None,
                jar,
                java,
            };
            dx_import::run_process("java_import", rest, |request| import(&tools, request))
        },
    )
}
