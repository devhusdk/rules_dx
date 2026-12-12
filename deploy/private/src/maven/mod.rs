use crate::run::OwnerGate;

mod api;
mod coordinates;
mod error;
mod launch;
mod live;
mod pom;
mod repo;
mod signing;
#[cfg(test)]
pub(crate) mod tests;

pub(crate) use launch::{MavenLaunch, maven_main};

const MAVEN_CHECKSUMS: [&str; 4] = ["md5", "sha1", "sha256", "sha512"];

pub(crate) const MAVEN_CENTRAL_CLASSIFIERS: [&str; 2] = ["sources", "javadoc"];

const MAVEN_PUBLISHER_URL: &str = "https://central.sonatype.com/api/v1/publisher/";

pub(crate) const MAVEN_GATE: OwnerGate = OwnerGate {
    tool: "maven_deploy",
    action: "staging",
    credentials: &["MAVEN_USERNAME", "MAVEN_PASSWORD"],
    approved: "MAVEN_PUBLISH_APPROVED",
};

const MAVEN_CENTRAL_READ_URL: &str = "https://repo1.maven.org/maven2";
