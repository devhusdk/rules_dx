use core::time::Duration;
use std::path::{Path, PathBuf};

use crate::StoreError;

const DEFAULT_TIMEOUT: Duration = Duration::from_secs(60);
const DEFAULT_HELPER_TIMEOUT: Duration = Duration::from_secs(10);
const DEFAULT_RETRIES: u32 = 5;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Protocol {
    Grpc { tls: bool },
    Http,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Endpoint {
    pub(crate) accept_cached: bool,
    pub(crate) headers: Vec<(String, String)>,
    pub(crate) helper: Option<PathBuf>,
    pub(crate) helper_timeout: Duration,
    pub(crate) host: String,
    pub(crate) instance_name: String,
    pub(crate) origin: String,
    pub(crate) protocol: Protocol,
    pub(crate) read_only: bool,
    pub(crate) retries: u32,
    pub(crate) timeout: Duration,
    pub(crate) tls_certificate: Option<PathBuf>,
    pub(crate) tls_client_certificate: Option<PathBuf>,
    pub(crate) tls_client_key: Option<PathBuf>,
    pub(crate) url: String,
}

pub(crate) fn flag_pairs(options: &[String]) -> Vec<(String, Option<String>)> {
    let unquote = |token: &str| token.trim_matches(['"', '\'']).to_owned();
    let mut pairs = Vec::new();
    let mut index = 0;
    while let Some(token) = options.get(index).map(|token| unquote(token)) {
        index = index.saturating_add(1);
        let Some(flag) = token.strip_prefix("--") else {
            continue;
        };
        if let Some((name, value)) = flag.split_once('=') {
            pairs.push((name.to_owned(), Some(value.to_owned())));
            continue;
        }
        let value = options
            .get(index)
            .map(|next| unquote(next))
            .filter(|next| !next.starts_with('-'));
        if value.is_some() {
            index = index.saturating_add(1);
        }
        pairs.push((flag.to_owned(), value));
    }
    pairs
}

fn last<'pairs>(pairs: &'pairs [(String, Option<String>)], name: &str) -> Option<&'pairs str> {
    pairs
        .iter()
        .rev()
        .find(|(flag, _)| flag == name)
        .map(|(_, value)| value.as_deref().unwrap_or(""))
}

fn every<'pairs>(
    pairs: &'pairs [(String, Option<String>)],
    names: &[&str],
) -> impl Iterator<Item = &'pairs str> {
    let names = names.to_vec();
    pairs
        .iter()
        .filter(move |(flag, _)| names.contains(&flag.as_str()))
        .filter_map(|(_, value)| value.as_deref())
}

pub(crate) fn boolean(pairs: &[(String, Option<String>)], name: &str, default: bool) -> bool {
    let negated = format!("no{name}");
    pairs
        .iter()
        .rev()
        .find_map(|(flag, value)| {
            if *flag == negated {
                return Some(false);
            }
            if flag != name {
                return None;
            }
            let lowered = value.as_deref().map(str::to_ascii_lowercase);
            Some(!matches!(
                lowered.as_deref(),
                Some("false" | "no" | "0" | "f" | "n")
            ))
        })
        .unwrap_or(default)
}

fn duration(text: Option<&str>, default: Duration) -> Duration {
    let Some(text) = text.map(str::trim).filter(|text| !text.is_empty()) else {
        return default;
    };
    let (number, unit) = text
        .find(|char: char| !char.is_ascii_digit())
        .map_or((text, ""), |at| text.split_at(at));
    let Ok(count) = number.parse::<u64>() else {
        return default;
    };
    match unit {
        "" | "s" => Duration::from_secs(count),
        "ms" => Duration::from_millis(count),
        "m" => Duration::from_secs(count.saturating_mul(60)),
        _ => default,
    }
}

fn workspace_path(text: &str, workspace: &Path) -> PathBuf {
    if let Some(rest) = text.strip_prefix("%workspace%") {
        return workspace.join(rest.trim_start_matches(['/', '\\']));
    }
    let path = Path::new(text);
    if path.is_absolute() || path.components().count() <= 1 {
        path.to_path_buf()
    } else {
        workspace.join(path)
    }
}

fn helper_rank(scope: Option<&str>, host: &str) -> Option<usize> {
    let Some(scope) = scope else {
        return Some(0);
    };
    if scope == host {
        return Some(usize::MAX);
    }
    let domain = scope.strip_prefix("*.")?;
    let matches = host == domain
        || host
            .strip_suffix(domain)
            .is_some_and(|head| head.ends_with('.'));
    matches.then_some(domain.len().saturating_add(1))
}

