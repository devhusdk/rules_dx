mod runfiles;
mod tree;

pub use runfiles::{
    rlocation, rlocation_key, runfile_in_tree, runfile_is_link, runfile_link_target,
    runfiles_manifest_path,
};
pub use tree::{copy_tree, make_writable, symlink};

#[must_use]
#[inline]
pub fn contains_bytes(haystack: &[u8], needle: &[u8]) -> bool {
    needle.is_empty()
        || haystack
            .windows(needle.len())
            .any(|window| window == needle)
}
