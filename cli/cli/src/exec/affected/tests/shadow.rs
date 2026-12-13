use super::*;

fn shadow_phases(words: &[&str]) -> (bool, bool) {
    let mut next = args::parse(&cli::strings(words)).expect("parses");
    next.affected = false;
    next.shadow = false;
    widen_shadow_scope(&mut next);
    let request = next.umbrella_request().expect("request");
    (request.test.is_some(), request.coverage.is_some())
}

#[test]
fn a_coverage_shadow_run_covers_the_whole_scope() {
    let (test, coverage) = shadow_phases(&["check", "--coverage", "--affected", "--shadow"]);
    assert!(test, "test phase");
    assert!(coverage, "coverage phase");
}

#[test]
fn a_plain_shadow_run_has_no_coverage_phase() {
    let (_test, coverage) = shadow_phases(&["check", "--affected", "--shadow"]);
    assert!(!coverage);
}
