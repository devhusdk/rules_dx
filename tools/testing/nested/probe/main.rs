use std::env;
use std::fs::{self, OpenOptions};
use std::io::{self, Read as _, Write as _};
use std::path::Path;
use std::process::ExitCode;
use std::thread;

fn code(arg: Option<&String>) -> ExitCode {
    ExitCode::from(arg.and_then(|code| code.parse::<u8>().ok()).unwrap_or(0))
}

fn run(args: &[String]) -> Result<ExitCode, String> {
    let me = env::current_exe().map_err(|error| format!("current_exe: {error}"))?;
    if me.file_stem().is_some_and(|stem| stem == "real-bazel") {
        let log = me.with_extension("log");
        let cwd = env::current_dir().map_err(|error| format!("cwd: {error}"))?;
        let line = format!(
            "{}|{}|{}\n",
            cwd.display(),
            env::var("TEST_TMPDIR").unwrap_or_else(|_| "unset".to_owned()),
            args.join(" ")
        );
        OpenOptions::new()
            .create(true)
            .append(true)
            .open(log)
            .and_then(|mut file| file.write_all(line.as_bytes()))
            .map_err(|error| format!("record call: {error}"))?;
        for arg in args {
            if let Some(rules_log) = arg.strip_prefix("--experimental_workspace_rules_log_file=") {
                fs::write(rules_log, "").map_err(|error| format!("rules log: {error}"))?;
            }
        }
        #[cfg(target_os = "linux")]
        if args.last().is_some_and(|arg| arg == "shutdown") {
            linger::end_main_thread_of_the_server()
                .map_err(|error| format!("shutdown: {error}"))?;
        }
        return Ok(ExitCode::SUCCESS);
    }
    match args.first().map(String::as_str) {
        None => {
            let mut out = io::stdout().lock();
            for (key, value) in env::vars() {
                writeln!(out, "{key}={value}").map_err(|error| format!("env: {error}"))?;
            }
            Ok(ExitCode::SUCCESS)
        }
        Some("hold") => {
            let mut out = io::stdout().lock();
            writeln!(out, "held")
                .and_then(|()| out.flush())
                .map_err(|error| format!("hold: {error}"))?;
            drop(out);
            let _bytes = io::stdin()
                .read_to_end(&mut Vec::new())
                .map_err(|error| format!("hold: {error}"))?;
            Ok(ExitCode::SUCCESS)
        }
        Some("stall") => {
            let ready = args.get(1).ok_or("stall: name the file to create")?;
            writeln!(io::stdout(), "built")
                .and_then(|()| writeln!(io::stderr(), "fetching"))
                .and_then(|()| fs::write(ready, ""))
                .map_err(|error| format!("stall: {error}"))?;
            while Path::new(ready).exists() {
                thread::park();
            }
            Ok(ExitCode::SUCCESS)
        }
        #[cfg(target_os = "linux")]
        Some("linger") => linger::serve().map_err(|error| format!("linger: {error}")),
        Some("emit") => {
            writeln!(io::stderr(), "{}", args.get(1).map_or("", String::as_str))
                .map_err(|error| format!("emit: {error}"))?;
            Ok(code(args.get(2)))
        }
        Some("echo") => {
            let mut out = io::stdout().lock();
            for input in io::stdin().lines() {
                let text = input.map_err(|error| format!("echo: {error}"))?;
                writeln!(out, "{text}")
                    .and_then(|()| out.flush())
                    .map_err(|error| format!("echo: {error}"))?;
            }
            Ok(ExitCode::SUCCESS)
        }
        Some("get") => {
            writeln!(io::stdout(), "{{}}").map_err(|error| format!("get: {error}"))?;
            Ok(ExitCode::SUCCESS)
        }
        Some("exit") => Ok(code(args.get(1))),
        Some(other) => {
            writeln!(io::stderr(), "nested probe: unknown mode {other}")
                .map_err(|error| format!("unknown mode: {error}"))?;
            Ok(ExitCode::from(2))
        }
    }
}

#[cfg(target_os = "linux")]
mod linger {
    use core::ffi::{c_int, c_long};
    use std::fs;
    use std::io::{self, Read as _, Write as _};
    use std::os::unix::net::{UnixListener, UnixStream};
    use std::path::Path;
    use std::process::{self, ExitCode};
    use std::thread;

    const SOCKET: &str = "shutdown.sock";

    #[cfg(target_arch = "x86_64")]
    const SYS_EXIT: c_long = 60;
    #[cfg(target_arch = "aarch64")]
    const SYS_EXIT: c_long = 93;

    unsafe extern "C" {
        fn syscall(number: c_long, ...) -> c_long;
    }

    pub(super) fn end_main_thread_of_the_server() -> io::Result<()> {
        if Path::new(SOCKET).exists() {
            let _bytes = UnixStream::connect(SOCKET)?.read_to_end(&mut Vec::new())?;
        }
        Ok(())
    }

    pub(super) fn serve() -> io::Result<ExitCode> {
        let listener = UnixListener::bind(SOCKET)?;
        let _holder = thread::spawn(|| {
            drop(io::stdin().read_to_end(&mut Vec::new()));
            process::abort();
        });
        let mut out = io::stdout().lock();
        writeln!(out, "held")?;
        out.flush()?;
        drop(out);
        let (client, _) = listener.accept()?;
        let _announcer = thread::spawn(move || {
            while !main_thread_ended() {
                thread::yield_now();
            }
            drop(client);
        });
        let status: c_int = 0;
        // SAFETY: the exit system call ends only the calling thread, whose stack no other thread borrows.
        let _never = unsafe { syscall(SYS_EXIT, status) };
        Err(io::Error::last_os_error())
    }

    fn main_thread_ended() -> bool {
        fs::read_to_string("/proc/self/stat").is_ok_and(|stat| {
            stat.rsplit_once(')')
                .is_some_and(|(_, rest)| rest.trim_start().starts_with('Z'))
        })
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    run(&args).unwrap_or_else(|error| {
        drop(writeln!(io::stderr(), "nested probe: {error}"));
        ExitCode::FAILURE
    })
}
