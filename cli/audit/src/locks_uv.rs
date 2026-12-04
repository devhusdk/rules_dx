use crate::locks;
use crate::vuln::LockedPackage;
use dx_ecosystems::pep503_name;
use dx_error::DxError;
use toml::de;

const PYPI_HOST: &str = "pypi.org";

pub(in crate) const UV_SET: &str = "uv";

#[derive(Clone, Copy, Eq, PartialEq)]
enum Source {
    Git,
    Member,
    Other,
    Pypi,
}

/// Parse uv lock.
#[inline]
pub fn parse_uv_lock(input: &str) -> Result<Vec<LockedPackage>, DxError> {
    let text = locks::strip_bom(input);
    let root: toml::Table = text
        .parse()
        .map_err(|error: de::Error| DxError::failure(format!("invalid lock: {error}")))?;
    if root
        .get("version")
        .and_then(toml::Value::as_integer)
        .is_none()
    {
        return Err(DxError::failure("invalid lock: missing version"));
    }
    let Some(packages) = root.get("package").and_then(toml::Value::as_array) else {
        return Err(DxError::failure("invalid lock: missing [[package]]"));
    };
    let members = workspace_members(&root);
    let mut out = Vec::new();
    for entry in packages {
        let Some(table) = entry.as_table() else {
            return Err(DxError::failure("invalid lock: [[package]] is not a table"));
        };
        let name = table
            .get("name")
            .and_then(toml::Value::as_str)
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .ok_or_else(|| DxError::failure("invalid lock: package without a name"))?
            .to_owned();
        let version = table
            .get("version")
            .and_then(toml::Value::as_str)
            .unwrap_or_default()
            .trim()
            .to_owned();
        let source = table
            .get("source")
            .and_then(toml::Value::as_table)
            .ok_or_else(|| {
                DxError::failure(format!("invalid lock: package {name} has no source"))
            })?;
        let kind = classify(source, &name, &members)?;
        let (is_git, is_private) = match kind {
            Source::Member => continue,
            Source::Pypi => (false, false),
            Source::Git => (true, false),
            Source::Other => (false, true),
        };
        out.push(LockedPackage {
            is_git,
            is_private,
            ..LockedPackage::new(UV_SET, name, version)
        });
    }
    out.sort_by(|left, right| (&left.name, &left.version).cmp(&(&right.name, &right.version)));
    out.dedup_by(|later, earlier| earlier.name == later.name && earlier.version == later.version);
    Ok(out)
}

fn workspace_members(root: &toml::Table) -> Vec<String> {
    root.get("manifest")
        .and_then(toml::Value::as_table)
        .and_then(|manifest| manifest.get("members"))
        .and_then(toml::Value::as_array)
        .map(|members| {
            members
                .iter()
                .filter_map(toml::Value::as_str)
                .map(pep503_name)
                .collect()
        })
        .unwrap_or_default()
}

fn classify(source: &toml::Table, name: &str, members: &[String]) -> Result<Source, DxError> {
    if let Some(registry) = source.get("registry") {
        let Some(url) = registry.as_str() else {
            return Err(DxError::failure(format!(
                "invalid lock: package {name} has a bad registry"
            )));
        };
        return Ok(if is_pypi(url) {
            Source::Pypi
        } else {
            Source::Other
        });
    }
    if source.contains_key("git") {
        return Ok(Source::Git);
    }
    for key in ["virtual", "editable"] {
        if let Some(path) = source.get(key).and_then(toml::Value::as_str) {
            let member = path == "." || members.contains(&pep503_name(name));
            return Ok(if member {
                Source::Member
            } else {
                Source::Other
            });
        }
    }
    for key in ["url", "path", "directory"] {
        if source.contains_key(key) {
            return Ok(Source::Other);
        }
    }
    Err(DxError::failure(format!(
        "invalid lock: package {name} has an unknown source"
    )))
}

fn is_pypi(url: &str) -> bool {
    url::Url::parse(url).is_ok_and(|parsed| {
        parsed.scheme() == "https"
            && parsed.host_str() == Some(PYPI_HOST)
            && parsed.path().trim_end_matches('/') == "/simple"
    })
}
