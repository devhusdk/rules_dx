use crate::constants::{ACTION_FLAGS, COMMON_FLAGS, UNIX_BAZEL_SH, UNIX_ENV_PREFIX};
use crate::isolation::Isolation;
use crate::manifest::{Expect, Manifest, Net, WindowsRun};
use crate::paths::{action_path, shell_flag, windows_passthrough};
use crate::probes::{capture, copy_latest_profile, timeline, verdict};
use crate::startup::{
    cache_home, dx_startup_options, dx_windows_path, startup_flags, windows_output_base,
    xdg_cache_home,
};
use crate::workspace::{executable, write};
use dx_path::host::Os;
use dx_process_core::shell::quote as shell_quote;
use serde_json::Value;
use serde_json::json;
use std::env;
use std::fs;
use std::path::Path;
use std::path::PathBuf;
use std::time::Instant;

#[derive(Debug, Clone)]
pub struct Outcome {
    pub exit: i32,
    pub stderr: String,
    pub stdout: String,
}

#[derive(Debug)]
pub struct Probe<'a> {
    pub command: &'static str,
    pub expect: Expect,
    pub extra: Vec<String>,
    pub home: &'a Path,
    pub name: String,
    pub net: Net,
    pub output_root: &'a Path,
    pub repos: &'a Path,
    pub targets: Vec<String>,
}

#[derive(Debug)]
pub struct DxRun<'a> {
    pub command: &'a str,
    pub home: &'a Path,
    pub name: &'a str,
    pub net: Net,
    pub output_root: &'a Path,
    pub repos: &'a Path,
    pub targets: &'a [String],
}

struct Exec<'a> {
    argv: &'a [String],
    expect: &'a Expect,
    home: &'a Path,
    name: &'a str,
    net: Net,
    recorded: Vec<String>,
    windows: Option<WindowsRun>,
}

#[derive(Debug)]
pub struct Session {
    pub applets: PathBuf,
    pub bash: Option<PathBuf>,
    pub bazel: PathBuf,
    pub bazelisk: PathBuf,
    pub bazelisk_home: PathBuf,
    pub isolation: Isolation,
    pub manifest: Manifest,
    pub out: PathBuf,
    pub probes: Vec<Value>,
    pub root: PathBuf,
    pub source: PathBuf,
    pub workspace: PathBuf,
}

impl Session {
    fn action_path(&self) -> String {
        action_path(
            Os::host(),
            env::var("SystemRoot").ok().as_deref(),
            Some(&self.root.join("bin").join("shims")),
            &self.applets,
        )
    }

    pub(crate) fn bazel_argv(&self, probe: &Probe<'_>) -> Vec<String> {
        let mut argv = vec![
            "/usr/bin/env".to_owned(),
            "-i".to_owned(),
            format!("HOME={}", probe.home.display()),
            format!("PATH={}", self.applets.display()),
            format!("BAZELISK_HOME={}", self.bazelisk_home.display()),
            format!("XDG_CACHE_HOME={}", cache_home(probe.output_root).display()),
            UNIX_BAZEL_SH.to_owned(),
            "/bin/sh".to_owned(),
            "-c".to_owned(),
            "cd \"$0\" && \"$@\"; rc=$?; \"$1\" \"$2\" \"$3\" \"$4\" shutdown >/dev/null 2>&1; exit $rc"
                .to_owned(),
            self.workspace.to_string_lossy().into_owned(),
        ];
        argv.extend(self.bazel_tail(probe));
        argv
    }

