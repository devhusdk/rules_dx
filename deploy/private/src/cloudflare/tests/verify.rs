use super::{ACCOUNT, SITE, site};
use crate::cloudflare::cloudflare_pages_verify_main;
use std::fs;
use std::path::Path;

#[test]
fn verify_main_writes_the_manifest_and_rejects_bad_sites() {
    let dir = site(&SITE);
    let out = dx_test_scratch::tempdir("dx-deploy-");
    let manifest = out.path().join("m.json");
    let argv = |site: &Path, branch: &str| {
        vec![
            "v".to_owned(),
            ACCOUNT.to_owned(),
            "my-site".to_owned(),
            branch.to_owned(),
            "main".to_owned(),
            site.to_string_lossy().into_owned(),
            manifest.to_string_lossy().into_owned(),
        ]
    };
    assert_eq!(cloudflare_pages_verify_main(&argv(dir.path(), "dev")), 0i32);
    let value: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&manifest).expect("read")).expect("json");
    assert_eq!(value["intent"], "preview");
    assert_eq!(value["project"], "my-site");
    assert_eq!(value["files"].as_array().map(Vec::len), Some(3));
    assert_eq!(cloudflare_pages_verify_main(&argv(dir.path(), "--x")), 1i32);
    let bad = site(&[("index.html", "x"), ("_worker.js", "x")]);
    assert_eq!(cloudflare_pages_verify_main(&argv(bad.path(), "dev")), 1i32);
    assert_eq!(cloudflare_pages_verify_main(&["v".to_owned()]), 1i32);
}
