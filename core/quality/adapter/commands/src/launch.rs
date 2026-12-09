use std::ffi::OsString;
use std::path::{Path, PathBuf};

use super::commands::Invocation;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedTool {
    pub argv_prefix: Vec<OsString>,
    pub cwd_rel: String,
    pub program: PathBuf,
    pub tool_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum LaunchError {
    #[error("tool {tool:?} names no executable: declare the wrapper binary before launch")]
    MissingProgram { tool: String },
}

impl ResolvedTool {
    #[must_use]
    pub fn direct(tool_id: &str, program: &Path) -> Self {
        Self {
            argv_prefix: Vec::new(),
            cwd_rel: String::new(),
            program: program.to_owned(),
            tool_id: tool_id.to_owned(),
        }
    }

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
