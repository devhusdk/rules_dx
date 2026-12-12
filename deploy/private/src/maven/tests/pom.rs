use super::central_pom;
use crate::maven::pom::{maven_pom_metadata_error, maven_pom_version};
use std::fs;

#[test]
fn maven_pom_metadata_error_reports_missing_central_fields() {
    let good = central_pom("com.example", "demo", "1.0.0");
    assert_eq!(
        maven_pom_metadata_error(good.as_bytes(), "com.example", "demo", "1.0.0"),
        None
    );
    let fixture = fs::read(dx_testing::env_file("MAVEN_DEMO_POM")).expect("pom fixture");
    assert_eq!(
        maven_pom_metadata_error(&fixture, "com.example", "maven_demo", "0.0.0"),
        None
    );
    let parent = good.replace(
        "<groupId>com.example</groupId>",
        "<parent><groupId>com.example</groupId></parent>",
    );
    assert_eq!(
        maven_pom_metadata_error(parent.as_bytes(), "com.example", "demo", "1.0.0"),
        None
    );
    for (from, field) in [
        ("<groupId>com.example</groupId>", "groupId"),
        ("<artifactId>demo</artifactId>", "artifactId"),
        ("<version>1.0.0</version>", "version"),
        ("<name>demo</name>", "name"),
        ("<description>Test &amp; demo.</description>", "description"),
        ("<url>https://example.com/demo</url>\n  <licenses>", "url"),
        ("<name>MIT</name>", "licenses/license/name"),
        (
            "<developer><name>dx</name></developer>",
            "developers/developer",
        ),
        ("<url>https://example.com/demo</url>\n  </scm>", "scm/url"),
        (
            "<connection>scm:git:https://example.com/demo.git</connection>",
            "scm/connection",
        ),
        (
            "<developerConnection>scm:git:ssh://git@example.com/demo.git</developerConnection>",
            "scm/developerConnection",
        ),
    ] {
        assert!(good.contains(from), "{from}");
        let to = if from.ends_with("<licenses>") {
            "<licenses>"
        } else if from.ends_with("</scm>") {
            "</scm>"
        } else {
            ""
        };
        let pom = good.replacen(from, to, 1);
        assert_eq!(
            maven_pom_metadata_error(pom.as_bytes(), "com.example", "demo", "1.0.0"),
            Some(format!("pom is not Central-ready: missing {field}")),
            "{field}"
        );
    }
    assert_eq!(
        maven_pom_metadata_error(good.as_bytes(), "com.other", "demo", "2.0.0"),
        Some(
            "pom is not Central-ready: groupId is 'com.example', want 'com.other'; version is '1.0.0', want '2.0.0'"
                .to_owned()
        )
    );
    let war = good.replace("<packaging>jar</packaging>", "<packaging>war</packaging>");
    assert_eq!(
        maven_pom_metadata_error(war.as_bytes(), "com.example", "demo", "1.0.0"),
        Some("pom is not Central-ready: packaging is 'war', want jar".to_owned())
    );
    let empty = maven_pom_metadata_error(b"<project/>", "g", "a", "1").expect("empty pom");
    assert!(
        empty.contains("missing groupId") && empty.contains("developers/developer"),
        "{empty}"
    );
    assert_eq!(
        maven_pom_metadata_error(b"<settings/>", "g", "a", "1"),
        Some("pom root is <settings>, want <project>".to_owned())
    );
    assert!(maven_pom_metadata_error(b"<project><name>", "g", "a", "1").is_some());
}

#[test]
fn maven_version_comes_from_the_pom() {
    let pom = central_pom("com.example", "demo", "1.2.3");
    assert_eq!(
        maven_pom_version(pom.as_bytes(), "").expect("pom version"),
        "1.2.3"
    );
    assert_eq!(
        maven_pom_version(pom.as_bytes(), "1.2.3").expect("matching version"),
        "1.2.3"
    );
    let mismatch = maven_pom_version(pom.as_bytes(), "2.0.0")
        .expect_err("mismatch")
        .to_string();
    assert!(
        mismatch.contains("pom declares version 1.2.3, BUILD declares 2.0.0"),
        "{mismatch}"
    );
    let _failure = maven_pom_version(b"<project/>", "").expect_err("expected an error");
}
