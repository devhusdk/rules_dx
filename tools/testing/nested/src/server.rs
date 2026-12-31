use crate::bazelrc::{bazelrc, remote_report, wrapper_argv};
use crate::collect::collect;
use crate::command::{apply_env_at, bazel_command_at};
use crate::config::{Config, SHIM_ENV};
use crate::layout::{
    HOME_DIR, REPO_CONTENTS, REPOSITORY_CACHE, WORKSPACE, WORKSPACES, install_base,
    output_user_root, reset, resets_home, wrapper_at, write,
};
use crate::processes::{end, kill_slot_servers, servers_in_workspaces, slot_servers, watch};
use crate::profiles;
use crate::reaper::{pid_list, reaper_log, spawn_reaper};
use crate::registry_hashes;
use crate::shared;
use crate::shim::{install_shim, shim_args};
use dx_path::host::Os;
use std::fs;
use std::path::Path;
use std::path::PathBuf;
use std::process;
use std::process::Child;
use std::process::Command;

#[derive(Debug)]
pub struct Server {
    pub(crate) config: Config,
    pub(crate) home: PathBuf,
    pub(crate) kept: Option<String>,
    pub(crate) lease: Option<shared::Lease>,
    pub(crate) reaper: Option<Child>,
    pub(crate) user_root: PathBuf,
}

impl Server {
    #[inline]
    pub fn acquire(config: Config) -> Result<Self, String> {
        let home = config.root.clone();
        let user_root = output_user_root(Os::host(), config.shared.as_deref(), &home);
        let mut server = Self {
            config,
            home,
            kept: None,
            lease: None,
            reaper: None,
            user_root,
        };
        if resets_home(Os::host()) {
            reset(&server.home)?;
        }
        for dir in [server.home.join(WORKSPACES), server.home.join(HOME_DIR)] {
            fs::create_dir_all(&dir)
                .map_err(|error| format!("cannot create {}: {error}", dir.display()))?;
        }
        let _stopped = kill_slot_servers(&server.user_root(), &server.home.join(WORKSPACES));
        let rc = server.home.join("bazelrc");
        if let Some(root) = server.config.shared.clone() {
            let holds = shared::Holds {
                downloads: root.join(REPOSITORY_CACHE),
                fetched: root.join(REPO_CONTENTS),
                install: install_base(&root, &server.config.bazel),
                output: server.user_root.clone(),
            };
            match shared::lease(&root, server.config.limit, &holds) {
                Ok(lease) => server.lease = Some(lease),
                Err(error) => {
                    shared::warn(&format!("nested bazel: {error}; using private caches"));
                    server.config.shared = None;
                    server.user_root = output_user_root(Os::host(), None, &server.home);
                }
            }
        }
        let repository_cache = server.repository_cache();
        write(&rc, &bazelrc(&server.config, &repository_cache))?;
        shared::warn(&remote_report(server.config.remote.as_deref()));
        let launcher = server.config.shim.clone().ok_or_else(|| {
            format!(
                "{SHIM_ENV} is not set; nested Bazel needs the native shim (add NESTED_BAZEL_DATA and NESTED_BAZEL_ENV)"
            )
        })?;
        let wrapper = server.wrapper();
        let argv = wrapper_argv(&server.config, &server.user_root(), &rc);
        install_shim(&launcher, &wrapper)?;
        write(&wrapper.with_extension("args"), &shim_args(&argv)?)?;
        server.reaper = spawn_reaper(
            &wrapper,
            process::id(),
            &server.home,
            reaper_log(&server.home),
        );
        Ok(server)
    }

    #[must_use]
    #[inline]
    pub fn bazel_command(&self, root: &Path, args: &[&str]) -> Command {
        bazel_command_at(&self.home, root, args, &[])
    }

    #[inline]
    pub fn command(&self, bin: &Path, envs: &[(&str, &str)]) -> Result<Command, String> {
        self.command_with_front(bin, envs, &[])
    }

