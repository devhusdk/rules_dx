use super::parse;
use crate::{
    BINARY_RELEASE_BASE, DEFAULT_RELEASE_BASE, ModuleError, ReleaseSource, binary_release_base,
    release_base, release_url,
};

const MIRROR: &str = "https://mirror.example/r";

fn release(base: &str, version: &str) -> ReleaseSource {
    ReleaseSource {
        integrity: format!("sha256-{version}"),
        strip_prefix: format!("rules_dx-{version}"),
        url: release_url(base, version, &format!("rules_dx-{version}.tar.gz")),
    }
}

#[test]
fn release_url_joins_the_tag_and_the_asset() {
    assert_eq!(
        release_url("http://127.0.0.1:9/r/", "1.2.3", "a"),
        "http://127.0.0.1:9/r/v1.2.3/a"
    );
}

#[test]
fn release_base_allows_https_and_loopback_http_only() {
    assert_eq!(release_base(None).expect("default"), DEFAULT_RELEASE_BASE);
    assert_eq!(release_base(Some("")).expect("empty"), DEFAULT_RELEASE_BASE);
    for unset in [None, Some("")] {
        assert_eq!(
            binary_release_base(unset).expect("binary default"),
            BINARY_RELEASE_BASE
        );
    }
    for ok in [
        MIRROR,
        "http://127.0.0.1:8080/r",
        "http://localhost/r",
        "http://[::1]:1/r",
    ] {
        assert_eq!(release_base(Some(ok)).expect(ok), ok);
        assert_eq!(binary_release_base(Some(ok)).expect(ok), ok);
    }
    for bad in [
        "http://example.com/r",
        "http://127.0.0.1.evil.com/r",
        "http://localhost@evil.com/r",
        "ftp://127.0.0.1/r",
        "https://",
        "https:///r",
        "https://:443/r",
        "https://user:pw@mirror.example/r",
        "https://mirror.example@evil.example/r",
        "file:///tmp",
    ] {
        let error = release_base(Some(bad)).expect_err(bad);
        assert!(!error.contains("pw@"), "{error}");
    }
}

#[test]
fn an_appended_release_override_is_recognised_and_replaced() {
    for base in [DEFAULT_RELEASE_BASE, MIRROR] {
        let module = "bazel_dep(name = \"rules_dx\", version = \"1.0.0\")\n";
        let appended = parse(module)
            .append_release_override(&release(base, "1.0.0"))
            .expect("appends");
        let tail = appended.strip_prefix(module).expect("keeps the module");
        assert!(parse(tail).is_only_release_override("1.0.0", Some(MIRROR)));
        assert!(!parse(tail).is_only_release_override("1.0.1", Some(MIRROR)));
        assert!(!parse(&appended).is_only_release_override("1.0.0", Some(MIRROR)));

        let replaced = parse(&appended)
            .replace_release_override("1.0.0", Some(MIRROR), &release(base, "2.0.0"))
            .expect("replaces")
            .expect("finds it");
        assert_eq!(
            replaced,
            appended
                .replace("sha256-1.0.0", "sha256-2.0.0")
                .replace("rules_dx-1.0.0", "rules_dx-2.0.0")
                .replace("v1.0.0", "v2.0.0")
        );
    }
}

#[test]
fn an_override_of_something_else_is_left_alone() {
    let other = "archive_override(\n    module_name = \"rules_dx\",\n    urls = [\"https://example.com/fork.tar.gz\"],\n)\n";
    assert_eq!(
        parse(other)
            .replace_release_override("1.0.0", None, &release(DEFAULT_RELEASE_BASE, "2.0.0"))
            .expect("reads"),
        None
    );
}

#[test]
fn a_value_that_would_escape_the_string_is_refused() {
    let mut broken = release(DEFAULT_RELEASE_BASE, "1.0.0");
    broken.integrity = "\")\nprint(\"".to_owned();
    assert_eq!(
        parse("").append_release_override(&broken),
        Err(ModuleError::UnsafeString {
            value: broken.integrity.clone()
        })
    );
}
