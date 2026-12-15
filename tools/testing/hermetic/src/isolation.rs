use crate::constants::{AMBIENT_TOOLS, APPCONTAINER_ENV, HOME_CONFIG, WINDOWS_RUNS};
use crate::manifest::{HostPaths, Net};
use crate::probes::{ambient_tools, capture, covers, profile_path, real_ids, timeline};
use crate::qualify::windows_run_name;
use core::fmt::Write as _;
use core::sync::atomic::Ordering;
use dx_path::host::Os;
use dx_process_core::shell::quote as shell_quote;
use std::env;
use std::fs;
use std::path::Path;
use std::path::PathBuf;
use std::process::Command;
use std::time::Instant;

#[derive(Debug, Clone, Default)]
pub struct Isolation {
    pub denies: Vec<PathBuf>,
    pub gid: u32,
    pub grants: Vec<PathBuf>,
    pub group: Option<String>,
    pub home_dirs: Vec<PathBuf>,
    pub home_files: Vec<PathBuf>,
    pub ip: PathBuf,
    pub launcher: PathBuf,
    pub sdk_dirs: Vec<PathBuf>,
    pub shim: PathBuf,
    pub tools: Vec<PathBuf>,
    pub uid: u32,
}

impl Isolation {
    #[must_use]
    #[inline]
    pub fn command(&self, os: Os, net: Net, inner: &[String]) -> Command {
        match os {
            Os::Macos => return self.macos_command(net, inner),
            Os::Windows => return self.windows_command(net, inner),
            _ => {}
        }
        let mut command = Command::new("/usr/bin/unshare");
        let _unused3 = command.env_clear();
        let _unused4 = command.env("PATH", "/usr/sbin:/usr/bin:/sbin:/bin");
        let _unused5 = command.args(["--user", "--map-root-user", "--mount"]);
        if net == Net::Denied {
            let _unused6 = command.arg("--net");
        }
        let _unused7 = command.args(["--", "/bin/sh", "-c", &self.script(net), "dx-hermetic"]);
        let _unused8 = command.args(inner);
        command
    }

    #[inline]
    pub fn plan(shim: &Path, keep: &[PathBuf], home: Option<&Path>) -> Result<Self, String> {
        Self::plan_with(
            Os::host(),
            &HostPaths::detect(Os::host()),
            real_ids(Os::host())?,
            shim,
            keep,
            home,
        )
    }

    #[inline]
    pub fn plan_with(
        os: Os,
        host: &HostPaths,
        (uid, gid): (u32, u32),
        shim: &Path,
        keep: &[PathBuf],
        home: Option<&Path>,
    ) -> Result<Self, String> {
        let ip = if os == Os::Linux {
            host.ip_candidates
                .iter()
                .find(|path| path.is_file())
                .cloned()
                .ok_or("namespace isolation needs ip from iproute2 to raise loopback")?
        } else {
            PathBuf::new()
        };
        let kept = |path: &Path| keep.iter().any(|needed| covers(path, needed));
        let sdk_dirs: Vec<PathBuf> = host
            .sdk_candidates
            .iter()
            .filter(|dir| dir.is_dir() && !kept(dir))
            .cloned()
            .collect();
        let tools = ambient_tools(&host.tool_dirs, AMBIENT_TOOLS)
            .into_iter()
            .map(|(_, path)| path)
            .filter(|path| !sdk_dirs.iter().any(|dir| covers(dir, path)) && !kept(path))
            .collect();
        let mut home_dirs = Vec::new();
        let mut home_files = Vec::new();
        if let Some(home) = home {
            for entry in HOME_CONFIG {
                let path = home.join(entry);
                let Ok(meta) = fs::metadata(&path) else {
                    continue;
                };
                if kept(&path) {
                    continue;
                }
                if meta.is_dir() {
                    home_dirs.push(path);
                } else {
                    home_files.push(path);
                }
            }
        }
        let mut isolation = Self {
            denies: Vec::new(),
            gid,
            grants: keep.to_vec(),
            group: None,
            home_dirs,
            home_files,
            ip,
            launcher: env::var_os(APPCONTAINER_ENV)
                .map(PathBuf::from)
                .unwrap_or_default(),
            sdk_dirs,
            shim: shim.to_path_buf(),
            tools,
            uid,
        };
        if os == Os::Windows {
            isolation.denies = isolation.windows_denies();
        }
        Ok(isolation)
    }

    #[must_use]
    #[inline]
    pub fn script(&self, net: Net) -> String {
        let mut lines = vec!["set -eu".to_owned()];
        if net == Net::Denied {
            lines.push(format!(
                "{} link set lo up",
                shell_quote(&self.ip.to_string_lossy())
            ));
        }
        for dir in self.sdk_dirs.iter().chain(&self.home_dirs) {
            lines.push(format!(
                "mount -t tmpfs dx-hermetic {}",
                shell_quote(&dir.to_string_lossy())
            ));
        }
        for file in &self.home_files {
            lines.push(format!(
                "mount --bind /dev/null {}",
                shell_quote(&file.to_string_lossy())
            ));
        }
        for tool in &self.tools {
            lines.push(format!(
                "mount --bind {} {}",
                shell_quote(&self.shim.to_string_lossy()),
                shell_quote(&tool.to_string_lossy())
            ));
        }
        lines.push(format!(
            "exec unshare --user --map-user={} --map-group={} -- \"$@\"",
            self.uid, self.gid
        ));
        format!("{}\n", lines.join("\n"))
    }

