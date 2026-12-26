use yaml_serde::Value;

use crate::{Error, checked};

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NpmRegistry {
    pub scope: Option<String>,
    pub url: String,
}

impl NpmRegistry {
    fn new(scope: Option<&str>, url: &str) -> Self {
        Self {
            scope: scope.map(str::to_owned),
            url: url.to_owned(),
        }
    }
}

#[inline]
#[must_use]
pub fn npmrc(text: &str) -> Vec<NpmRegistry> {
    text.lines()
        .filter_map(|line| {
            let (key, value) = line.split_once('=')?;
            let url = value.trim().trim_matches(['"', '\'']);
            let scope = match key.trim() {
                "registry" => None,
                scoped => Some(
                    scoped
                        .strip_suffix(":registry")
                        .filter(|scope| scope.starts_with('@'))?,
                ),
            };
            Some(NpmRegistry::new(scope, url))
        })
        .collect()
}

#[inline]
pub fn pnpm_workspace(text: &str) -> Result<Vec<NpmRegistry>, Error> {
    let settings: Value = yaml_serde::from_str(checked(text)?).map_err(|error| Error {
        line: error.location().map(|location| location.line()),
        message: error.to_string(),
    })?;
    let unreadable = |key: &str| Error::new(format!("{key} is not a registry URL"));
    let mut found = Vec::new();
    if let Some(url) = settings.get("registry").filter(|value| !value.is_null()) {
        let url = url.as_str().ok_or_else(|| unreadable("registry"))?;
        found.push(NpmRegistry::new(None, url));
    }
    let Some(listed) = settings.get("registries").filter(|value| !value.is_null()) else {
        return Ok(found);
    };
    let entries = listed
        .as_mapping()
        .ok_or_else(|| Error::new("registries must be a mapping"))?;
    for (key, value) in entries {
        let name = key.as_str().unwrap_or_default();
        let url = value
            .as_str()
            .ok_or_else(|| unreadable(&format!("registries.{name}")))?;
        found.push(NpmRegistry::new(
            Some(name).filter(|scope| *scope != "default"),
            url,
        ));
    }
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;

    const OWN: &str = "https://npm.example.com/own/";
    const PUBLIC: &str = "https://registry.npmjs.org/";

    #[test]
    fn npmrc_registries_are_read_with_their_scope() {
        let text = format!(
            "; registry={OWN}\n# registry={OWN}\n registry = \"{PUBLIC}\"\r\n@own:registry={OWN}\n//npm.example.com/:always-auth=true\nsave-exact=true\nown:registry={OWN}\n"
        );
        let want = [
            NpmRegistry::new(None, PUBLIC),
            NpmRegistry::new(Some("@own"), OWN),
        ];
        assert_eq!(npmrc(&text), want);
    }

    #[test]
    fn pnpm_workspace_registries_are_read_with_their_scope() {
        let public = NpmRegistry::new(None, PUBLIC);
        let own = NpmRegistry::new(Some("@own"), OWN);
        for (text, want) in [
            (format!("registry: {PUBLIC}\n"), vec![public.clone()]),
            (
                format!("registries:\n  default: {PUBLIC}\n  '@own': {OWN}\n"),
                vec![public, own],
            ),
            ("packages: [web]\nregistries:\n".to_owned(), Vec::new()),
            (String::new(), Vec::new()),
        ] {
            assert_eq!(pnpm_workspace(&text), Ok(want), "{text}");
        }
        for (text, message) in [
            ("registry: [a]", "registry is not a registry URL"),
            ("registries: a", "registries must be a mapping"),
            (
                "registries: {default: 1}",
                "registries.default is not a registry URL",
            ),
        ] {
            let error = pnpm_workspace(text).expect_err(text);
            assert_eq!(error.to_string(), message, "{text}");
        }
    }
}