    // LCOV_EXCL_START - reason: runs only inside the isolated qualification, issue: 1758
    pub(crate) fn bazel_bin(&self, os: Os, output_root: &Path) -> Result<PathBuf, String> {
        let dir = self.root.join("bin").join("path");
        fs::create_dir_all(&dir)
            .map_err(|err| format!("cannot create {}: {err}", dir.display()))?;
        if os == Os::Windows {
            let dest = dir.join("bazel.exe");
            if !dest.exists() {
                fs::hard_link(&self.bazel, &dest)
                    .or_else(|_| fs::copy(&self.bazel, &dest).map(drop))
                    .map_err(|err| format!("cannot link {}: {err}", dest.display()))?;
            }
            return Ok(dir);
        }
        let flags: Vec<String> = startup_flags(output_root)
            .iter()
            .map(|flag| shell_quote(flag))
            .collect();
        let script = format!(
            "#!/bin/sh\nexec {} {} \"$@\"\n",
            shell_quote(&self.bazel.to_string_lossy()),
            flags.join(" ")
        );
        let bazel = dir.join("bazel");
        write(&bazel, &script)?;
        executable(&bazel)?;
        Ok(dir)
    }

    pub(crate) fn bazel_tail(&self, probe: &Probe<'_>) -> Vec<String> {
        let mut argv = vec![self.bazel.to_string_lossy().into_owned()];
        argv.extend(startup_flags(probe.output_root));
        argv.extend([
            "--max_idle_secs=60".to_owned(),
            probe.command.to_owned(),
            format!("--repository_cache={}", probe.repos.display()),
        ]);
        argv.extend(COMMON_FLAGS.iter().map(|flag| (*flag).to_owned()));
        let analyzes = probe.command != "mod";
        if analyzes {
            argv.extend(ACTION_FLAGS.iter().map(|flag| (*flag).to_owned()));
        }
        if dx_process::takes_shared_settings(probe.command) && self.rust_settings() {
            argv.extend(dx_process::head_settings(&self.manifest.repo_name));
        }
        argv.extend(self.dx_verb_options(probe.home, probe.output_root, probe.command));
        if analyzes {
            argv.extend(self.platform_flag());
            argv.extend(self.shell_flag());
        }
        argv.extend(probe.extra.iter().cloned());
        if !probe.targets.is_empty() {
            argv.push("--".to_owned());
            argv.extend(probe.targets.iter().cloned());
        }
        argv
    }

    fn dx_verb_options(&self, home: &Path, output_root: &Path, command: &str) -> Vec<String> {
        use dx_process::rc;
        let cache = cache_home(output_root);
        let env_get = |key: &str| match key {
            "HOME" => Some(home.to_string_lossy().into_owned()),
            "XDG_CACHE_HOME" => Some(cache.to_string_lossy().into_owned()),
            _ => None,
        };
        let read = |path: &Path| fs::read_to_string(path).ok();
        rc::BazelRcPolicy::from_env(&env_get, &self.workspace, &read).verb_options(command, &[])
    }

