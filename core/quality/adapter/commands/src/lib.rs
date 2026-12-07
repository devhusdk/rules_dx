//! Builds, resolves and runs the command lines of quality tools.
#![deny(clippy::indexing_slicing, clippy::string_slice)]

/// Builds the command line that runs each tool.
pub mod commands;
/// Scratch directories and hermetic process spawns for tool runs.
pub mod exec;
/// Resolves a tool to the program that runs it.
pub mod launch;
