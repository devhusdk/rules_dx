use crate::constants::HOME_MARKER;
use crate::manifest::{Expect, at};
use crate::paths::{canonical, markers, miss_marker};
use crate::session::Outcome;
use dx_digest::sha256_hex;
use dx_path::host::Os;
use dx_testing::CommandExt as _;
use serde_json::Value;
use serde_json::json;
use std::env::consts::EXE_SUFFIX;
use std::fs;
use std::fs::OpenOptions;
use std::path::Path;
use std::path::PathBuf;
use std::process::Command;

const MANUAL: &[&str] = &["manual"];

const NETWORK_TAGS: &[&str] = &["manual", "requires-network"];

const UNIX_HOME: &str = "test \"$${DX_HOME_CONFIG:-absent}\" = present || { echo dx-hermetic: home config $${DX_HOME_CONFIG:-absent} >&2; exit 1; }; echo present > $@";

const UNIX_NETWORK: &str = "exec 3<>/dev/tcp/1.1.1.1/443 && echo connected > $@";

const WINDOWS_NETWORK: &str = "try { $$null = New-Object System.Net.Sockets.TcpClient('1.1.1.1', 443); Set-Content -Path '$@' -Value connected } catch { $$e = $$_.Exception; if ($$e.InnerException) { $$e = $$e.InnerException }; [Console]::Error.WriteLine('connect failed: os error ' + $$e.NativeErrorCode); exit 1 }";

#[derive(Debug, Eq, PartialEq)]
pub struct LeakTarget {
    pub cmd: String,
    pub name: &'static str,
    pub tags: &'static [&'static str],
}

#[must_use]
#[inline]
pub const fn leak_cmd_attr(os: Os) -> &'static str {
    match os {
        Os::Windows => "cmd_ps",
        _ => "cmd",
    }
}

#[must_use]
#[inline]
pub fn leak_targets(os: Os, tool: &str) -> Vec<LeakTarget> {
    let (ambient, home, network) = match os {
        Os::Windows => (
            format!("{tool} --version | Out-File -FilePath '$@'; exit $$LASTEXITCODE"),
            format!(
                "if ($$env:DX_HOME_CONFIG -eq 'present') {{ Set-Content -Path '$@' -Value present }} else {{ [Console]::Error.WriteLine('{HOME_MARKER}'); exit 1 }}"
            ),
            WINDOWS_NETWORK,
        ),
        _ => (
            format!("{tool} --version > $@"),
            UNIX_HOME.to_owned(),
            UNIX_NETWORK,
        ),
    };
    vec![
        LeakTarget {
            cmd: ambient,
            name: "ambient_tool",
            tags: MANUAL,
        },
        LeakTarget {
            cmd: home,
            name: "home_config",
            tags: MANUAL,
        },
        LeakTarget {
            cmd: network.to_owned(),
            name: "network",
            tags: NETWORK_TAGS,
        },
    ]
}

fn starlark_list(items: &[&str]) -> String {
    if let [only] = items {
        format!("[\"{only}\"]")
    } else {
        let lines: Vec<String> = items
            .iter()
            .map(|item| format!("        \"{item}\",\n"))
            .collect();
        format!("[\n{}    ]", lines.concat())
    }
}

