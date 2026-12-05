//! `cc_windows` records no facts, so a host that never evaluates it locks the same as one that does.

#[cfg(test)]
mod tests {

    #[test]
    fn the_root_lock_records_no_cc_windows_facts() {
        let rel = dx_testing::env_text("DX_ROOT_LOCK");
        let path = dx_testing::rlocation(&rel).unwrap_or_else(|error| panic!("{rel}: {error}"));
        let lock: serde_json::Value = serde_json::from_str(&dx_testing::read_text(&path))
            .unwrap_or_else(|error| panic!("{rel}: {error}"));
        let recorded: Vec<&String> = lock["facts"]
            .as_object()
            .into_iter()
            .flat_map(|facts| facts.keys())
            .filter(|key| key.contains("%cc_windows"))
            .collect();
        assert!(
            recorded.is_empty(),
            "{rel} records cc_windows facts: {recorded:?}"
        );
    }
}
