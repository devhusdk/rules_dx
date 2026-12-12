#[cfg(test)]
mod tests {
    #[test]
    fn hub_has_dxtest_tiny() {
        let listed = dx_testing::env_text("DX_ANSIBLE_HUB");
        let key = listed
            .split_whitespace()
            .find(|key| key.ends_with("ansible_collections/ansible/posix/MANIFEST.json"))
            .expect("hub has no ansible.posix MANIFEST.json");
        let manifest = dx_testing::rlocation(key).expect("manifest resolves from runfiles");
        let base = manifest.parent().expect("manifest dir");
        assert!(
            base.join("plugins/modules/acl.py").is_file(),
            "hub is missing acl.py"
        );
    }
}
