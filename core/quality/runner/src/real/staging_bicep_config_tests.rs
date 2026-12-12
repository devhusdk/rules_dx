use super::pin_bicep_cache;
use std::path::Path;

#[test]
fn commented_config_is_still_pinned_to_scratch() {
    let bound = b"{\n // host cache\n \"cacheRootDirectory\": \"/host/x//y\", /* c */\n \"analyzers\": {}\n}".to_vec();
    let out = String::from_utf8(pin_bicep_cache(Some(bound), Path::new("/scratch"))).unwrap();
    assert!(!out.contains("/host"), "{out}");
    assert!(out.contains("/scratch"), "{out}");
    assert!(out.contains("analyzers"), "{out}");
}
