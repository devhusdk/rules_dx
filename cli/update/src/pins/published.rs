use super::{GITHUB_DIGEST, PUBLISHER_CHECKSUM, gem_name};
use crate::discover::{Fetch, github, ruby};
use dx_error::DxError;
use percent_encoding::percent_decode_str;
use serde_json::Value;

const SIDECAR_HOSTS: [&str; 2] = ["https://archive.apache.org/", "https://dl.static-php.dev/"];

pub(super) struct Published {
    pub(super) sha256: String,
    pub(super) source: &'static str,
}

pub(super) fn sha256(
    url: &str,
    version: &str,
    fetch: &dyn Fetch,
) -> Result<Option<Published>, DxError> {
    let from = |source: &'static str| {
        move |digest: &str| Published {
            sha256: digest.to_owned(),
            source,
        }
    };
    if SIDECAR_HOSTS.iter().any(|host| url.starts_with(host)) {
        let sidecar = fetch.get(&format!("{url}.sha256"))?;
        return Ok(sidecar
            .split_whitespace()
            .next()
            .map(from(PUBLISHER_CHECKSUM)));
    }
    let parts: Vec<&str> = url.split('/').collect();
    match *parts.as_slice() {
        [
            "https:",
            "",
            "github.com",
            owner,
            repo,
            "releases",
            "download",
            tag,
            file,
        ] => {
            let base = github::DEFAULT_BASE;
            let release = json(
                fetch,
                &format!("{base}/repos/{owner}/{repo}/releases/tags/{tag}"),
            )?;
            let name = percent_decode_str(file).decode_utf8_lossy();
            Ok(row(release.get("assets"), |asset| asset["name"] == *name)
                .and_then(|asset| asset["digest"].as_str()?.strip_prefix("sha256:"))
                .map(from(GITHUB_DIGEST)))
        }
        ["https:", "", "rubygems.org", "downloads", file] => {
            let name = gem_name(file, version)?;
            let base = ruby::DEFAULT_BASE;
            let versions = json(fetch, &format!("{base}/api/v1/versions/{name}.json"))?;
            Ok(row(Some(&versions), |gem| {
                gem_file(name, gem).as_deref() == Some(file)
            })
            .and_then(|gem| gem["sha"].as_str())
            .map(from(PUBLISHER_CHECKSUM)))
        }
        ["https:", "", "builds.hex.pm", .., file] => {
            let dir = url.strip_suffix(file).unwrap_or(url);
            let build = file.trim_end_matches(".zip").trim_end_matches(".tar.gz");
            let listing = fetch.get(&format!("{dir}builds.txt"))?;
            Ok(listing
                .lines()
                .map(|line| line.split(' ').collect::<Vec<&str>>())
                .find(|fields| fields.first() == Some(&build))
                .and_then(|fields| fields.get(3).copied())
                .map(from(PUBLISHER_CHECKSUM)))
        }
        _ => Ok(None),
    }
}

fn json(fetch: &dyn Fetch, url: &str) -> Result<Value, DxError> {
    serde_json::from_str(&fetch.get(url)?)
        .map_err(|error| DxError::failure(format!("{url}: {error}")))
}

fn row(rows: Option<&Value>, wanted: impl Fn(&Value) -> bool) -> Option<&Value> {
    rows?.as_array()?.iter().find(|&row| wanted(row))
}

fn gem_file(name: &str, gem: &Value) -> Option<String> {
    let number = gem["number"].as_str()?;
    Some(match gem["platform"].as_str() {
        None | Some("ruby") => format!("{name}-{number}.gem"),
        Some(platform) => format!("{name}-{number}-{platform}.gem"),
    })
}
