#[cfg(test)]
mod tests {
    #[test]
    fn hub_has_the_locked_collection() {
        for target in ["DX_ANSIBLE_HUB", "DX_ANSIBLE_COLLECTION"] {
            let key = dx_testing::env_rootpath_ending(
                target,
                "ansible_collections/ansible/posix/MANIFEST.json",
            );
            let manifest =
                dx_testing::rlocation(key.as_str()).expect("manifest resolves from runfiles");
            let base = manifest.parent().expect("manifest dir");
            assert!(
                base.join("plugins/modules/acl.py").is_file(),
                "{target} is missing acl.py"
            );
        }
    }
}
