use crate::parse::extension_arg;
use crate::types::{Call, ExtensionUse, MavenInstall, ModuleError, RepinPolicy, Value};
use crate::{DX_MAVEN_EXTENSION, MAVEN_MODULE, ModuleFile, RULES_DX};
use alloc::collections::BTreeMap;

fn install_name(call: &Call) -> Result<&str, ModuleError> {
    let computed = ModuleError::ComputedMavenHub { line: call.line };
    if call.unpacked {
        return Err(computed);
    }
    match call.arg("name").map(Value::as_str_literal) {
        None => Ok("maven"),
        Some(Some(literal)) => Ok(&literal.value),
        Some(None) => Err(computed),
    }
}

impl ModuleFile {
    #[inline]
    pub fn maven_incomplete(&self) -> Result<Vec<(&str, usize, &'static str)>, ModuleError> {
        let installs = self.maven_installs()?;
        let proxies = self.maven_proxies();
        let catalogs = self.maven_from_tomls();
        let locked = |name: &str| {
            installs
                .iter()
                .any(|install| install.name == name && install.lock_file.is_some())
        };
        let mut hubs: BTreeMap<&str, (usize, &'static str)> = BTreeMap::new();
        for call in &self.calls {
            let Some((proxy, tag)) = call.name.rsplit_once('.') else {
                continue;
            };
            let names_packages = match tag {
                "artifact" | "from_toml" => true,
                "install" => call.arg("artifacts").is_some(),
                _ => false,
            };
            let name = call.str("name").unwrap_or("maven");
            if names_packages && proxies.contains(&proxy) && !locked(name) {
                let _earlier = hubs.insert(name, (call.line, "lock_file"));
            }
        }
        for install in &installs {
            let has_catalog = catalogs.iter().any(|&(hub, _)| hub == install.name);
            if install.lock_file.is_some() && !has_catalog {
                let _earlier = hubs.insert(install.name, (install.line, "from_toml"));
            }
        }
        Ok(hubs
            .into_iter()
            .map(|(name, (line, missing))| (name, line, missing))
            .collect())
    }

    #[inline]
    pub fn maven_repositories(&self, hub: &str) -> Result<Vec<&str>, ModuleError> {
        let proxies = self.maven_proxies();
        let mut repositories = Vec::new();
        for call in &self.calls {
            let Some((proxy, "install")) = call.name.rsplit_once('.') else {
                continue;
            };
            if !proxies.contains(&proxy) || install_name(call)? != hub {
                continue;
            }
            let Some(value) = call.arg("repositories") else {
                continue;
            };
            let computed = ModuleError::ComputedMavenRepositories { line: call.line };
            for item in value.as_list().ok_or_else(|| computed.clone())? {
                let literal = item.as_str_literal().ok_or_else(|| computed.clone())?;
                repositories.push(literal.value.as_str());
            }
        }
        Ok(repositories)
    }

    #[must_use]
    #[inline]
    pub fn maven_from_tomls(&self) -> Vec<(&str, &str)> {
        let proxies = self.maven_proxies();
        self.calls
            .iter()
            .filter(|call| {
                call.name
                    .rsplit_once('.')
                    .is_some_and(|(proxy, tag)| tag == "from_toml" && proxies.contains(&proxy))
            })
            .filter_map(|call| {
                Some((
                    call.str("name").unwrap_or("maven"),
                    call.str("libs_versions_toml")?,
                ))
            })
            .collect()
    }

    #[inline]
    pub fn maven_installs(&self) -> Result<Vec<MavenInstall<'_>>, ModuleError> {
        let proxies = self.maven_proxies();
        let mut installs = Vec::new();
        for call in &self.calls {
            let Some((proxy, "install")) = call.name.rsplit_once('.') else {
                continue;
            };
            if !proxies.contains(&proxy) {
                continue;
            }
            let name = install_name(call)?;
            let lock_file = match call.arg("lock_file").map(Value::as_str_literal) {
                None => None,
                Some(Some(literal)) => Some(literal.value.as_str()),
                Some(None) => return Err(ModuleError::ComputedMavenHub { line: call.line }),
            };
            let fail_if_repin_required =
                match call.arg("fail_if_repin_required").map(Value::as_ident) {
                    None => RepinPolicy::Unset,
                    Some(Some("True")) => RepinPolicy::True,
                    Some(Some("False")) => RepinPolicy::False,
                    Some(_) => RepinPolicy::Computed,
                };
            installs.push(MavenInstall {
                fail_if_repin_required,
                line: call.line,
                lock_file,
                name,
            });
        }
        Ok(installs)
    }

    #[must_use]
    #[inline]
    pub fn maven_extension(&self) -> Option<ExtensionUse<'_>> {
        let proxies = self.maven_proxies();
        self.calls_named("use_extension").find_map(|call| {
            let binding = call.binding.as_deref()?;
            let name = extension_arg(call, 1, "extension_name")?;
            (name == "maven" && proxies.contains(&binding)).then_some(ExtensionUse {
                binding,
                bzl: extension_arg(call, 0, "extension_bzl_file")?,
                isolate: self.is_isolated(binding, call.line),
                name,
            })
        })
    }

    #[must_use]
    #[inline]
    pub fn maven_overrides(&self) -> Vec<(&str, &str)> {
        let proxies = self.maven_proxies();
        self.calls
            .iter()
            .filter(|call| {
                call.name
                    .rsplit_once('.')
                    .is_some_and(|(proxy, tag)| tag == "override" && proxies.contains(&proxy))
            })
            .filter_map(|call| {
                Some((
                    call.str("name").unwrap_or("maven"),
                    call.str("coordinates")?,
                ))
            })
            .collect()
    }

    #[must_use]
    #[inline]
    pub fn maven_proxies(&self) -> Vec<&str> {
        let repo = self.repo_name(MAVEN_MODULE).unwrap_or(MAVEN_MODULE);
        let dx_repo = self.repo_name(RULES_DX).unwrap_or(RULES_DX);
        let own = [
            ("java", "maven"),
            ("java/private/quality", DX_MAVEN_EXTENSION),
        ];
        let extensions: Vec<(String, &str)> = own
            .into_iter()
            .flat_map(|(lang, name)| {
                [format!("@{dx_repo}//"), "//".to_owned()]
                    .map(|root| (format!("{root}{lang}:extensions.bzl"), name))
            })
            .chain([(format!("@{repo}//:extensions.bzl"), "maven")])
            .collect();
        self.calls_named("use_extension")
            .filter(|call| {
                let file = extension_arg(call, 0, "extension_bzl_file");
                let name = extension_arg(call, 1, "extension_name");
                extensions
                    .iter()
                    .any(|known| file == Some(known.0.as_str()) && name == Some(known.1))
            })
            .filter_map(|call| call.binding.as_deref())
            .collect()
    }
}
