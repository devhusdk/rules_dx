use dx_http::Client;
use dx_http::github::GitHub;
use serde_json::{Map, Value};

use crate::state::{Users, closed_issues, get_url, text};

pub(crate) const PYPI: &str = "https://pypi.org";

const PYPI_REPLY_LIMIT: u64 = 64 << 20;

#[derive(Debug, Eq, PartialEq)]
struct Upstream {
    marks: Vec<String>,
    package: String,
    user: String,
    version: String,
}

#[derive(Debug, Default, Eq, PartialEq)]
pub(crate) struct Claims {
    issues: Users,
    upstream: Vec<Upstream>,
}

impl Claims {
    fn add(&mut self, user: &str, evidence: &Value) -> Result<(), String> {
        if let Some(issue) = evidence.get("ours").and_then(Value::as_u64) {
            self.add_issue(issue, user);
        } else if let Some(upstream) = evidence.get("upstream") {
            let marks = upstream
                .get("platform")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect::<Vec<_>>();
            if marks.is_empty() {
                return Err(format!("{user}: the upstream evidence names no platform"));
            }
            self.upstream.push(Upstream {
                marks,
                package: text(upstream, "package", user)?.to_owned(),
                user: user.to_owned(),
                version: text(upstream, "version", user)?.to_owned(),
            });
        } else if evidence.get("vendor").is_none() {
            return Err(format!("{user}: {evidence} is no evidence"));
        }
        Ok(())
    }

    fn add_issue(&mut self, issue: u64, user: &str) {
        let _: bool = self
            .issues
            .entry(issue)
            .or_default()
            .insert(user.to_owned());
    }
}

struct Release {
    files: Vec<String>,
    version: String,
}

fn rows<'json>(
    value: &'json Value,
    key: &str,
) -> impl Iterator<Item = (&'json String, &'json Value)> {
    value
        .get(key)
        .and_then(Value::as_object)
        .into_iter()
        .flat_map(Map::iter)
}

pub(crate) fn claims(manifests: &[Value], platforms: &Value) -> Result<Claims, String> {
    let mut claims = Claims::default();
    for manifest in manifests {
        let name = text(manifest, "name", "lang.json")?;
        for (platform, evidence) in rows(manifest, "evidence") {
            claims.add(&format!("{name} on {platform}"), evidence)?;
        }
        for (row, limit) in rows(manifest, "limits") {
            if let Some(evidence) = limit.get("evidence") {
                claims.add(row, evidence)?;
            }
        }
    }
    for (platform, row) in rows(platforms, "platforms") {
        if let Some(issue) = row.get("issue").and_then(Value::as_u64) {
            claims.add_issue(issue, &format!("the platform {platform}"));
        }
    }
    Ok(claims)
}

fn numbers(version: &str) -> Vec<u64> {
    version
        .split(|letter: char| !letter.is_ascii_digit())
        .filter_map(|part| part.parse().ok())
        .collect()
}

fn file_names(files: &Value, key: &str, url: &str) -> Result<Vec<String>, String> {
    files
        .as_array()
        .ok_or_else(|| format!("{url}: a release has no list of files"))?
        .iter()
        .map(|file| {
            file.get(key)
                .and_then(Value::as_str)
                .map(str::to_owned)
                .ok_or_else(|| format!("{url}: a file has no {key}"))
        })
        .collect()
}

fn pypi_releases(client: &Client, base: &str, name: &str) -> Result<Vec<Release>, String> {
    let url = format!("{base}/pypi/{name}/json");
    let body = client
        .bytes(&url, &[], PYPI_REPLY_LIMIT)
        .map_err(|error| error.to_string())?;
    let reply: Value = serde_json::from_slice(&body).map_err(|error| format!("{url}: {error}"))?;
    rows(&reply, "releases")
        .map(|(version, files)| {
            Ok(Release {
                files: file_names(files, "filename", &url)?,
                version: version.clone(),
            })
        })
        .collect()
}

fn github_releases(github: &GitHub, repo: &str) -> Result<Vec<Release>, String> {
    let url = github.url_of(repo, "/releases?per_page=100");
    let reply = get_url(github, &url)?;
    reply
        .as_array()
        .ok_or_else(|| format!("{url}: GitHub gives no list of releases"))?
        .iter()
        .map(|release| {
            let tag = release
                .get("tag_name")
                .and_then(Value::as_str)
                .ok_or_else(|| format!("{url}: a release has no tag_name"))?;
            let assets = release.get("assets").unwrap_or(&Value::Null);
            Ok(Release {
                files: file_names(assets, "name", &url)?,
                version: tag.to_owned(),
            })
        })
        .collect()
}

fn lifted(claim: &Upstream, releases: &[Release]) -> Option<String> {
    let Upstream {
        marks,
        package,
        user,
        version,
    } = claim;
    let checked = numbers(version);
    if !releases
        .iter()
        .any(|release| numbers(&release.version) == checked)
    {
        return Some(format!(
            "{package} lists no release {version}, but it is the evidence for {user}"
        ));
    }
    releases
        .iter()
        .filter(|release| numbers(&release.version) >= checked)
        .find_map(|release| {
            let file = release.files.iter().find(|file| {
                let lower = file.to_ascii_lowercase();
                marks.iter().any(|mark| lower.contains(mark.as_str()))
            })?;
            Some(format!(
                "{package} {} ships {file}, so the limit of {user} may be over",
                release.version
            ))
        })
}

pub(crate) fn problems(
    github: &GitHub,
    client: &Client,
    pypi: &str,
    claims: Claims,
) -> Result<Vec<String>, String> {
    let mut problems = closed_issues(github, claims.issues)?;
    for claim in &claims.upstream {
        let releases = match claim.package.split_once('/') {
            Some(("pypi", name)) => pypi_releases(client, pypi, name),
            Some(("github", repo)) => github_releases(github, repo),
            _ => Err(format!("no registry is known for {}", claim.package)),
        };
        match releases {
            Ok(found) => problems.extend(lifted(claim, &found)),
            Err(error) => problems.push(format!("{}: {error}", claim.user)),
        }
    }
    Ok(problems)
}

#[cfg(test)]
#[path = "evidence_tests.rs"]
mod evidence_tests;
