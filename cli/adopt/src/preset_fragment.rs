pub use dx_preset::{
    ImportState, PRESET_FILE, collision_lines, import_line, import_state,
    owned_collisions_in_content, prepend_import, render,
};

#[cfg(test)]
mod tests {
    #[test]
    fn dx_stamp_tracks_single_version() {
        assert_eq!(
            crate::version::DX_VERSION,
            crate::version::repo_module_version()
        );
    }
}
