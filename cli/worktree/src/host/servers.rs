use super::{DEFAULT_RAM_PERCENT, Heap, SHUTDOWN_TIMEOUT, Server};
use core::iter;
use core::mem;
use dx_path::host::Os;
use dx_path_resolve::lookup;
use dx_process_core::lifecycle::{CapturePolicy, Descendants, EnvPolicy, SpawnSpec};
use std::env;
use std::ffi::OsString;
use std::path::{Path, PathBuf};

#[must_use]
#[inline]
pub fn hold(server: &Server, total: u64, idle: Option<bool>, footprint: u64) -> u64 {
    if idle == Some(true) {
        return footprint;
    }
    let percent = match server.heap_ceiling {
        Some(Heap::Bytes(bytes)) => return bytes,
        Some(Heap::RamPercent(percent)) => percent,
        None => DEFAULT_RAM_PERCENT,
    };
    total.saturating_mul(percent).checked_div(100).unwrap_or(0)
}

#[must_use]
#[inline]
pub fn nested(server: &Server) -> bool {
    server.output_user_root.as_deref().is_some_and(|root| {
        let text = root.to_string_lossy();
        let parts: Vec<&str> = text
            .split(['/', '\\'])
            .filter(|part| !part.is_empty())
            .collect();
        match *parts.as_slice() {
            [.., "nested", "u"] => true,
            [.., drive, home, "u"] => is_drive(drive) && is_windows_home(home),
            _ => false,
        }
    })
}

const fn is_drive(part: &str) -> bool {
    matches!(*part.as_bytes(), [letter, b':'] if letter.is_ascii_alphabetic())
}

fn is_windows_home(part: &str) -> bool {
    part.strip_prefix('n')
        .is_some_and(|hash| hash.len() == 6 && hash.bytes().all(|byte| byte.is_ascii_hexdigit()))
}

fn flag_value(args: &str, flag: &str, os: Os) -> Option<PathBuf> {
    if os == Os::Windows {
        windows_flag_value(args, flag)
    } else {
        ps_flag_value(args, flag)
    }
}

pub(super) fn windows_flag_value(line: &str, flag: &str) -> Option<PathBuf> {
    let key = format!("{flag}=");
    let value = windows_args(line)
        .into_iter()
        .find_map(|arg| arg.strip_prefix(&key).map(str::to_owned))?;
    non_empty_path(&value)
}

fn ps_flag_value(args: &str, flag: &str) -> Option<PathBuf> {
    let (_, rest) = args.split_once(&format!(" {flag}="))?;
    let value = rest.split_once(" --").map_or(rest, |(value, _)| value);
    non_empty_path(value)
}

fn non_empty_path(value: &str) -> Option<PathBuf> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(PathBuf::from(trimmed))
    }
}

pub(super) fn windows_args(line: &str) -> Vec<String> {
    let mut args = Vec::new();
    let mut arg = String::new();
    let mut in_arg = false;
    let mut quoted = false;
    let mut chars = line.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            '\\' => {
                let mut count = 1usize;
                while chars.next_if_eq(&'\\').is_some() {
                    count = count.saturating_add(1);
                }
                in_arg = true;
                if chars.next_if_eq(&'"').is_some() {
                    arg.extend(iter::repeat_n('\\', count >> 1));
                    if count.is_multiple_of(2) {
                        quoted = !quoted;
                    } else {
                        arg.push('"');
                    }
                } else {
                    arg.extend(iter::repeat_n('\\', count));
                }
            }
            '"' => {
                quoted = !quoted;
                in_arg = true;
            }
            ' ' | '\t' if !quoted => {
                if in_arg {
                    args.push(mem::take(&mut arg));
                    in_arg = false;
                }
            }
            _ => {
                arg.push(ch);
                in_arg = true;
            }
        }
    }
    if in_arg {
        args.push(arg);
    }
    args
}

pub(super) fn server_from(pid: u32, rss_bytes: u64, args: &str, os: Os) -> Option<Server> {
    let padded = format!(" {}", args.trim_start());
    if !padded.contains("A-server.jar") {
        return None;
    }
    let tokens = if os == Os::Windows {
        windows_args(&padded)
    } else {
        padded.split_whitespace().map(str::to_owned).collect()
    };
    Some(Server {
        heap_ceiling: heap_ceiling(&tokens),
        install_base: flag_value(&padded, "--install_base", os),
        output_base: flag_value(&padded, "--output_base", os),
        output_user_root: flag_value(&padded, "--output_user_root", os),
        pid,
        rss_bytes,
        workspace: flag_value(&padded, "--workspace_directory", os),
    })
}

