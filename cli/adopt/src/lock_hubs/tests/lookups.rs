use crate::lock_hubs::{lock_of, manifest_of, state_of};

#[test]
fn a_hub_without_lock_or_state_is_an_error() {
    let no_lock = dx_families::hubs()
        .iter()
        .find(|hub| hub.lock.is_none())
        .expect("a hub without lock");
    let error = lock_of(&no_lock.ecosystem).expect_err("no lock");
    assert!(error.to_string().contains("has no lock"), "{error}");
    let no_state = dx_families::hubs()
        .iter()
        .find(|hub| hub.state.is_none())
        .expect("a hub without state");
    let state_error = state_of(&no_state.ecosystem).expect_err("no state");
    assert!(
        state_error.to_string().contains("has no state"),
        "{state_error}"
    );
}

#[test]
fn an_unknown_ecosystem_is_an_error_not_a_panic() {
    for lookup in [lock_of, manifest_of, state_of] {
        let error = lookup("no-such-ecosystem").expect_err("unknown");
        assert!(
            error
                .to_string()
                .contains("no setup.hubs entry for no-such-ecosystem"),
            "{error}"
        );
    }
}