#[must_use]
#[inline]
pub fn leaks_build_host(os: Os, tool: &str) -> String {
    let attr = leak_cmd_attr(os);
    leak_targets(os, tool)
        .iter()
        .map(|target| {
            let cmd = target.cmd.replace('\\', "\\\\").replace('"', "\\\"");
            format!(
                "genrule(\n    name = \"{name}\",\n    outs = [\"{name}.txt\"],\n    {attr} = \"{cmd}\",\n    tags = {tags},\n)\n",
                name = target.name,
                tags = starlark_list(target.tags),
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[inline]
pub fn verdict(expect: &Expect, exit: i32, log: &str) -> Result<(), String> {
    match *expect {
        Expect::Pass if exit == 0 => Ok(()),
        Expect::Pass => Err(format!("exited {exit}, want 0")),
        Expect::Findings if exit == 0 || exit == 1 => Ok(()),
        Expect::Findings => Err(format!("exited {exit}, want 0 or 1")),
        Expect::Fail(_) if exit == 0 => Err("succeeded, want a failure".to_owned()),
        Expect::Fail(ref marker) if log.contains(marker.as_str()) => Ok(()),
        Expect::Fail(ref marker) => Err(format!("exited {exit} without {marker:?}")),
    }
}

#[must_use]
#[inline]
pub fn wasm_machine(head: &[u8]) -> Option<String> {
    head.starts_with(b"\0asm\x01\0\0\0")
        .then(|| "wasm32".to_owned())
}

#[must_use]
#[inline]
pub fn passwd_home(passwd: &str, uid: u32) -> Option<PathBuf> {
    passwd.lines().find_map(|line| {
        let fields: Vec<&str> = line.split(':').collect();
        (fields.len() >= 7 && fields.get(2) == Some(&uid.to_string().as_str()))
            .then(|| fields.get(5).map(PathBuf::from))
            .flatten()
    })
}

#[must_use]
#[inline]
pub fn status_id(status: &str, key: &str) -> Option<u32> {
    status
        .lines()
        .find_map(|line| line.strip_prefix(key))
        .and_then(|rest| rest.split_whitespace().next())
        .and_then(|id| id.parse().ok())
}

fn versioned(entry: &str, name: &str) -> bool {
    entry
        .strip_prefix(name)
        .and_then(|rest| rest.strip_prefix('-'))
        .is_some_and(|rest| rest.starts_with(|ch: char| ch.is_ascii_digit()))
}

#[inline]
pub fn ambient_tools(dirs: &[PathBuf], names: &[&str]) -> Vec<(String, PathBuf)> {
    let mut found: Vec<(String, PathBuf)> = Vec::new();
    for name in names {
        for dir in dirs {
            let mut entries = vec![(*name).to_owned()];
            if let Ok(listing) = fs::read_dir(dir) {
                let mut extra: Vec<String> = listing
                    .filter_map(Result::ok)
                    .filter_map(|entry| {
                        let file = entry.file_name().to_string_lossy().into_owned();
                        file.strip_suffix(EXE_SUFFIX).map(str::to_owned)
                    })
                    .filter(|entry| versioned(entry, name))
                    .collect();
                extra.sort();
                entries.extend(extra);
            }
            for entry in entries {
                let file = dx_path::host::host_filename(&entry);
                let Some(real) = canonical(&dir.join(&file)) else {
                    continue;
                };
                if real.is_file() && !found.iter().any(|held| held.1 == real) {
                    found.push((entry, real));
                }
            }
        }
    }
    found
}

pub(crate) fn covers(outer: &Path, inner: &Path) -> bool {
    inner.starts_with(outer)
}

pub(crate) fn profile_path(path: &Path) -> String {
    let real = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    real.to_string_lossy()
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
}

pub(crate) fn timeline(out: &Path, line: &str) {
    use std::io::Write as _;
    let logs = out.join("logs");
    if let Err(err) = fs::create_dir_all(&logs) {
        eprintln!("cannot create {}: {err}", logs.display());
        return;
    }
    let path = logs.join("timeline.log");
    if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(&path)
        && let Err(err) = writeln!(file, "{line}")
    {
        eprintln!("cannot write {}: {err}", path.display());
    }
}

#[inline]
pub fn copy_latest_profile(output_base: &Path, dest: &Path) {
    let Ok(entries) = fs::read_dir(output_base) else {
        return;
    };
    let newest = entries
        .flatten()
        .filter(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            name.starts_with("command-") && name.ends_with(".profile.gz")
        })
        .filter_map(|entry| Some((entry.metadata().ok()?.modified().ok()?, entry.path())))
        .max_by_key(|entry| {
            let modified = &entry.0;
            *modified
        });
    if let Some((_, path)) = newest
        && let Err(err) = fs::copy(&path, dest)
    {
        eprintln!(
            "cannot copy {} to {}: {err}",
            path.display(),
            dest.display()
        );
    }
}

pub(crate) fn real_ids(os: Os) -> Result<(u32, u32), String> {
    if os == Os::Windows {
        return Ok((0, 0));
    }
    if let Ok(status) = fs::read_to_string("/proc/self/status") {
        let uid = status_id(&status, "Uid:").ok_or("no Uid in /proc/self/status")?;
        let gid = status_id(&status, "Gid:").ok_or("no Gid in /proc/self/status")?;
        return Ok((uid, gid));
    }
    let id = |flag: &str| -> Result<u32, String> {
        let out = Command::new("/usr/bin/id")
            .arg(flag)
            .run_output()
            .map_err(|err| format!("cannot run id {flag}: {err}"))?;
        String::from_utf8_lossy(&out.stdout)
            .trim()
            .parse()
            .map_err(|err| format!("bad id {flag} output: {err}"))
    };
    Ok((id("-u")?, id("-g")?))
}

#[inline]
pub fn capture(mut command: Command) -> Result<Outcome, String> {
    let output = command
        .run_output()
        .map_err(|err| format!("cannot start {command:?}: {err}"))?;
    Ok(Outcome {
        exit: output.status.code().unwrap_or(-1),
        stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
        stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
    })
}

#[must_use]
#[inline]
pub fn built_query(patterns: &[String]) -> String {
    let all = patterns.join(" + ");
    format!("({all}) except attr(tags, \"\\bmanual\\b\", {all})")
}

#[inline]
pub fn artifacts(workspace: &Path, listed: &str) -> Result<Vec<Value>, String> {
    let mut out = Vec::new();
    for line in listed
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
    {
        let path = workspace.join(line);
        if path.is_dir() {
            continue;
        }
        let bytes =
            fs::read(&path).map_err(|err| format!("cannot read {}: {err}", path.display()))?;
        out.push(json!({
            "path": line,
            "bytes": bytes.len(),
            "sha256": sha256_hex(&bytes),
            "machine": dx_binfmt::machine(&bytes).or_else(|| wasm_machine(&bytes)),
            "producers": dx_binfmt::producers(&bytes),
        }));
    }
    if out.is_empty() {
        return Err("cquery listed no consumer artifacts".to_owned());
    }
    Ok(out)
}

#[must_use]
#[inline]
pub fn leak_flags(os: Os, name: &str) -> Vec<String> {
    if os == Os::Windows && name == "ambient_tool" {
        vec![
            "--action_env=PATH".to_owned(),
            "--action_env=PATHEXT".to_owned(),
        ]
    } else {
        Vec::new()
    }
}

pub(crate) fn probe_expectation(name: &str, os: Os) -> (&'static str, &'static str) {
    let (ambient, network, home) = markers(os);
    match name {
        "ambient_tool" => ("fail", ambient),
        "network" => ("fail", network),
        "home_config" => ("fail", home),
        "cache_miss" => ("fail", miss_marker(os)),
        _ => ("pass", ""),
    }
}

pub(crate) fn unique_machines(artifacts: &[Value]) -> Vec<String> {
    let mut machines: Vec<String> = artifacts
        .iter()
        .filter_map(|artifact| at(artifact, "/machine").as_str().map(str::to_owned))
        .collect();
    machines.sort();
    machines.dedup();
    machines
}
