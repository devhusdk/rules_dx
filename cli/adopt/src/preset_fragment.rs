pub(crate) use dx_preset::{
    ImportState, PRESET_FILE, collision_lines, import_line, import_state,
    owned_collisions_in_content, prepend_import, render,
};

#[cfg(test)]
mod tests {
    use crate::version::{DX_VERSION, repo_module_version};

    #[test]
    fn dx_stamp_tracks_single_version() {
        assert_eq!(DX_VERSION, repo_module_version());
    }
}
