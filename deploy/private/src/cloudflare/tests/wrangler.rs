use super::site;
use crate::cloudflare::PagesDeployment;
use crate::cloudflare::error::PagesError;
use crate::cloudflare::scan::pages_scan_site;
use crate::cloudflare::wrangler::{pages_parse_output, pages_stage};
use crate::run::pages_redact;
use std::fs;

#[test]
fn pages_stage_copies_and_verifies_each_file() {
    let dir = site(&[("index.html", "<html></html>"), ("app/app.js", "run();")]);
    let files = pages_scan_site(dir.path()).expect("scan");
    let staged = dx_test_scratch::tempdir("dx-deploy-");
    pages_stage(&files, staged.path()).expect("stage");
    for file in &files {
        assert_eq!(
            fs::read(staged.path().join(&file.path)).expect("staged"),
            fs::read(&file.source).expect("source"),
        );
    }
}

#[test]
fn parse_output_rejects_bad_fields() {
    let ok = r#"{"type":"pages-deploy-detailed","deployment_id":"d-1","url":"https://x.pages.dev","pages_project":"p"}"#;
    assert_eq!(
        pages_parse_output(ok, "p", "preview").expect("ok"),
        PagesDeployment {
            id: "d-1".to_owned(),
            url: "https://x.pages.dev".to_owned(),
            environment: "preview".to_owned()
        }
    );
    let bad_url = ok.replace("https://x.pages.dev", "http://x.pages.dev");
    assert!(matches!(
        pages_parse_output(&bad_url, "p", "preview"),
        Err(PagesError::BadUrl)
    ));
    let bad_id = ok.replace("d-1", "d 1");
    assert!(matches!(
        pages_parse_output(&bad_id, "p", "preview"),
        Err(PagesError::BadId)
    ));
    let other = ok.replace("\"p\"", "\"other\"");
    assert!(matches!(
        pages_parse_output(&other, "p", "preview").expect_err("project"),
        PagesError::WrongProject { reported, .. } if reported == "other"
    ));
}

#[test]
fn redact_strips_token_and_control_characters() {
    assert_eq!(
        pages_redact("a tok b \u{1b}[31mred\u{7}", "tok"),
        "a [redacted] b [31mred"
    );
    assert_eq!(pages_redact("plain", ""), "plain");
}
