use super::*;
use dx_sbom::cyclonedx::CycloneDxDocument;
use serde_json::json;
use spdx::identifiers::LICENSES;

fn minimal() -> Value {
    json!({
        "spdxVersion": "SPDX-2.3",
        "dataLicense": "CC0-1.0",
        "SPDXID": "SPDXRef-DOCUMENT",
        "name": "dx-test",
        "documentNamespace": "https://invalid.test/dx",
        "creationInfo": {"created": "1970-01-01T00:00:00Z", "creators": ["Tool: dx"]},
        "packages": [{
            "SPDXID": "SPDXRef-Package",
            "name": "dx",
            "downloadLocation": "NOASSERTION"
        }],
        "relationships": [{
            "spdxElementId": "SPDXRef-DOCUMENT",
            "relationshipType": "DESCRIBES",
            "relatedSpdxElement": "SPDXRef-Package"
        }]
    })
}

fn errors_of(value: &Value) -> Vec<String> {
    spdx_errors(&value.to_string())
}

#[test]
fn a_minimal_document_passes() {
    assert_eq!(errors_of(&minimal()), Vec::<String>::new());
}

#[test]
fn the_builder_output_passes() {
    let mut document = dx_sbom::Document::new("dx-test", "https://invalid.test/dx", &["Tool: dx"]);
    document.packages.push(dx_sbom::SpdxPackage {
        id: "SPDXRef-Package".to_owned(),
        name: "dx".to_owned(),
        download_location: dx_sbom::NOASSERTION.to_owned(),
        files_analyzed: Some(false),
        ..dx_sbom::SpdxPackage::default()
    });
    document
        .relationships
        .push(dx_sbom::describes("SPDXRef-Package"));
    let text = serde_json::to_string(&document).expect("render");
    assert_eq!(spdx_errors(&text), Vec::<String>::new());
}

#[test]
fn verification_code_fails_the_schema() {
    let mut value = minimal();
    value["packages"][0]["verificationCode"] = json!({"packageVerificationCodeValue": "abc"});
    let errors = schema_errors(&value);
    assert!(
        errors
            .iter()
            .any(|message| message.contains("verificationCode")),
        "{errors:?}"
    );
}

#[test]
fn a_missing_creation_info_fails_the_schema() {
    let mut value = minimal();
    let _removed: Option<Value> = value
        .as_object_mut()
        .expect("object")
        .remove("creationInfo");
    let errors = schema_errors(&value);
    assert!(
        errors
            .iter()
            .any(|message| message.contains("creationInfo")),
        "{errors:?}"
    );
}

#[test]
fn a_package_without_download_location_fails_the_schema() {
    let mut value = minimal();
    let _removed: Option<Value> = value["packages"][0]
        .as_object_mut()
        .expect("object")
        .remove("downloadLocation");
    let errors = schema_errors(&value);
    assert!(
        errors
            .iter()
            .any(|message| message.contains("downloadLocation")),
        "{errors:?}"
    );
}

#[test]
fn a_null_field_fails_the_schema() {
    let mut value = minimal();
    value["packages"][0]["filesAnalyzed"] = Value::Null;
    assert_ne!(schema_errors(&value), Vec::<String>::new());
}

#[test]
fn a_label_as_element_id_passes_the_schema_but_fails_the_reference_check() {
    let mut value = minimal();
    value["relationships"][0] = json!({
        "spdxElementId": "//services/payments:image",
        "relationshipType": "DESCRIBES",
        "relatedSpdxElement": "SPDXRef-DOCUMENT"
    });
    assert_eq!(schema_errors(&value), Vec::<String>::new());
    let errors = errors_of(&value);
    assert!(
        errors
            .iter()
            .any(|message| message.contains("//services/payments:image")),
        "{errors:?}"
    );
}

fn cyclonedx_document() -> CycloneDxDocument {
    use dx_sbom::cyclonedx::{CdxComponent, license_choices};
    let mut document = CycloneDxDocument::new("//app", "1970-01-01T00:00:00Z", "dx-license");
    for (index, license) in ["MIT", "MIT OR Apache-2.0", "UNKNOWN"].iter().enumerate() {
        document.add_library(CdxComponent {
            kind: "library".to_owned(),
            bom_ref: format!("pkg-{index}"),
            name: format!("dep{index}"),
            version: "1.0.0".to_owned(),
            purl: format!("pkg:cargo/dep{index}@1.0.0"),
            licenses: license_choices(license),
        });
    }
    document
}

#[test]
fn the_cyclonedx_builder_output_passes() {
    let text = serde_json::to_string(&cyclonedx_document()).expect("render");
    assert_eq!(cyclonedx_errors(&text), Vec::<String>::new());
}

#[test]
fn a_cyclonedx_document_with_a_bad_license_id_fails_the_schema() {
    let mut value = serde_json::to_value(cyclonedx_document()).expect("value");
    value["components"][0]["licenses"] = json!([{"license": {"id": "Not-A-License"}}]);
    assert_ne!(cyclonedx_schema_errors(&value), Vec::<String>::new());
}

#[test]
fn a_cyclonedx_document_without_a_spec_version_fails_the_schema() {
    let mut value = serde_json::to_value(cyclonedx_document()).expect("value");
    let _removed: Option<Value> = value.as_object_mut().expect("object").remove("specVersion");
    assert_ne!(cyclonedx_schema_errors(&value), Vec::<String>::new());
}

#[test]
fn a_dangling_cyclonedx_dependency_fails_the_reference_check() {
    let mut document = cyclonedx_document();
    document.dependencies[0]
        .depends_on
        .push("missing".to_owned());
    let text = serde_json::to_string(&document).expect("render");
    assert!(
        cyclonedx_errors(&text)
            .iter()
            .any(|message| message.contains("missing")),
        "{:?}",
        cyclonedx_errors(&text)
    );
}

#[test]
fn every_spdx_license_id_passes_the_cyclonedx_schema() {
    use dx_sbom::cyclonedx::{CdxComponent, license_choices};
    let mut document = CycloneDxDocument::new("//app", "1970-01-01T00:00:00Z", "dx-license");
    for (index, license) in LICENSES.iter().enumerate() {
        document.add_library(CdxComponent {
            kind: "library".to_owned(),
            bom_ref: format!("pkg-{index}"),
            name: license.name.to_owned(),
            version: "1.0.0".to_owned(),
            purl: format!("pkg:cargo/dep{index}@1.0.0"),
            licenses: license_choices(license.name),
        });
    }
    let text = serde_json::to_string(&document).expect("render");
    assert_eq!(cyclonedx_errors(&text), Vec::<String>::new());
}

#[test]
fn a_license_id_newer_than_the_schema_is_an_expression() {
    use dx_sbom::cyclonedx::{CdxLicenseChoice, license_choices};
    assert_eq!(
        license_choices("HDF5"),
        vec![CdxLicenseChoice::Expression {
            expression: "HDF5".to_owned()
        }]
    );
    assert!(matches!(
        license_choices("MIT").as_slice(),
        &[CdxLicenseChoice::License { .. }]
    ));
}
