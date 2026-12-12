use crate::http;
use crate::pypi::auth::{
    PypiAuth, pypi_auth, pypi_cross_repo_refusal, pypi_mint_endpoint, pypi_mint_token,
};
use crate::test_support::static_registry;
use base64::engine::general_purpose;

const CROSS_REPO_REFUSAL: &str = "PyPI trusted publishing does not accept a \
    reusable workflow from another repository \
    (devhusdk/rules_dx/.github/workflows/reusable-release.yml@refs/tags/x/y); \
    set PYPI_API_TOKEN or publish from a workflow in acme/widget";

#[test]
fn pypi_auth_prefers_the_token_variable() {
    fn auth(pairs: &[(&str, &str)]) -> PypiAuth {
        pypi_auth(|key| {
            pairs
                .iter()
                .find(|name_row| {
                    let (name, _) = **name_row;
                    name == key
                })
                .map_or(String::new(), |value_row| {
                    let (_, value) = *value_row;
                    value.to_owned()
                })
        })
    }
    let url = ("ACTIONS_ID_TOKEN_REQUEST_URL", "https://ci/token");
    let request = ("ACTIONS_ID_TOKEN_REQUEST_TOKEN", "t");
    assert_eq!(auth(&[]), PypiAuth::Missing);
    assert_eq!(auth(&[url]), PypiAuth::Missing);
    assert_eq!(auth(&[url, request]), PypiAuth::TrustedPublishing);
    assert_eq!(
        auth(&[url, request, ("PYPI_API_TOKEN", "pypi-x")]),
        PypiAuth::Token("pypi-x".to_owned())
    );
}

#[test]
fn pypi_mint_endpoint_names_audience() {
    assert_eq!(
        pypi_mint_endpoint("https://upload.pypi.org/"),
        Some(("pypi", "https://pypi.org/_/oidc/mint-token".to_owned()))
    );
    assert_eq!(
        pypi_mint_endpoint("https://test.pypi.org/").map(|(audience, _)| audience),
        Some("testpypi")
    );
    assert_eq!(pypi_mint_endpoint("https://example.org/"), None);
}

fn fake_jwt(claims: &serde_json::Value) -> String {
    use base64::Engine as _;
    let part = |bytes: &[u8]| general_purpose::URL_SAFE_NO_PAD.encode(bytes);
    format!(
        "{}.{}.sig",
        part(br#"{"alg":"RS256"}"#),
        part(claims.to_string().as_bytes())
    )
}

fn cross_repo_jwt() -> String {
    fake_jwt(&serde_json::json!({
        "repository": "acme/widget",
        "job_workflow_ref": "devhusdk/rules_dx/.github/workflows/reusable-release.yml@refs/tags/x/y",
    }))
}

#[test]
fn pypi_cross_repo_workflow_is_refused() {
    assert_eq!(
        pypi_cross_repo_refusal(&cross_repo_jwt())
            .map(|refusal| refusal.to_string())
            .as_deref(),
        Some(CROSS_REPO_REFUSAL)
    );
    let same = fake_jwt(&serde_json::json!({
        "repository": "Acme/Widget",
        "job_workflow_ref": "acme/widget/.github/workflows/release.yml@refs/heads/main",
    }));
    assert!(pypi_cross_repo_refusal(&same).is_none());
    assert!(pypi_cross_repo_refusal("junk").is_none());
}

#[test]
fn pypi_mint_refuses_cross_repo_before_exchange() {
    let jwt = cross_repo_jwt();
    let origin = static_registry(|_| {
        vec![(
            "/token?audience=testpypi".to_owned(),
            serde_json::json!({ "value": jwt }).to_string().into_bytes(),
        )]
    });
    let url = format!("{origin}/token");
    let vars = |key: &str| match key {
        "ACTIONS_ID_TOKEN_REQUEST_URL" => url.clone(),
        "ACTIONS_ID_TOKEN_REQUEST_TOKEN" => "request".to_owned(),
        _ => String::new(),
    };
    assert_eq!(
        pypi_mint_token(&http::test_client(), "https://test.pypi.org/legacy/", vars)
            .map_err(|error| error.to_string()),
        Err(CROSS_REPO_REFUSAL.to_owned())
    );
}