    fn execute(&mut self, exec: Exec<'_>) -> Result<Outcome, String> {
        let Exec {
            name,
            net,
            home,
            argv,
            recorded,
            expect,
            windows,
        } = exec;
        let started = Instant::now();
        let outcome = match windows {
            Some(run) => {
                let mut command = self.isolation.command(Os::host(), net, argv);
                let _unused24 = command
                    .env_clear()
                    .envs(run.env)
                    .current_dir(&self.workspace);
                let outcome = capture(command)?;
                timeline(
                    &self.out,
                    &format!("{name}: {}s", started.elapsed().as_secs()),
                );
                copy_latest_profile(
                    &run.output_base,
                    &self.out.join("logs").join(format!("{name}.profile.gz")),
                );
                outcome
            }
            None => capture(self.isolation.command(Os::host(), net, argv))?,
        };
        let seconds = started.elapsed().as_secs();
        let log = format!("{}{}", outcome.stdout, outcome.stderr);
        let logs = self.out.join("logs");
        fs::create_dir_all(&logs).map_err(|err| format!("cannot create logs: {err}"))?;
        let log_path = logs.join(format!("{name}.log"));
        fs::write(&log_path, &log)
            .map_err(|err| format!("cannot write {}: {err}", log_path.display()))?;
        let checked = verdict(expect, outcome.exit, &log);
        let (expected, marker) = match expect {
            Expect::Pass | Expect::Findings => ("pass", ""),
            Expect::Fail(marker) => ("fail", marker.as_str()),
        };
        self.probes.push(json!({
            "name": name,
            "network": if net == Net::Denied { "denied" } else { "allowed" },
            "home": home.to_string_lossy(),
            "argv": recorded,
            "expect": expected,
            "marker": marker,
            "exit": outcome.exit,
            "seconds": seconds,
            "log": format!("logs/{name}.log"),
            "verdict": if checked.is_ok() { "ok" } else { "wrong" },
            "detail": checked.as_ref().err().cloned().unwrap_or_default(),
        }));
        checked.map_err(|err| {
            let lines: Vec<&str> = log.lines().collect();
            let log_tail = lines
                .get(lines.len().saturating_sub(40)..)
                .unwrap_or_default()
                .join("\n");
            let module =
                fs::read_to_string(self.workspace.join("MODULE.bazel")).unwrap_or_default();
            let testlogs = dx_testing::copy_test_logs(
                &self.workspace.join("bazel-testlogs"),
                &logs.join(name).join("testlogs"),
            );
            format!(
                "probe {name} {err}; see {}\nlog tail:\n{}\nconsumer MODULE.bazel:\n{module}{testlogs}",
                log_path.display(),
                log_tail
            )
        })?;
        Ok(outcome)
    }

    #[must_use]
    #[inline]
    pub fn hermetic_test_targets(&self) -> Vec<String> {
        let mut targets = self.manifest.patterns.clone();
        if !self.manifest.coverage.is_empty() {
            targets.push(format!("@{}//dx:generate_check", self.manifest.repo_name));
        }
        targets
    }

    fn platform_flag(&self) -> Option<String> {
        Some(self.manifest.platform.as_str())
            .filter(|platform| !platform.is_empty())
            .map(|platform| format!("--platforms={platform}"))
    }

    #[inline]
    pub fn run(&mut self, probe: &Probe<'_>) -> Result<Outcome, String> {
        if cfg!(windows) {
            let argv = self.bazel_tail(probe);
            let mut env = self.windows_env(Os::host(), probe.home, &self.action_path());
            env.push(xdg_cache_home(probe.output_root));
            let run = WindowsRun {
                env,
                output_base: PathBuf::from(windows_output_base(probe.output_root)),
            };
            return self.execute(Exec {
                argv: &argv,
                expect: &probe.expect,
                home: probe.home,
                name: &probe.name,
                net: probe.net,
                recorded: argv.clone(),
                windows: Some(run),
            });
        }
        let argv = self.bazel_argv(probe);
        let recorded = argv.get(UNIX_ENV_PREFIX..).unwrap_or_default().to_vec();
        self.execute(Exec {
            argv: &argv,
            expect: &probe.expect,
            home: probe.home,
            name: &probe.name,
            net: probe.net,
            recorded,
            windows: None,
        })
    }

