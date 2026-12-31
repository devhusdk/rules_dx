extern crate alloc;

pub mod compose;
pub mod record;
pub mod shared;

mod bazelrc;
mod capture;
mod case;
mod collect;
mod command;
mod config;
mod consumer;
mod heap;
mod layout;
mod processes;
mod profiles;
mod reaper;
mod registry_hashes;
mod server;
mod session;
mod shim;
mod suspend;

#[cfg(unix)]
#[path = "signal_unix.rs"]
mod signal;

#[cfg(windows)]
#[path = "signal_windows.rs"]
mod signal;

pub use crate::bazelrc::{CPUS, MAX_IDLE_SECS, PATH_MAPPING_STRATEGIES, bazelrc, wrapper_argv};
pub use crate::capture::capture;
pub use crate::case::{Case, bazel_in, case, shared_case};
pub use crate::command::{NO_PATH, STARTUP};
pub use crate::config::{
    Config, DEFAULT_HEAP, PINNED_ENV, REMOTE_RC, SHARED_ENV, SHARED_LIMIT_ENV, SHIM_ENV,
    TMPDIR_ENV, WINDOWS_SYMLINKS_ENV, WindowsSymlinks, pinned_bazel, resolve_runfile,
};
pub use crate::consumer::{
    CONSUMER_MAVEN_LOCK_ENV, RULES_DX_FLAGS, consumer_maven, consumer_module, rules_dx_module,
    seed_lock_json, seed_rules_dx_lock, write_rules_dx_config,
};
pub(crate) use crate::layout::{INSTALL, OUTPUT_ROOTS};
pub use crate::layout::{install_base, reset};
pub use crate::processes::{alive, kill_servers_in_workspaces, servers, servers_in_workspaces};
pub use crate::server::Server;
pub use crate::session::{configure, release};
pub use crate::shim::{install_shim, shim_args, shim_argv, shim_main};
pub use crate::suspend::{Suspended, suspend};

#[cfg(test)]
mod bazelrc_tests;
#[cfg(test)]
mod case_tests;
#[cfg(test)]
mod command_tests;
#[cfg(test)]
mod config_tests;
#[cfg(test)]
mod consumer_tests;
#[cfg(test)]
mod heap_tests;
#[cfg(test)]
mod layout_tests;
#[cfg(test)]
#[cfg(target_os = "macos")]
mod macos_tests;
#[cfg(test)]
mod process_tests;
#[cfg(test)]
mod reaper_tests;
#[cfg(test)]
mod registry_hashes_tests;
#[cfg(test)]
#[cfg(unix)]
mod server_tests;
#[cfg(test)]
mod shim_tests;
#[cfg(test)]
#[cfg(unix)]
mod suspend_tests;
#[cfg(test)]
mod testkit;

#[cfg(not(windows))]
use dx_os_sys as _;
