use crate::text::{check_safe, line_end, line_ending, splice, text_at};
use crate::types::{Call, ModuleError, Value};
use crate::{ModuleFile, RULES_DX};
use dx_env_vars::RELEASE_BASE_URL;

pub const DEFAULT_RELEASE_BASE: &str = "https://github.com/devhusdk/rules_dx/releases/download";
pub const BINARY_RELEASE_BASE: &str =
    "https://github.com/devhusdk/rules_dx_prebuilts/releases/download";

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ReleaseSource {
    pub integrity: String,
    pub strip_prefix: String,
    pub url: String,
}

#[must_use]
#[inline]
pub fn release_url(base: &str, version: &str, asset: &str) -> String {
    format!("{}/v{version}/{asset}", base.trim_end_matches('/'))
}

#[must_use]
#[inline]
pub fn source_archive_name(version: &str) -> String {
    format!("{RULES_DX}-{version}.tar.gz")
}

#[inline]
pub fn release_base(value: Option<&str>) -> Result<String, String> {
    mirror_or(value, DEFAULT_RELEASE_BASE)
}

#[inline]
pub fn binary_release_base(value: Option<&str>) -> Result<String, String> {
    mirror_or(value, BINARY_RELEASE_BASE)
}

fn mirror_or(value: Option<&str>, default: &str) -> Result<String, String> {
    let Some(base) = value.filter(|value| !value.is_empty()) else {
        return Ok(default.to_owned());
    };
    if base_is_allowed(base) {
        Ok(base.to_owned())
    } else {
        Err(format!(
            "{RELEASE_BASE_URL} must use https:// with a host and no credentials (http:// only to 127.0.0.1, [::1] or localhost), got '{}'",
            redact(base)
        ))
    }
}

fn redact(base: &str) -> String {
    match base
        .split_once("://")
        .map(|(scheme, rest)| (scheme, rest.split_once('@')))
    {
        Some((scheme, Some((_, host)))) => format!("{scheme}://<redacted>@{host}"),
        _ => base.to_owned(),
    }
}

fn base_is_allowed(base: &str) -> bool {
    if let Some(rest) = base.strip_prefix("https://") {
        let authority = rest.split('/').next().unwrap_or("");
        return !authority.contains('@') && !authority.starts_with(':') && !authority.is_empty();
    }
    is_loopback_http(base)
}

#[must_use]
#[inline]
pub fn is_loopback_http(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("http://") else {
        return false;
    };
    let authority = rest.split('/').next().unwrap_or("");
    if authority.contains('@') {
        return false;
    }
    let host = authority.strip_prefix('[').map_or_else(
        || authority.split(':').next().unwrap_or(""),
        |v6| v6.split(']').next().unwrap_or(""),
    );
    matches!(host, "127.0.0.1" | "::1" | "localhost")
}

#[must_use]
#[inline]
pub fn is_release_override(call: &Call, version: &str, base: Option<&str>) -> bool {
    if call.name != "archive_override" || call.str("module_name") != Some(RULES_DX) {
        return false;
    }
    let Some([Value::Str(url)]) = call.arg("urls").and_then(Value::as_list) else {
        return false;
    };
    let asset = source_archive_name(version);
    release_base(base)
        .ok()
        .iter()
        .map(String::as_str)
        .chain([DEFAULT_RELEASE_BASE])
        .any(|base| url.value == release_url(base, version, &asset))
}

impl ReleaseSource {
    fn block(&self, eol: &str) -> Result<String, ModuleError> {
        for value in [&self.integrity, &self.strip_prefix, &self.url] {
            check_safe(value)?;
        }
        Ok([
            "archive_override(".to_owned(),
            format!("    module_name = \"{RULES_DX}\","),
            format!("    integrity = \"{}\",", self.integrity),
            format!("    strip_prefix = \"{}\",", self.strip_prefix),
            format!("    urls = [\"{}\"],", self.url),
            ")".to_owned(),
        ]
        .join(eol))
    }
}

impl ModuleFile {
    #[inline]
    pub fn append_release_override(&self, release: &ReleaseSource) -> Result<String, ModuleError> {
        let eol = line_ending(&self.source);
        let mut text = String::new();
        if !self.source.is_empty() && !self.source.ends_with('\n') {
            text.push_str(eol);
        }
        if !self.source.trim().is_empty() {
            text.push_str(eol);
        }
        text.push_str(&release.block(eol)?);
        text.push_str(eol);
        splice(&self.source, self.source.len(), &text)
    }

    #[inline]
    pub fn replace_release_override(
        &self,
        version: &str,
        base: Option<&str>,
        release: &ReleaseSource,
    ) -> Result<Option<String>, ModuleError> {
        let Some(call) = self
            .calls()
            .iter()
            .find(|call| is_release_override(call, version, base))
        else {
            return Ok(None);
        };
        let block = release.block(line_ending(&self.source))?;
        let tail = text_at(&self.source, call.span.end..)?;
        let head = text_at(&self.source, ..call.span.start)?;
        Ok(Some([head, block.as_str(), tail].concat()))
    }

    #[must_use]
    #[inline]
    pub fn is_only_release_override(&self, version: &str, base: Option<&str>) -> bool {
        let [call] = self.calls() else {
            return false;
        };
        is_release_override(call, version, base)
            && text_at(&self.source, ..call.span.start).is_ok_and(|head| head.trim().is_empty())
            && text_at(&self.source, line_end(&self.source, call.span.end)..)
                .is_ok_and(|tail| tail.trim().is_empty())
    }
}