    #[inline]
    pub fn run_dx(&mut self, run: &DxRun<'_>) -> Result<Outcome, String> {
        let DxRun {
            name,
            net,
            command,
            targets,
            home,
            output_root,
            repos,
        } = *run;
        let bin = self.bazel_bin(Os::host(), output_root)?;
        let mut args = vec![command.to_owned()];
        args.extend(targets.iter().cloned());
        if command == "lint" {
            args.extend(["--output".to_owned(), "json".to_owned()]);
        }
        if name == "dx_generate" {
            args.push("--apply".to_owned());
        }
        if name == "dx_generate_check" {
            args.push("--diff".to_owned());
        }
        args.extend(dx_startup_options(output_root, Os::host() == Os::Windows));
        args.extend([
            "--".to_owned(),
            format!("--repository_cache={}", repos.display()),
        ]);
        if net == Net::Denied {
            args.push("--repository_disable_download".to_owned());
        }
        args.extend(
            COMMON_FLAGS
                .iter()
                .chain(ACTION_FLAGS)
                .map(|flag| (*flag).to_owned()),
        );
        args.extend(self.platform_flag());
        args.extend(self.shell_flag());
        if cfg!(windows) {
            let path = dx_windows_path(&bin, self.bash.as_deref(), &self.action_path());
            let mut invocation = vec![self.manifest.dx.to_string_lossy().into_owned()];
            invocation.extend(args);
            let expect = if command == "lint" {
                Expect::Findings
            } else {
                Expect::Pass
            };
            let mut env = self.windows_env(Os::host(), home, &path);
            env.push(xdg_cache_home(output_root));
            let windows_run = WindowsRun {
                env,
                output_base: PathBuf::from(windows_output_base(output_root)),
            };
            return self.execute(Exec {
                argv: &invocation,
                expect: &expect,
                home,
                name,
                net,
                recorded: invocation.clone(),
                windows: Some(windows_run),
            });
        }
        let mut invocation = vec![
            "/usr/bin/env".to_owned(),
            "-i".to_owned(),
            format!("HOME={}", home.display()),
            format!("PATH={}:{}", bin.display(), self.applets.display()),
            format!("BAZELISK_HOME={}", self.bazelisk_home.display()),
            format!("XDG_CACHE_HOME={}", cache_home(output_root).display()),
            UNIX_BAZEL_SH.to_owned(),
            "/bin/sh".to_owned(),
            "-c".to_owned(),
            "cd \"$0\" && \"$@\"; rc=$?; bazel --max_idle_secs=60 shutdown >/dev/null 2>&1; exit $rc"
                .to_owned(),
            self.workspace.to_string_lossy().into_owned(),
            self.manifest.dx.to_string_lossy().into_owned(),
        ];
        invocation.extend(args);
        let recorded = invocation
            .get(UNIX_ENV_PREFIX..)
            .unwrap_or_default()
            .to_vec();
        let expect = if command == "lint" {
            Expect::Findings
        } else {
            Expect::Pass
        };
        self.execute(Exec {
            argv: &invocation,
            expect: &expect,
            home,
            name,
            net,
            recorded,
            windows: None,
        })
    }

    fn rust_settings(&self) -> bool {
        fs::read_to_string(self.workspace.join(dx_preset::PRESET_FILE))
            .is_ok_and(|text| dx_process::preset_sets_settings(&text, &self.manifest.repo_name))
    }

    fn shell_flag(&self) -> Option<String> {
        shell_flag(self.bash.as_deref(), Os::host())
    }

    #[must_use]
    #[inline]
    pub fn windows_env(&self, os: Os, home: &Path, path: &str) -> Vec<(String, String)> {
        if os != Os::Windows {
            return Vec::new();
        }
        let temp = self.root.join("tmp");
        if let Err(err) = fs::create_dir_all(&temp) {
            eprintln!("cannot create {}: {err}", temp.display());
        }
        let mut env = vec![
            ("HOME".to_owned(), home.to_string_lossy().into_owned()),
            (
                "USERPROFILE".to_owned(),
                home.to_string_lossy().into_owned(),
            ),
            ("PATH".to_owned(), path.to_owned()),
            (
                "BAZELISK_HOME".to_owned(),
                self.bazelisk_home.to_string_lossy().into_owned(),
            ),
            ("TEMP".to_owned(), temp.to_string_lossy().into_owned()),
            ("TMP".to_owned(), temp.to_string_lossy().into_owned()),
        ];
        for key in windows_passthrough(self.manifest.is_msvc()) {
            if let Ok(value) = env::var(key) {
                env.push((key.to_owned(), value));
            }
        }
        if let Some(bash) = self.bash.as_ref() {
            env.push(("BAZEL_SH".to_owned(), bash.to_string_lossy().into_owned()));
        }
        env
    }
    // LCOV_EXCL_STOP - reason: end isolated qualification, issue: 1758
}
