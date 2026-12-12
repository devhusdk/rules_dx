use super::error::PypiError;
use crate::http;
use crate::run;
use base64::engine::general_purpose;

pub(super) const PYPI_OIDC_ENV: &[&str] = &[
    "ACTIONS_ID_TOKEN_REQUEST_URL",
    "ACTIONS_ID_TOKEN_REQUEST_TOKEN",
    "SIGSTORE_ID_TOKEN",
    "REQUESTS_CA_BUNDLE",
    "SSL_CERT_FILE",
];

#[derive(Debug, PartialEq)]
pub(super) enum PypiAuth {
    Missing,
    Token(String),
    TrustedPublishing,
}

fn pypi_oidc_present(var: impl Fn(&str) -> String) -> bool {
    !var("ACTIONS_ID_TOKEN_REQUEST_URL").is_empty()
        && !var("ACTIONS_ID_TOKEN_REQUEST_TOKEN").is_empty()
}

pub(super) fn pypi_auth(var: impl Fn(&str) -> String) -> PypiAuth {
    let token = var("PYPI_API_TOKEN");
    if !token.is_empty() {
        PypiAuth::Token(token)
    } else if pypi_oidc_present(&var) {
        PypiAuth::TrustedPublishing
    } else {
        PypiAuth::Missing
    }
}

pub(super) fn pypi_mint_endpoint(registry_url: &str) -> Option<(&'static str, String)> {
    let rest = registry_url.strip_prefix("https://")?;
    let host = rest.split('/').next()?;
    match host {
        "upload.pypi.org" => Some(("pypi", "https://pypi.org/_/oidc/mint-token".to_owned())),
        "test.pypi.org" => Some((
            "testpypi",
            "https://test.pypi.org/_/oidc/mint-token".to_owned(),
        )),
        _ => None,
    }
}

pub(super) fn pypi_cross_repo_refusal(jwt: &str) -> Option<PypiError> {
    use base64::Engine as _;
    let payload = jwt.split('.').nth(1)?.trim_end_matches('=');
    let claims: serde_json::Value =
        serde_json::from_slice(&general_purpose::URL_SAFE_NO_PAD.decode(payload).ok()?).ok()?;
    let workflow_ref = claims.get("job_workflow_ref")?.as_str()?;
    let repository = claims.get("repository")?.as_str()?;
    let (workflow_repo, _) = workflow_ref.split_once("/.github/workflows/")?;
    (!workflow_repo.eq_ignore_ascii_case(repository)).then(|| PypiError::CrossRepo {
        workflow_ref: workflow_ref.to_owned(),
        repository: repository.to_owned(),
    })
}

fn pypi_mint_errors(body: &[u8]) -> String {
    let Ok(value) = serde_json::from_slice::<serde_json::Value>(body) else {
        return String::from_utf8_lossy(body).trim().to_owned();
    };
    value
        .get("errors")
        .and_then(serde_json::Value::as_array)
        .map(|errors| {
            errors
                .iter()
                .map(|error| {
                    let field = |key| error.get(key).and_then(serde_json::Value::as_str);
                    format!(
                        "{}: {}",
                        field("code").unwrap_or("?"),
                        field("description").unwrap_or("")
                    )
                })
                .collect::<Vec<_>>()
                .join("; ")
        })
        .unwrap_or_default()
}

pub(super) fn pypi_mint_token(
    client: &dx_http::Client,
    registry_url: &str,
    var: impl Fn(&str) -> String,
) -> Result<String, PypiError> {
    let (audience, mint) = pypi_mint_endpoint(registry_url)
        .ok_or_else(|| PypiError::NoTrustedPublishing(registry_url.to_owned()))?;
    let mut url = var("ACTIONS_ID_TOKEN_REQUEST_URL");
    url.push(if url.contains('?') { '&' } else { '?' });
    url.push_str("audience=");
    url.push_str(&http::query_escape(audience));
    let authorization = format!("bearer {}", var("ACTIONS_ID_TOKEN_REQUEST_TOKEN"));
    let identity = client
        .text(&url, &[("Authorization", authorization.as_str())], 64 << 10)
        .map_err(PypiError::IdentityRequest)?;
    let jwt = serde_json::from_str::<serde_json::Value>(&identity)
        .ok()
        .and_then(|value| value.get("value")?.as_str().map(str::to_owned))
        .ok_or(PypiError::IdentityNoValue)?;
    if let Some(refusal) = pypi_cross_repo_refusal(&jwt) {
        return Err(refusal);
    }
    let body = serde_json::json!({ "token": jwt }).to_string();
    let reply = client
        .send(
            dx_http::Method::Post,
            &mint,
            &[("Content-Type", "application/json")],
            dx_http::Body::Bytes(body.as_bytes()),
            64 << 10,
        )
        .map_err(PypiError::Exchange)?;
    let token = serde_json::from_slice::<serde_json::Value>(&reply.body)
        .ok()
        .and_then(|value| value.get("token")?.as_str().map(str::to_owned))
        .filter(|token| !token.is_empty());
    if let (true, Some(token_next)) = ((200..300).contains(&reply.status), token) {
        return Ok(token_next);
    }
    Err(PypiError::ExchangeRefused {
        status: reply.status,
        detail: pypi_scrub(pypi_mint_errors(&reply.body).as_bytes(), &jwt),
    })
}

pub(super) fn pypi_credentials(
    auth: PypiAuth,
    mint: impl FnOnce() -> Result<String, PypiError>,
) -> Result<(String, bool), PypiError> {
    match auth {
        PypiAuth::Token(token) => Ok((token, false)),
        PypiAuth::TrustedPublishing => mint().map(|token| (token, true)),
        PypiAuth::Missing => Err(PypiError::MissingCredentials),
    }
}

pub(super) fn pypi_scrub(text: &[u8], token: &str) -> String {
    run::pages_redact(&String::from_utf8_lossy(text), token)
}
