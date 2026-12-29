use super::*;

const SKIPPED: &str =
    "ERROR: Skipping '//a:x': no such target '//a:x': target 'x' not declared in package 'a'";
const REFERENCED: &str = "ERROR: /w/b/BUILD:1:10: no such package '@@dep+//lib': download is disabled and referenced by '//b:t'";

#[test]
fn an_error_names_what_is_missing_and_who_asked_for_it() {
    assert_eq!(skipped_pattern(SKIPPED), Some("//a:x"));
    assert_eq!(missing_target(SKIPPED), Some("//a:x"));
    assert_eq!(missing_package(SKIPPED), None);
    assert_eq!(missing_package(REFERENCED), Some("@@dep+//lib"));
    assert_eq!(missing_repository(REFERENCED), Some("dep+"));
    assert_eq!(referencer(REFERENCED), Some("//b:t"));
    assert_eq!(
        failed_repository("An error occurred during the fetch of repository 'dep+':"),
        Some("dep+")
    );
    assert_eq!(missing_target("no such target ''"), None);
    assert_eq!(
        loading_package("error loading package 'a/b': cannot load"),
        Some("a/b")
    );
    assert_eq!(
        emptied_folder("ERROR: no targets found beneath 'a'"),
        Some("a")
    );
    assert_eq!(
        emptied_folder("ERROR: no targets found beneath ''"),
        Some("")
    );
}

#[test]
fn only_a_target_nothing_references_was_asked_for() {
    for line in [
        SKIPPED,
        "ERROR: no such target '//a:x': target 'x' not declared",
    ] {
        assert!(
            asked_missing_target(line)
                .is_some_and(|error| error.starts_with("no such target '//a:x'")),
            "{line}"
        );
    }
    for line in [
        "ERROR: /w/BUILD:1:1: no such target '//a:x' and referenced by '//b:t'",
        "ERROR: no such target '//a:x' and referenced by '//b:t'",
        "INFO: no such target '//a:x'",
        REFERENCED,
    ] {
        assert_eq!(asked_missing_target(line), None, "{line}");
    }
}
