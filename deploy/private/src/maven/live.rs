use super::MAVEN_GATE;
use super::error::MavenError;
use super::signing::MavenSigner;
use crate::http;
use crate::run::placeholder_refusal;
use std::io;
use std::path::Path;

pub(crate) struct MavenLive {
    pub(crate) password: String,
    pub(crate) signer: Option<MavenSigner>,
    pub(crate) unsigned: bool,
    pub(crate) username: String,
}

pub(crate) fn maven_upload_bundle(
    client: &dx_http::Client,
    base_url: &str,
    bearer: &str,
    name: &str,
    zip: &[u8],
) -> Result<String, MavenError> {
    let url = format!(
        "{base_url}upload?publishingType=USER_MANAGED&name={}",
        http::query_escape(name)
    );
    let form = http::multipart_form(
        &[],
        "bundle",
        "bundle.zip",
        &mut io::Cursor::new(zip),
        Path::new("bundle.zip"),
    )
    .map_err(|error| MavenError::TempDir(io::Error::other(error)))?;
    let length = form.length.to_string();
    let response = client
        .send(
            dx_http::Method::Post,
            &url,
            &[
                ("Authorization", bearer),
                ("Content-Type", form.content_type.as_str()),
                ("Content-Length", length.as_str()),
            ],
            dx_http::Body::File(Box::new(form.file)),
            2048,
        )
        .map_err(|source| MavenError::Upload {
            url: url.clone(),
            source,
        })?;
    let status = response.status;
    let text = response.text().trim().to_owned();
    match status {
        201 if !text.is_empty() => Ok(text),
        201 => Err(MavenError::NoDeploymentId(url)),
        401 | 403 => Err(MavenError::BadCredentials),
        _ => Err(MavenError::UploadFailed { url, status, text }),
    }
}

pub(crate) fn maven_live_gate(
    env: &dyn Fn(&str) -> String,
    version: &str,
) -> Result<MavenLive, MavenError> {
    if let Some(error) = placeholder_refusal("maven_deploy", version) {
        return Err(MavenError::Refused(error));
    }
    if version.contains("-SNAPSHOT") {
        return Err(MavenError::Snapshot);
    }
    let secrets = MAVEN_GATE.authorize(env).map_err(MavenError::Refused)?;
    let passphrase = env("MAVEN_GPG_PASSPHRASE");
    let key = env("MAVEN_GPG_KEY");
    let signer = if key.is_empty() {
        None
    } else {
        Some(MavenSigner::from_armored(&key, &passphrase)?)
    };
    if key.is_empty() && !passphrase.is_empty() {
        return Err(MavenError::PassphraseWithoutKey);
    }
    let unsigned = signer.is_none();
    if unsigned && env("MAVEN_ALLOW_UNSIGNED") != "1" {
        return Err(MavenError::Unsigned);
    }
    Ok(MavenLive {
        username: secrets.get("MAVEN_USERNAME").to_owned(),
        password: secrets.get("MAVEN_PASSWORD").to_owned(),
        signer,
        unsigned,
    })
}
