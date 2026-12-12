use super::ACCOUNT;
use crate::cloudflare::identity::{pages_identity_error, pages_intent};

#[test]
fn identity_validation() {
    assert_eq!(
        pages_identity_error(ACCOUNT, "my-site", "main", "main"),
        None
    );
    for (account, project, branch, prod, want) in [
        ("short", "p", "b", "main", "invalid account_id"),
        (ACCOUNT, "My_Site", "b", "main", "invalid project"),
        (ACCOUNT, "-p", "b", "main", "invalid project"),
        (ACCOUNT, "p", "", "main", "invalid branch"),
        (ACCOUNT, "p", "--evil", "main", "invalid branch"),
        (ACCOUNT, "p", "a b", "main", "invalid branch"),
        (ACCOUNT, "p", "b", "a..b", "invalid production_branch"),
    ] {
        let error = pages_identity_error(account, project, branch, prod).expect(want);
        assert!(error.contains(want), "{error}");
    }
}

#[test]
fn intent_follows_the_production_branch() {
    assert_eq!(pages_intent("main", "main"), "production");
    assert_eq!(pages_intent("dev", "main"), "preview");
}
