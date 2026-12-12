mod configured;
mod manifests;
mod opam_julia_pins;
mod pub_containers_cabal_swift;
mod ruby_cpan_composer;
mod selectors;
mod validation;
mod workflow;

use crate::edit::request::ConfiguredKind;
use crate::edit::request::EditError;
use crate::edit::request::UpdateRequest;

pub(super) const MAVEN_HEAD: &str =
    "maven = use_extension(\"@rules_jvm_external//:extensions.bzl\", \"maven\")\n";

pub(super) fn maven_module(artifacts: &str) -> String {
    format!("{MAVEN_HEAD}maven.install(\n    artifacts = [\n{artifacts}    ],\n)\n")
}

pub(super) fn widen(source: &str) -> Result<String, EditError> {
    UpdateRequest::parse("github-actions:actions/checkout", &"a".repeat(40))?.plan_edit(source)
}

pub(super) fn configured(
    kind: ConfiguredKind,
    manifests: &[&str],
    repository: Option<&str>,
    selector: &str,
    version: &str,
) -> Result<UpdateRequest, EditError> {
    let manifests_2: Vec<String> = manifests
        .iter()
        .map(|module| (*module).to_owned())
        .collect();
    UpdateRequest::parse_configured_set(kind, "set", &manifests_2, repository, selector, version)
}
