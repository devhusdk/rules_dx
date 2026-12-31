use crate::engine::TEMP_VARS;
use crate::host::{Call, Host, Piped};
use crate::spawn::{self, Output};
use quality_worker::Inputs;
use std::ffi::OsString;
use std::io::{self, BufReader};
use std::path::{Path, PathBuf};
use std::process::ChildStdin;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::thread;

const SERVE: &str = "--dx-serve";
const PACKAGES: &str = "node_modules";
const REQUEST_ENV: &str = "DX_";
const CALLS_PER_SERVER: u32 = 64;
const MOST_IDLE: usize = 4;
const MOST_HELD_PER_MILLE: u32 = 500;

static IDLE: Mutex<Vec<Server>> = Mutex::new(Vec::new());

#[derive(PartialEq, Eq)]
struct Launch {
    cwd: PathBuf,
    env: Vec<(OsString, OsString)>,
    program: OsString,
}

struct Server {
    launch: Launch,
    pipes: Piped<ChildStdin>,
    _process: spawn::Service,
    seen: Inputs,
    calls: u32,
}

impl Server {
    fn start(launch: Launch) -> io::Result<Self> {
        let argv = [launch.program.clone(), OsString::from(SERVE)];
        let (process, stdin, stdout) = spawn::start(&argv, &launch.cwd, &launch.env)?;
        Ok(Self {
            launch,
            pipes: Piped::new(BufReader::new(stdout), stdin),
            _process: process,
            seen: Inputs::new(),
            calls: 0,
        })
    }

    fn stale(&self, inputs: &Inputs, reloads: &[String]) -> bool {
        inputs.iter().any(|(path, digest)| {
            !reloaded(path, reloads) && self.seen.get(path).is_some_and(|loaded| loaded != digest)
        })
    }
}

fn reloaded(path: &str, reloads: &[String]) -> bool {
    !path.split('/').any(|part| part == PACKAGES)
        && reloads.iter().any(|suffix| path.ends_with(suffix.as_str()))
}

fn keep(servers: &mut Vec<Server>, server: Server) {
    let most = thread::available_parallelism().map_or(1, |cpus| cpus.get().min(MOST_IDLE));
    servers.push(server);
    while servers.len() > most {
        drop(servers.remove(0));
    }
    while servers.len() > 1
        && servers
            .iter()
            .map(|idle| u32::from(idle.pipes.held()))
            .sum::<u32>()
            > MOST_HELD_PER_MILLE
    {
        let largest = servers
            .iter()
            .enumerate()
            .max_by_key(|entry| entry.1.pipes.held())
            .map_or(0, |entry| entry.0);
        drop(servers.remove(largest));
    }
}

fn idle() -> MutexGuard<'static, Vec<Server>> {
    IDLE.lock().unwrap_or_else(PoisonError::into_inner)
}

pub(crate) struct Servers<'request> {
    exec_root: &'request Path,
    inputs: &'request Inputs,
}

impl<'request> Servers<'request> {
    pub(crate) const fn new(exec_root: &'request Path, inputs: &'request Inputs) -> Self {
        Self { exec_root, inputs }
    }

    fn take(&self, launch: Launch, reloads: &[String]) -> io::Result<Server> {
        let found = {
            let mut servers = idle();
            servers.retain(|server| !server.stale(self.inputs, reloads));
            servers
                .iter()
                .position(|server| server.launch == launch)
                .map(|index| servers.remove(index))
        };
        found.map_or_else(|| Server::start(launch), Ok)
    }
}

impl Host for Servers<'_> {
    fn call(&self, call: &Call<'_>) -> io::Result<Option<Output>> {
        let Some((program, args)) = call.argv.split_first() else {
            return Ok(None);
        };
        let launch = Launch {
            cwd: self.exec_root.to_path_buf(),
            env: call
                .env
                .iter()
                .filter(|pair| {
                    let name = pair.0.to_string_lossy();
                    !name.starts_with(REQUEST_ENV) && !TEMP_VARS.contains(&name.as_ref())
                })
                .cloned()
                .collect(),
            program: program.clone(),
        };
        let mut server = self.take(launch, call.serve.unwrap_or_default())?;
        let answer = server.pipes.call(&Call {
            argv: args,
            ..*call
        })?;
        server.seen.extend(
            self.inputs
                .iter()
                .map(|(path, digest)| (path.clone(), digest.clone())),
        );
        server.calls = server.calls.saturating_add(1);
        if answer.is_some() && server.calls < CALLS_PER_SERVER {
            keep(&mut idle(), server);
        }
        Ok(answer)
    }
}
