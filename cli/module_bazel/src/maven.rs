use crate::parse::extension_arg;
use crate::text::{check_safe, line_end, line_ending, splice, text_at};
use crate::types::{Call, MavenInstall, ModuleError, RepinPolicy, Str, Value};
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
    pub fn insert_maven_artifact(&self, coordinate: &str) -> Result<String, ModuleError> {
        self.insert_maven_artifact_in("maven", coordinate)
    }

    #[inline]
    pub fn insert_maven_artifact_in(
        &self,
        repository: &str,
        coordinate: &str,
    ) -> Result<String, ModuleError> {
        check_safe(coordinate)?;
        let call = self.maven_install_for(repository)?;
        let Some(items) = call.arg("artifacts").and_then(Value::as_list) else {
            return Err(ModuleError::ComputedArtifacts { line: call.line });
        };
        let mut last = None;
        for item in items {
            match item.as_str_literal() {
                Some(literal) => last = Some(literal),
                None => return Err(ModuleError::ComputedArtifacts { line: call.line }),
            }
        }
        let Some(last) = last else {
            return Err(ModuleError::NoInsertPoint {
                reason: format!("maven.install artifacts at line {} is empty", call.line),
            });
        };
        let source = &self.source;
        let line_start = text_at(source, ..last.span.start)?
            .rfind('\n')
            .map_or(0, |at| at + 1);
        let before = text_at(source, line_start..last.span.start)?;
        let quote = if text_at(source, last.span.clone())?.starts_with('\'') {
            '\''
        } else {
            '"'
        };
        let literal = format!("{quote}{coordinate}{quote}");
        let out = if before.trim().is_empty() {
            let rest = text_at(source, last.span.end..)?;
            let comma = rest.trim_start_matches([' ', '\t']).starts_with(',');
            let eol = line_ending(source);
            if comma {
                let at = line_end(source, last.span.end);
                let mut text = String::new();
                if at == source.len() {
                    text.push_str(eol);
                }
                text.push_str(before);
                text.push_str(&literal);
                text.push(',');
                text.push_str(eol);
                splice(source, at, &text)?
            } else {
                splice(source, last.span.end, &format!(",{eol}{before}{literal}"))?
            }
        } else {
            splice(source, last.span.end, &format!(", {literal}"))?
        };
        let reparsed = Self::parse(&out)?;
        let mut expected: Vec<String> = self
            .maven_artifacts()?
            .iter()
            .map(|text_value| text_value.value.clone())
            .collect();
        expected.push(coordinate.to_owned());
        let after: Vec<String> = reparsed
            .maven_artifacts()?
            .iter()
            .map(|text_value| text_value.value.clone())
            .collect();
        let mut sorted_expected = expected.clone();
        sorted_expected.sort();
        let mut sorted_after = after;
        sorted_after.sort();
        if sorted_after != sorted_expected {
            return Err(ModuleError::NoInsertPoint {
                reason: "insert did not round-trip".to_owned(),
            });
        }
        Ok(out)
    }

    #[inline]
    pub fn maven_artifacts(&self) -> Result<Vec<&Str>, ModuleError> {
        self.maven_artifacts_matching(None)
    }

    fn maven_artifacts_matching(&self, install: Option<&str>) -> Result<Vec<&Str>, ModuleError> {
        let proxies = self.maven_proxies();
        let mut artifacts = Vec::new();
        for call in &self.calls {
            let Some((proxy, "install")) = call.name.rsplit_once('.') else {
                continue;
            };
            if !proxies.contains(&proxy) {
                continue;
            }
            if let Some(wanted) = install
                && install_name(call)? != wanted
            {
                continue;
            }
            match call.arg("artifacts").map(Value::as_list) {
                None if !call.unpacked => {}
                Some(Some(items)) => {
                    for item in items {
                        match item.as_str_literal() {
                            Some(literal) => artifacts.push(literal),
                            None => {
                                return Err(ModuleError::ComputedArtifacts { line: call.line });
                            }
                        }
                    }
                }
                _ => return Err(ModuleError::ComputedArtifacts { line: call.line }),
            }
        }
        Ok(artifacts)
    }

    #[inline]
    pub fn maven_unlocked(&self) -> Result<BTreeMap<&str, usize>, ModuleError> {
        let installs = self.maven_installs()?;
        let proxies = self.maven_proxies();
        let mut hubs: BTreeMap<&str, usize> = self
            .calls
            .iter()
            .filter(|call| {
                call.name.rsplit_once('.').is_some_and(|(proxy, tag)| {
                    ["artifact", "from_toml"].contains(&tag) && proxies.contains(&proxy)
                })
            })
            .map(|call| (call.str("name").unwrap_or("maven"), call.line))
            .collect();
        for install in &installs {
            if !matches!(self.maven_artifacts_of(install.name), Ok(found) if found.is_empty()) {
                let _earlier = hubs.insert(install.name, install.line);
            }
        }
        for install in &installs {
            if install.lock_file.is_some() {
                let _locked = hubs.remove(install.name);
            }
        }
        Ok(hubs)
    }

    #[inline]
    pub fn maven_artifacts_of(&self, install: &str) -> Result<Vec<&Str>, ModuleError> {
        self.maven_artifacts_matching(Some(install))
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

    fn maven_install_for(&self, repository: &str) -> Result<&Call, ModuleError> {
        let proxies = self.maven_proxies();
        let mut installs: Vec<&Call> = Vec::new();
        for call in &self.calls {
            let is_install = call
                .name
                .rsplit_once('.')
                .is_some_and(|(proxy, tag)| tag == "install" && proxies.contains(&proxy));
            if !is_install {
                continue;
            }
            match call.arg("name").map(Value::as_str_literal) {
                None if call.unpacked => {
                    return Err(ModuleError::NoInsertPoint {
                        reason: format!("maven.install at line {} has a computed name", call.line),
                    });
                }
                None if repository == "maven" => installs.push(call),
                Some(Some(literal)) if literal.value == repository => {
                    installs.push(call);
                }
                None | Some(Some(_)) => {}
                Some(None) => {
                    return Err(ModuleError::NoInsertPoint {
                        reason: format!("maven.install at line {} has a computed name", call.line),
                    });
                }
            }
        }
        match installs.as_slice() {
            &[call] => Ok(call),
            &[] => Err(ModuleError::NoInsertPoint {
                reason: format!("no maven.install tag for the @{repository} repository"),
            }),
            many => Err(ModuleError::NoInsertPoint {
                reason: format!(
                    "{} maven.install tags feed the @{repository} repository",
                    many.len()
                ),
            }),
        }
    }

    #[inline]
    pub fn with_maven_installs_of(
        &self,
        original: &Self,
        repository: &str,
    ) -> Result<String, ModuleError> {
        let ours = self.maven_install_calls(repository)?;
        let theirs = original.maven_install_calls(repository)?;
        if ours.len() != theirs.len() {
            return Err(ModuleError::NoInsertPoint {
                reason: format!(
                    "{} maven.install tags feed the @{repository} repository, there were {}",
                    ours.len(),
                    theirs.len()
                ),
            });
        }
        let mut out = String::with_capacity(self.source.len());
        let mut copied = 0;
        for (our, their) in ours.into_iter().zip(theirs) {
            out.push_str(text_at(&self.source, copied..our.span.start)?);
            out.push_str(text_at(&original.source, their.span.clone())?);
            copied = our.span.end;
        }
        out.push_str(text_at(&self.source, copied..)?);
        Ok(out)
    }

    fn maven_install_calls(&self, repository: &str) -> Result<Vec<&Call>, ModuleError> {
        let proxies = self.maven_proxies();
        let mut installs = Vec::new();
        for call in &self.calls {
            if let Some((proxy, "install")) = call.name.rsplit_once('.')
                && proxies.contains(&proxy)
                && install_name(call)? == repository
            {
                installs.push(call);
            }
        }
        Ok(installs)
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
    pub fn maven_proxies(&self) -> Vec<&str> {
        let repo = self.repo_name(MAVEN_MODULE).unwrap_or(MAVEN_MODULE);
        let dx_repo = self.repo_name(RULES_DX).unwrap_or(RULES_DX);
        let extensions = [
            (format!("@{repo}//:extensions.bzl"), "maven"),
            (
                format!("@{dx_repo}//java:extensions.bzl"),
                DX_MAVEN_EXTENSION,
            ),
            ("//java:extensions.bzl".to_owned(), DX_MAVEN_EXTENSION),
        ];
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
