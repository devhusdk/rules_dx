use crate::Drain;
use core::time::Duration;
use dx_test_scratch::KillOnDrop;
use std::io::{BufRead as _, BufReader};
use std::path::Path;
use std::process::{Command, Stdio};

const READY: &str = "dx-web-serve ready url=http://";

#[derive(Debug)]
pub struct WebServer {
    pub child: KillOnDrop,
    pub port: u16,
}

impl WebServer {
    #[must_use]
    #[inline]
    #[track_caller]
    pub fn start(serve: &Path, args: &[&str]) -> Self {
        let mut child = Command::new(serve)
            .arg("--port=0")
            .args(args)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap_or_else(|error| panic!("spawn {}: {error}", serve.display()));
        let stderr = Drain::start(child.stderr.take().expect("piped stderr"));
        let stdout = child.stdout.take().expect("piped stdout");
        let ready = dx_test_wait::within("the ready line", Duration::from_secs(30), move || {
            let mut line = String::new();
            BufReader::new(stdout)
                .read_line(&mut line)
                .map(|_read| line)
        });
        let line = match ready {
            Ok(Ok(line)) => line,
            Ok(Err(error)) => format!("read error: {error}"),
            Err(timeout) => timeout,
        };
        let Some(port) = ready_port(&line) else {
            drop(child.kill());
            drop(child.wait());
            panic!(
                "{} gave no ready line, only {line:?}; stderr:\n{}",
                serve.display(),
                stderr.text()
            );
        };
        drop(stderr);
        Self {
            child: KillOnDrop::new(child),
            port,
        }
    }

    #[must_use]
    #[inline]
    pub fn url(&self, path: &str) -> String {
        format!("http://127.0.0.1:{}{path}", self.port)
    }

    #[inline]
    pub fn stop(mut self) {
        self.child.stop().expect("stop the web server");
    }
}

fn ready_port(line: &str) -> Option<u16> {
    let authority = line.strip_prefix(READY)?.split('/').next()?;
    authority.rsplit(':').next()?.parse().ok()
}
