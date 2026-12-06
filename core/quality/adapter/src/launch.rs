use std::ffi::OsString;
use std::path::{Path, PathBuf};

use super::commands::Invocation;

/// A tool resolved to the program and arguments needed to run it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedTool {
    /// Leading arguments placed before the caller's arguments.
    pub argv_prefix: Vec<OsString>,
    /// Working directory relative to the workspace root.
    pub cwd_rel: String,
    /// The executable to run.
    pub program: PathBuf,
    /// The tool identifier.
    pub tool_id: String,
}

/// Why a tool could not be launched.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum LaunchError {
    /// The tool has no executable configured.
    #[error("tool {tool:?} names no executable: declare the wrapper binary before launch")]
    MissingProgram {
        /// The tool identifier.
        tool: String,
    },
}

impl ResolvedTool {
    /// Builds a tool that runs its program directly.
    #[must_use]
    pub fn direct(tool_id: &str, program: &Path) -> Self {
        Self {
            argv_prefix: Vec::new(),
            cwd_rel: String::new(),
            program: program.to_owned(),
            tool_id: tool_id.to_owned(),
        }
    }

    /// Spells the program, prefix, arguments and files as one invocation.
    ///
    /// # Errors
    ///
    /// Returns [`LaunchError::MissingProgram`] when no program is configured.
    pub fn resolve(&self, args: &[OsString], files: &[&Path]) -> Result<Invocation, LaunchError> {
        if self.program.as_os_str().is_empty() {
            return Err(LaunchError::MissingProgram {
                tool: self.tool_id.clone(),
            });
        }
        let mut command_line =
            Vec::with_capacity(1 + self.argv_prefix.len() + args.len() + files.len());
        command_line.push(self.program.as_os_str().to_owned());
        command_line.extend(self.argv_prefix.iter().cloned());
        command_line.extend(args.iter().cloned());
        command_line.extend(files.iter().map(|path| path.as_os_str().to_owned()));
        Ok(Invocation {
            argv: command_line,
            cwd_rel: self.cwd_rel.clone(),
        })
    }
}

#[path = "launch_tests.rs"]
#[cfg(test)]
mod launch_tests;
