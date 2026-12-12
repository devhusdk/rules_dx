use super::{PASSPHRASE, test_key};
use crate::maven::live::maven_live_gate;

const APPROVED: [(&str, &str); 3] = [
    ("MAVEN_USERNAME", "user"),
    ("MAVEN_PASSWORD", "pass"),
    ("MAVEN_PUBLISH_APPROVED", "1"),
];

fn gate_env<'input>(
    vars: &'input [(&'input str, &'input str)],
) -> impl Fn(&str) -> String + 'input {
    move |key: &str| {
        vars.iter()
            .find(|name_row| {
                let (name, _) = **name_row;
                name == key
            })
            .map(|value_row| {
                let (_, value) = *value_row;
                value.to_owned()
            })
            .unwrap_or_default()
    }
}

fn gate_error(vars: &[(&str, &str)], version: &str) -> Option<String> {
    maven_live_gate(&gate_env(vars), version)
        .err()
        .map(|error| error.tool_message())
}

#[test]
fn maven_live_gate_refuses_placeholder_versions() {
    for version in ["0.0.0", "v0.0.0", "0.0.0-dryrun", "v0.0.0-dryrun"] {
        let error = gate_error(&APPROVED, version).expect("placeholder refused");
        assert!(error.contains("set a real version"), "{error}");
        assert!(error.contains(version), "{error}");
    }
}

#[test]
fn maven_gate_rejects_snapshot_version() {
    let mut vars = APPROVED.to_vec();
    vars.push(("MAVEN_GPG_PASSPHRASE", "pw"));
    for version in ["1.0.0-SNAPSHOT", "1.0-SNAPSHOT+b5"] {
        let error = gate_error(&vars, version).expect("snapshot refused");
        assert!(error.contains("refuses -SNAPSHOT versions"), "{error}");
    }
}

#[test]
fn maven_gate_rejects_missing_credentials() {
    for vars in [
        &[("MAVEN_PASSWORD", "pass"), ("MAVEN_PUBLISH_APPROVED", "1")][..],
        &[("MAVEN_USERNAME", "user"), ("MAVEN_PUBLISH_APPROVED", "1")][..],
    ] {
        let error = gate_error(vars, "1.0.0").expect("refused");
        assert!(
            error.contains("MAVEN_USERNAME") && error.contains("MAVEN_PASSWORD"),
            "{error}"
        );
    }
}

#[test]
fn maven_gate_rejects_missing_approval() {
    let error = gate_error(&APPROVED[..2], "1.0.0").expect("refused");
    assert!(error.contains("MAVEN_PUBLISH_APPROVED=1"), "{error}");
}

#[test]
fn maven_gate_rejects_unsigned_without_allow_and_accepts_with_allow() {
    let error = gate_error(&APPROVED, "1.0.0").expect("unsigned refused");
    assert!(
        error.contains("no MAVEN_GPG_KEY") && error.contains("MAVEN_ALLOW_UNSIGNED=1"),
        "{error}"
    );
    let mut vars = APPROVED.to_vec();
    vars.push(("MAVEN_ALLOW_UNSIGNED", "1"));
    let live = maven_live_gate(&gate_env(&vars), "1.0.0").expect("unsigned allowed");
    assert!(live.unsigned);
    assert!(live.signer.is_none());
    assert_eq!(
        (live.username.as_str(), live.password.as_str()),
        ("user", "pass")
    );
    let (secret, _) = test_key(false);
    let mut vars_next = APPROVED.to_vec();
    vars_next.push(("MAVEN_GPG_KEY", &secret));
    vars_next.push(("MAVEN_GPG_PASSPHRASE", PASSPHRASE));
    let live_checked = maven_live_gate(&gate_env(&vars_next), "1.0.0").expect("signed");
    assert!(!live_checked.unsigned);
    assert!(live_checked.signer.is_some());
}

#[test]
fn maven_gate_rejects_passphrase_without_key() {
    for allow in [false, true] {
        let mut vars = APPROVED.to_vec();
        vars.push(("MAVEN_GPG_PASSPHRASE", PASSPHRASE));
        if allow {
            vars.push(("MAVEN_ALLOW_UNSIGNED", "1"));
        }
        let error = gate_error(&vars, "1.0.0").expect("refused");
        assert!(error.contains("without MAVEN_GPG_KEY"));
        assert!(!error.contains(PASSPHRASE));
    }
}

#[test]
fn maven_gate_rejects_bad_key_or_passphrase() {
    let (secret, public) = test_key(true);
    for (key, passphrase, want) in [
        (
            "not a key",
            PASSPHRASE,
            "maven_deploy: MAVEN_GPG_KEY is not an armored OpenPGP secret key",
        ),
        (
            public.as_str(),
            PASSPHRASE,
            "maven_deploy: MAVEN_GPG_KEY is not an armored OpenPGP secret key",
        ),
        (
            secret.as_str(),
            "wrong-passphrase",
            "maven_deploy: MAVEN_GPG_PASSPHRASE does not unlock MAVEN_GPG_KEY",
        ),
        (
            secret.as_str(),
            "",
            "maven_deploy: MAVEN_GPG_PASSPHRASE does not unlock MAVEN_GPG_KEY",
        ),
    ] {
        let mut vars = APPROVED.to_vec();
        vars.push(("MAVEN_GPG_KEY", key));
        vars.push(("MAVEN_GPG_PASSPHRASE", passphrase));
        let error = gate_error(&vars, "1.0.0").expect("refused");
        assert!(
            error.starts_with(want) && error.ends_with("; refusing"),
            "{error}"
        );
        assert!(!error.contains(PASSPHRASE) && !error.contains("wrong-passphrase"));
        assert!(!error.contains("PGP PRIVATE KEY"));
    }
}
