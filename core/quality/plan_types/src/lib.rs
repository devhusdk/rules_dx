#![deny(clippy::indexing_slicing, clippy::string_slice)]

extern crate alloc;

pub mod cue;
pub mod entry;
pub mod json_schema;
pub mod outcome;

pub const DART_OPTIONS_REL: &str = "analysis_options.yaml";
pub const DART_REPORT_REL: &str = ".dx-dart-report.json";
pub const DETEKT_REPORT_REL: &str = ".dx-detekt/report.xml";
pub const JET_REPORT_REL: &str = ".dx-jet/report.json";
pub const JULIALINT_REPORT_REL: &str = ".dx-julialint/report.json";
pub const KUBECONFORM_DOCS_REL: &str = "dx-kubeconform/docs";
pub const LUALS_REPORT_REL: &str = ".dx-luals/check.json";
pub const OCI_LAYOUT_DIR_REL: &str = "dx-oci-layout";
pub const TOMBI_REPORT_REL: &str = "dx-tombi/report.json";
pub const ZANUDA_REPORT_REL: &str = "dx-zanuda/out.jsonl";

#[inline]
#[must_use]
pub fn reads_file(rel: &str) -> bool {
    [
        "dx-clang-syntax/",
        "dx-compile-check/",
        "dx-elixirc/",
        "dx-erlc/",
        "dx-fsc/",
        "dx-nvcc-syntax/",
        "dx-roslyn/",
        "dx-tsc/",
    ]
    .iter()
    .any(|dir| rel.starts_with(dir))
}
