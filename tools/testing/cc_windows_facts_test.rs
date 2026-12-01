//! `cc_windows` records no facts, so a host that never evaluates it locks the same as one that does.

fn locks() -> Vec<(String, String)> {
    let nested = dx_testing::env_text("DX_NESTED_LOCKS");
    let root = dx_testing::env_text("DX_ROOT_LOCK");
    root.split_whitespace()
        .chain(nested.split_whitespace())
        .map(|rel| {
            let path = dx_testing::rlocation(rel).unwrap_or_else(|error| panic!("{rel}: {error}"));
            (rel.to_owned(), dx_testing::read_text(&path))
        })
        .collect()
}

#[test]
fn no_lock_records_cc_windows_facts() {
    let locks = locks();
    assert!(locks.len() > 2, "{locks:?}");
    for (rel, text) in locks {
        let lock: serde_json::Value =
            serde_json::from_str(&text).unwrap_or_else(|error| panic!("{rel}: {error}"));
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
