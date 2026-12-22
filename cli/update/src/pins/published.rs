use super::gem_name;
use crate::discover::{Fetch, github, ruby};
use dx_error::DxError;
use percent_encoding::percent_decode_str;
use serde_json::Value;

const SIDECAR_HOSTS: [&str; 2] = ["https://archive.apache.org/", "https://dl.static-php.dev/"];

pub(super) fn sha256(
    url: &str,
    version: &str,
    fetch: &dyn Fetch,
) -> Result<Option<String>, DxError> {
    if SIDECAR_HOSTS.iter().any(|host| url.starts_with(host)) {
        let sidecar = fetch.get(&format!("{url}.sha256"))?;
        return Ok(sidecar.split_whitespace().next().map(str::to_owned));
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
                .map(str::to_owned))
        }
        ["https:", "", "rubygems.org", "downloads", file] => {
            let name = gem_name(file, version)?;
            let base = ruby::DEFAULT_BASE;
            let versions = json(fetch, &format!("{base}/api/v1/versions/{name}.json"))?;
            Ok(row(Some(&versions), |gem| {
                gem_file(name, gem).as_deref() == Some(file)
            })
            .and_then(|gem| gem["sha"].as_str())
            .map(str::to_owned))
        }
        ["https:", "", "builds.hex.pm", .., file] => {
            let dir = url.strip_suffix(file).unwrap_or(url);
            let build = file.trim_end_matches(".zip").trim_end_matches(".tar.gz");
            let listing = fetch.get(&format!("{dir}builds.txt"))?;
            Ok(listing
                .lines()
                .map(|line| line.split(' ').collect::<Vec<&str>>())
                .find(|fields| fields.first() == Some(&build))
                .and_then(|fields| fields.get(3).map(|&digest| digest.to_owned())))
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
