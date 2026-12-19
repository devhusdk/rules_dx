use super::pin_bicep_cache;
use std::path::Path;

#[test]
fn commented_config_is_still_pinned_to_scratch() {
    let bound = b"{\n // host cache\n \"cacheRootDirectory\": \"/host/x//y\", /* c */\n \"analyzers\": {}\n}".to_vec();
    let out: serde_json::Value =
        serde_json::from_slice(&pin_bicep_cache(Some(bound), Path::new("/scratch")))
            .expect("the pinned config is JSON");
    let cache = out["cacheRootDirectory"].as_str().unwrap_or_default();
    assert!(
        Path::new(cache).starts_with("/scratch"),
        "the bicep module cache stays in scratch, not on the host: {out}"
    );
    assert_eq!(
        out["analyzers"],
        serde_json::json!({}),
        "the user's other settings survive: {out}"
    );
}