fn helper_for(helpers: &[&str], host: &str) -> Option<String> {
    let mut best: Option<(usize, &str)> = None;
    for value in helpers {
        let (scope, path) = match value.split_once('=') {
            Some((scope, path)) if !scope.is_empty() && !scope.contains(['/', '\\']) => {
                (Some(scope), path)
            }
            _ => (None, *value),
        };
        let Some(rank) = helper_rank(scope, host) else {
            continue;
        };
        if best.is_none_or(|(held, _)| rank >= held) {
            best = Some((rank, path));
        }
    }
    best.map(|(_, path)| path.to_owned())
        .filter(|path| !path.is_empty())
}

fn split_url(url: &str) -> Result<(Protocol, String, String), StoreError> {
    let config = |reason: &str| StoreError::Config {
        flag: "--remote_cache".to_owned(),
        reason: reason.to_owned(),
    };
    let (scheme, rest) = url.split_once("://").unwrap_or(("grpcs", url));
    let protocol = match scheme.to_ascii_lowercase().as_str() {
        "grpc" => Protocol::Grpc { tls: false },
        "grpcs" => Protocol::Grpc { tls: true },
        "http" | "https" => Protocol::Http,
        _ => {
            return Err(config(
                "dx reads baselines only over grpc, grpcs, http or https",
            ));
        }
    };
    let authority = rest.split('/').next().unwrap_or_default();
    if authority.contains('@') {
        return Err(config(
            "credentials in the URL are not supported; use --remote_header or --credential_helper",
        ));
    }
    let host = match authority.rsplit_once(':') {
        Some((host, port)) if !authority.ends_with(']') && port.parse::<u16>().is_ok() => host,
        _ => authority,
    }
    .trim_start_matches('[')
    .trim_end_matches(']');
    if host.is_empty() {
        return Err(config("the URL names no host"));
    }
    let origin = match protocol {
        Protocol::Grpc { tls } => {
            let transport = if tls { "https" } else { "http" };
            format!("{transport}://{authority}")
        }
        Protocol::Http => url.trim_end_matches('/').to_owned(),
    };
    Ok((protocol, host.to_owned(), origin))
}

impl Endpoint {
    pub(crate) fn from_options(
        options: &[String],
        workspace: &Path,
    ) -> Result<Option<Self>, StoreError> {
        let pairs = flag_pairs(options);
        let Some(url) = last(&pairs, "remote_cache")
            .filter(|url| !url.is_empty())
            .or_else(|| last(&pairs, "remote_executor"))
            .filter(|url| !url.is_empty())
        else {
            return Ok(None);
        };
        let (protocol, host, origin) = split_url(url)?;
        let mut headers = Vec::new();
        for header in every(&pairs, &["remote_header", "remote_cache_header"]) {
            let Some((name, value)) = header.split_once('=') else {
                return Err(StoreError::Config {
                    flag: "--remote_header".to_owned(),
                    reason: "expected NAME=VALUE".to_owned(),
                });
            };
            headers.push((name.trim().to_owned(), value.to_owned()));
        }
        let helpers: Vec<&str> = every(&pairs, &["credential_helper"]).collect();
        let path = |name: &str| {
            last(&pairs, name)
                .filter(|value| !value.is_empty())
                .map(|value| workspace_path(value, workspace))
        };
        Ok(Some(Self {
            accept_cached: boolean(&pairs, "remote_accept_cached", true),
            headers,
            helper: helper_for(&helpers, &host).map(|helper| workspace_path(&helper, workspace)),
            helper_timeout: duration(
                last(&pairs, "credential_helper_timeout"),
                DEFAULT_HELPER_TIMEOUT,
            ),
            host,
            instance_name: last(&pairs, "remote_instance_name")
                .unwrap_or_default()
                .to_owned(),
            origin,
            protocol,
            read_only: !boolean(&pairs, "remote_upload_local_results", true),
            retries: last(&pairs, "remote_retries")
                .and_then(|count| count.trim().parse().ok())
                .unwrap_or(DEFAULT_RETRIES),
            timeout: duration(last(&pairs, "remote_timeout"), DEFAULT_TIMEOUT),
            tls_certificate: path("tls_certificate"),
            tls_client_certificate: path("tls_client_certificate"),
            tls_client_key: path("tls_client_key"),
            url: url.to_owned(),
        }))
    }
}
