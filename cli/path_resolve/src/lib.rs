extern crate alloc;

pub mod lookup;
pub mod runfiles;
pub mod workspace;

pub use runfiles::{Resolver, manifest_beside, manifest_for};
pub use workspace::{WorkspaceRelativePath, resolve_in_workspace, resolve_target_in_workspace};