    #[inline]
    pub fn command_with_front(
        &self,
        bin: &Path,
        envs: &[(&str, &str)],
        front: &[&Path],
    ) -> Result<Command, String> {
        let mut command = dx_testing::command_for(bin, &[])
            .map_err(|error| format!("cannot prepare {}: {error}", bin.display()))?;
        apply_env_at(&self.home, &mut command, envs, front);
        Ok(command)
    }

    #[inline]
    pub fn enter(&mut self) -> Result<PathBuf, String> {
        self.kept = None;
        let root = self.workspace();
        self.stop_servers_below(&root);
        registry_hashes::learn(self.config.shared.as_deref(), &root);
        reset(&root)?;
        Ok(root)
    }

    #[inline]
    pub fn enter_shared(&mut self, name: &str) -> Result<(PathBuf, bool), String> {
        if self.kept.as_deref() == Some(name) {
            return Ok((self.workspace(), false));
        }
        self.enter().map(|root| (root, true))
    }

    #[inline]
    pub fn keep(&mut self, name: &str) {
        self.kept = Some(name.to_owned());
    }

    #[must_use]
    #[inline]
    pub fn home(&self) -> &Path {
        &self.home
    }

    #[must_use]
    #[inline]
    pub fn repository_cache(&self) -> PathBuf {
        self.config
            .shared
            .clone()
            .unwrap_or_else(|| self.home.clone())
            .join(REPOSITORY_CACHE)
    }

    pub(crate) fn save_profiles(&self) {
        if let Some(outputs) = self.config.outputs.as_deref() {
            for problem in profiles::save(&self.user_root, outputs) {
                shared::warn(&problem);
            }
        }
    }

    #[must_use]
    #[inline]
    pub fn servers(&self) -> Vec<u32> {
        slot_servers(&self.user_root(), &self.home.join(WORKSPACES))
    }

    #[inline]
    pub fn shutdown(&mut self) -> Vec<u32> {
        let root = self.workspace();
        let mut left = self.stop(&root, self.servers());
        left.extend(kill_slot_servers(
            &self.user_root(),
            &self.home.join(WORKSPACES),
        ));
        left.sort_unstable();
        left.dedup();
        left
    }

    fn stop(&self, workspace: &Path, pids: Vec<u32>) -> Vec<u32> {
        let servers = watch(pids);
        if workspace.is_dir() && !servers.is_empty() {
            drop(dx_testing::CommandExt::run_output(
                &mut self.bazel_command(workspace, &["shutdown"]),
            ));
        }
        end(servers)
    }

    fn stop_servers_below(&self, root: &Path) {
        for entry in fs::read_dir(root).into_iter().flatten().flatten() {
            if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                let workspace = entry.path();
                let _left = self.stop(&workspace, servers_in_workspaces(&workspace));
            }
        }
    }

    #[must_use]
    #[inline]
    pub fn user_root(&self) -> PathBuf {
        self.user_root.clone()
    }

    fn workspace(&self) -> PathBuf {
        self.home.join(WORKSPACES).join(WORKSPACE)
    }

    #[must_use]
    #[inline]
    pub fn wrapper(&self) -> PathBuf {
        wrapper_at(&self.home)
    }
}

impl Drop for Server {
    #[inline]
    fn drop(&mut self) {
        let left = self.shutdown();
        if let Some(mut reaper) = self.reaper.take() {
            drop(reaper.kill());
            drop(reaper.wait());
        }
        self.save_profiles();
        registry_hashes::learn(self.config.shared.as_deref(), &self.workspace());
        if let Some(root) = self.config.shared.as_ref() {
            if self.user_root.starts_with(root) {
                shared::remove(&self.user_root);
            }
            collect(root, self.config.limit);
        }
        if left.is_empty()
            && resets_home(Os::host())
            && !std::thread::panicking()
            && let Err(error) = reset(&self.home)
        {
            shared::warn(&format!("nested bazel: {error}"));
        }
        if !left.is_empty() {
            shared::warn(&format!(
                "nested Bazel servers survived shutdown: {}",
                pid_list(&left)
            ));
        }
    }
}