pub(super) fn heap_ceiling(tokens: &[String]) -> Option<Heap> {
    let mut bytes = None;
    let mut percent = None;
    for token in tokens.iter().take_while(|token| *token != "-jar") {
        if let Some(size) = token.strip_prefix("-Xmx") {
            bytes = jvm_size(size).or(bytes);
        }
        if let Some(value) = token.strip_prefix("-XX:MaxRAMPercentage=") {
            percent = value
                .split('.')
                .next()
                .and_then(|whole| whole.parse::<u64>().ok())
                .filter(|whole| *whole <= 100)
                .or(percent);
        }
    }
    bytes
        .map(Heap::Bytes)
        .or_else(|| percent.map(Heap::RamPercent))
}

fn jvm_size(text: &str) -> Option<u64> {
    let lower = text.to_ascii_lowercase();
    let (digits, shift) = [("k", 10u32), ("m", 20), ("g", 30), ("t", 40)]
        .iter()
        .find_map(|&(unit, shift)| lower.strip_suffix(unit).map(|digits| (digits, shift)))
        .unwrap_or((lower.as_str(), 0));
    if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    digits
        .parse::<u64>()
        .ok()?
        .checked_mul(1u64.checked_shl(shift)?)
}

#[cfg(unix)]
pub(super) fn parse_servers(text: &str) -> Vec<Server> {
    let mut servers = Vec::new();
    for raw in text.lines() {
        let line = raw.trim();
        let mut parts = line.splitn(3, char::is_whitespace);
        let (Some(pid), Some(rss), Some(args)) = (parts.next(), parts.next(), parts.next()) else {
            continue;
        };
        let (Ok(pid_value), Ok(rss_value)) = (pid.parse::<u32>(), rss.parse::<u64>()) else {
            continue;
        };
        servers.extend(server_from(
            pid_value,
            rss_value.saturating_mul(1024),
            args,
            Os::host(),
        ));
    }
    servers
}

pub(super) fn shutdown_spec(bazel: &Path, opts: &[&str], workspace: &Path) -> SpawnSpec {
    let mut argv: Vec<OsString> = vec![bazel.as_os_str().to_owned()];
    argv.extend(opts.iter().map(OsString::from));
    argv.push("--noblock_for_lock".into());
    argv.push("shutdown".into());
    SpawnSpec::new(
        argv,
        CapturePolicy::new(1 << 16i32),
        workspace.to_path_buf(),
        Descendants::Detachable,
        EnvPolicy::Inherited { extra: Vec::new() },
        SHUTDOWN_TIMEOUT,
    )
}

pub(super) fn shutdown_argv(
    bazel: &Path,
    startup_opts: &[&str],
    server: &Server,
) -> Option<Vec<OsString>> {
    let base = server.output_base.as_deref()?;
    let root = server.output_user_root.as_deref()?;
    let mut argv: Vec<OsString> = vec![bazel.as_os_str().to_owned()];
    argv.extend(startup_opts.iter().map(OsString::from));
    let mut flag = |name: &str, value: &Path| {
        let mut arg = OsString::from(format!("--{name}="));
        arg.push(value.as_os_str());
        argv.push(arg);
    };
    flag("output_user_root", root);
    flag("output_base", base);
    argv.push("--noblock_for_lock".into());
    argv.push("shutdown".into());
    Some(argv)
}

#[cfg(unix)]
pub(super) fn list_servers() -> Option<String> {
    list_servers_with("ps")
}

#[cfg(unix)]
pub(super) fn list_servers_with(ps: &str) -> Option<String> {
    dx_process::probe(ps, ["-eo", "pid=,rss=,args="])
}

pub(super) fn find_bazel() -> Option<PathBuf> {
    lookup::find_in(
        &env::var_os("PATH")?,
        &["bazel", "bazelisk", "bazel.exe", "bazelisk.exe"],
    )
}
