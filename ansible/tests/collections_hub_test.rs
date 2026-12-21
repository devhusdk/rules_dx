#[cfg(test)]
mod tests {
    #[test]
    fn hub_has_dxtest_tiny() {
        let key = dx_testing::env_rootpath_ending(
            "DX_ANSIBLE_HUB",
            "ansible_collections/ansible/posix/MANIFEST.json",
        );
        let manifest =
            dx_testing::rlocation(key.as_str()).expect("manifest resolves from runfiles");
        let base = manifest.parent().expect("manifest dir");
        assert!(
            base.join("plugins/modules/acl.py").is_file(),
            "hub is missing acl.py"
        );
    }
}