    #[must_use]
    #[inline]
    pub fn windows_denies(&self) -> Vec<PathBuf> {
        let mut denies: Vec<PathBuf> = Vec::new();
        for path in self
            .sdk_dirs
            .iter()
            .chain(&self.home_dirs)
            .chain(&self.home_files)
            .chain(&self.tools)
        {
            let touches_grant = self
                .grants
                .iter()
                .any(|grant| covers(path, grant) || covers(grant, path));
            if !touches_grant && !denies.iter().any(|deny| covers(deny, path)) {
                denies.push(path.clone());
            }
        }
        denies
    }
}

impl Isolation {
    fn deny_args(&self, command: &mut Command) {
        for deny in &self.denies {
            let _unused18 = command.arg("--deny");
            let _unused19 = command.arg(dx_path::without_verbatim(deny));
        }
    }

    fn grant_args(&self, command: &mut Command) {
        for grant in &self.grants {
            let _unused16 = command.arg("--grant");
            let _unused17 = command.arg(dx_path::without_verbatim(grant));
        }
    }

    #[must_use]
    #[inline]
    pub fn macos_command(&self, net: Net, inner: &[String]) -> Command {
        let mut command = Command::new("/usr/bin/sandbox-exec");
        let _unused20 = command.env_clear();
        let _unused21 = command.env("PATH", "/usr/sbin:/usr/bin:/sbin:/bin");
        let _unused22 = command.args(["-p", &self.macos_profile(net), "--"]);
        let _unused23 = command.args(inner);
        command
    }

    #[must_use]
    #[inline]
    pub fn macos_profile(&self, net: Net) -> String {
        let mut profile = "(version 1)(allow default)".to_owned();
        if net == Net::Denied {
            profile.push_str("(deny network*)(allow network-outbound (remote ip \"localhost:*\"))(allow network-bind network-inbound (local ip \"localhost:*\"))(allow network* (remote unix-socket))(allow network* (local unix-socket))");
        }
        for dir in self.sdk_dirs.iter().chain(&self.home_dirs) {
            write!(
                profile,
                "(deny file-read* (subpath \"{}\"))",
                profile_path(dir)
            )
            .unwrap_or_default();
        }
        for file in &self.home_files {
            write!(
                profile,
                "(deny file-read* (literal \"{}\"))",
                profile_path(file)
            )
            .unwrap_or_default();
        }
        for tool in &self.tools {
            write!(
                profile,
                "(deny process-exec (literal \"{}\"))",
                profile_path(tool)
            )
            .unwrap_or_default();
        }
        profile
    }

    #[inline]
    pub fn windows_command(&self, net: Net, inner: &[String]) -> Command {
        let run = WINDOWS_RUNS.fetch_add(1, Ordering::Relaxed);
        let mut command = Command::new(&self.launcher);
        let _unused9 = command.args(["--name", &windows_run_name(run), "--backend", "user"]);
        if net == Net::Allowed {
            let _unused10 = command.arg("--net");
        }
        if let Some(group) = self.group.as_ref() {
            let _unused11 = command.args(["--group", group]);
        } else {
            self.grant_args(&mut command);
            self.deny_args(&mut command);
        }
        let _unused12 = command.arg("--");
        let _unused13 = command.args(inner);
        command
    }

    #[must_use]
    #[inline]
    pub fn windows_group_command(&self, mode: &str, group: &str) -> Command {
        let mut command = Command::new(&self.launcher);
        let _unused14 = command.args(["--backend", "user", mode, group]);
        self.grant_args(&mut command);
        command
    }

    #[must_use]
    #[inline]
    pub fn windows_host_command(&self, mode: &str) -> Command {
        let mut command = Command::new(&self.launcher);
        let _unused15 = command.args(["--backend", "user", mode]);
        self.deny_args(&mut command);
        command
    }
}

#[derive(Debug)]
pub struct AclGroup {
    isolation: Isolation,
    name: String,
    out: PathBuf,
}

impl AclGroup {
    #[inline]
    pub fn setup(isolation: &mut Isolation, name: &str, out: &Path) -> Result<Self, String> {
        for (command, group) in [
            (
                isolation.windows_host_command("--ensure-host-denies"),
                "dxh-host",
            ),
            (isolation.windows_group_command("--setup-group", name), name),
        ] {
            let outcome = capture(command)?;
            for line in outcome.stdout.lines() {
                timeline(out, line);
            }
            if outcome.exit != 0i32 {
                return Err(format!(
                    "cannot set up the ACL group {group} (exit {}): {}",
                    outcome.exit,
                    outcome.stderr.trim()
                ));
            }
        }
        isolation.group = Some(name.to_owned());
        Ok(Self {
            isolation: isolation.clone(),
            name: name.to_owned(),
            out: out.to_owned(),
        })
    }
}

impl Drop for AclGroup {
    #[inline]
    fn drop(&mut self) {
        let started = Instant::now();
        let command = self
            .isolation
            .windows_group_command("--teardown-group", &self.name);
        let outcome = capture(command);
        if let Ok(outcome) = &outcome {
            for line in outcome.stdout.lines() {
                timeline(&self.out, line);
            }
        }
        timeline(
            &self.out,
            &format!("acl teardown: {}s", started.elapsed().as_secs()),
        );
        match outcome {
            Ok(outcome) if outcome.exit == 0i32 => {}
            Ok(outcome) => eprintln!(
                "cannot remove the ACL group {}: {}",
                self.name,
                outcome.stderr.trim()
            ),
            Err(err) => eprintln!("cannot remove the ACL group {}: {err}", self.name),
        }
    }
}
