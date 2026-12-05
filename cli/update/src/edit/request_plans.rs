use super::{EditError, UpdateSet, WORKFLOW_DIR, WidenVersion};
use crate::discover::cabal;
use crate::edit::gha;
use crate::edit::gha::UsesKind;
use crate::pins;
use core::iter;
use core::ops::Range;
use dx_adopt::lock_hubs::manifest_of;
use dx_error::DxError;
use dx_gomod::GoEditError;
use dx_module_bazel::ModuleError;
use dx_module_bazel::ModuleFile;
use dx_module_bazel::Value;
use dx_module_bazel::identity;
use dx_semver::Version;
use toml_edit::Item;

pub(crate) const NPM_SECTIONS: [&str; 4] = [
    "dependencies",
    "devDependencies",
    "peerDependencies",
    "optionalDependencies",
];

const PAKET_OPERATORS: [&str; 7] = [">=", "<=", "==", "~>", "@>", ">", "<"];

const BAZEL_CHARSET: &str = "bazel modules use [A-Za-z0-9_.-] only (or .bazelversion)";

const GITHUB_ACTIONS_CHARSET: &str = "github-actions owner/repo use [A-Za-z0-9_.-] only";

pub(crate) struct JsonScan<'a> {
    pub(crate) at: usize,
    pub(crate) text: &'a str,
}

impl JsonScan<'_> {
    fn bad() -> EditError {
        EditError::unsupported_manifest("npm", "manifest is not valid JSON".to_owned())
    }

    pub(crate) fn members(&mut self) -> Result<Vec<(String, usize)>, EditError> {
        self.skip_ws();
        if !self.rest()?.starts_with('{') {
            return Err(Self::bad());
        }
        self.at = self.at.saturating_add(1);
        let mut out = Vec::new();
        loop {
            self.skip_ws();
            if self.rest()?.starts_with('}') {
                return Ok(out);
            }
            if self.rest()?.starts_with(',') {
                self.at = self.at.saturating_add(1);
                continue;
            }
            let start = self.at;
            let end = self.string_end()?;
            let key: String =
                serde_json::from_str(self.text.get(start..end).ok_or_else(Self::bad)?)
                    .ok()
                    .ok_or_else(Self::bad)?;
            self.skip_ws();
            if !self.rest()?.starts_with(':') {
                return Err(Self::bad());
            }
            self.at = self.at.saturating_add(1);
            self.skip_ws();
            let value_at = self.at;
            self.skip_value()?;
            out.push((key, value_at));
        }
    }
    fn rest(&self) -> Result<&str, EditError> {
        self.text.get(self.at..).ok_or_else(Self::bad)
    }

    pub(crate) fn skip_value(&mut self) -> Result<(), EditError> {
        self.skip_ws();
        match self.rest()?.chars().next() {
            Some('"') => self.string_end().map(|_| ()),
            Some(open @ ('{' | '[')) => {
                let close = if open == '{' { '}' } else { ']' };
                self.at = self.at.saturating_add(1);
                loop {
                    self.skip_ws();
                    if self.rest()?.starts_with(close) {
                        self.at = self.at.saturating_add(1);
                        return Ok(());
                    }
                    if self.rest()?.starts_with(',') {
                        self.at = self.at.saturating_add(1);
                        continue;
                    }
                    if open == '{' {
                        self.skip_value()?;
                        self.skip_ws();
                        if !self.rest()?.starts_with(':') {
                            return Err(Self::bad());
                        }
                        self.at = self.at.saturating_add(1);
                    }
                    self.skip_value()?;
                }
            }
            Some(_) => {
                let rest = self.rest()?;
                let len = rest
                    .find([',', '}', ']', ' ', '\t', '\n', '\r'])
                    .unwrap_or(rest.len());
                if len == 0 {
                    return Err(Self::bad());
                }
                self.at = self.at.saturating_add(len);
                Ok(())
            }
            None => Err(Self::bad()),
        }
    }

    pub(crate) fn skip_ws(&mut self) {
        while self
            .text
            .get(self.at..)
            .is_some_and(|rest| rest.starts_with([' ', '\t', '\n', '\r']))
        {
            self.at = self.at.saturating_add(1);
        }
    }

    pub(crate) fn string_end(&mut self) -> Result<usize, EditError> {
        let bytes = self.text.as_bytes();
        let mut index = self.at.saturating_add(1);
        while index < bytes.len() {
            match bytes.get(index) {
                Some(&b'\\') => index += 2,
                Some(&b'"') => {
                    self.at = index.saturating_add(1);
                    return Ok(self.at);
                }
                _ => index += 1,
            }
        }
        Err(Self::bad())
    }
}

struct Literal<'a> {
    end: usize,
    start: usize,
    text: &'a str,
}

struct PaketDeclaration<'a> {
    id: &'a str,
    requirement: Range<usize>,
}

pub(super) fn plan_bazelversion(
    content: &str,
    version: &WidenVersion,
) -> Result<String, EditError> {
    let new = match *version {
        WidenVersion::Semver(ref semver) => semver.to_string(),
        WidenVersion::GitTag(_)
        | WidenVersion::GitCommit(_)
        | WidenVersion::Gem(_)
        | WidenVersion::Cpan(_)
        | WidenVersion::Opam(_)
        | WidenVersion::Release(_)
        | WidenVersion::Digest(_) => {
            return Err(EditError::UnsupportedManifest {
                manifest: ".bazelversion".to_owned(),
                reason: "expected exact semver".to_owned(),
            });
        }
    };
    let trimmed = content.trim();
    if trimmed.is_empty() || trimmed.contains('\n') {
        return Err(EditError::UnsupportedManifest {
            manifest: ".bazelversion".to_owned(),
            reason: "expected one single-line version".to_owned(),
        });
    }
    let newline = content.ends_with('\n');
    if newline {
        Ok(format!("{new}\n"))
    } else {
        Ok(new)
    }
}

pub(super) fn plan_module_bazel(
    content: &str,
    package: &str,
    version: &WidenVersion,
) -> Result<String, EditError> {
    let new = match *version {
        WidenVersion::Semver(ref semver) => semver.to_string(),
        WidenVersion::GitTag(_)
        | WidenVersion::GitCommit(_)
        | WidenVersion::Gem(_)
        | WidenVersion::Cpan(_)
        | WidenVersion::Opam(_)
        | WidenVersion::Release(_)
        | WidenVersion::Digest(_) => {
            return Err(EditError::UnsupportedManifest {
                manifest: "MODULE.bazel".to_owned(),
                reason: "expected exact semver".to_owned(),
            });
        }
    };
    let module = ModuleFile::parse(content).map_err(module_error(package))?;
    let with_override = match module.set_override_version(package, &new) {
        Ok(edited) => ModuleFile::parse(&edited).map_err(module_error(package))?,
        Err(ModuleError::OverrideNotFound { .. } | ModuleError::OverrideMissingVersion { .. }) => {
            module
        }
        Err(other) => return Err(module_error(package)(other)),
    };
    with_override
        .set_bazel_dep_version(package, &new)
        .map_err(module_error(package))
}

pub(super) fn plan_oci_pull(
    content: &str,
    package: &str,
    version: &WidenVersion,
) -> Result<String, EditError> {
    let WidenVersion::Digest(ref digest) = *version else {
        return Err(EditError::UnsupportedManifest {
            manifest: "MODULE.bazel".to_owned(),
            reason: "expected a sha256 digest".to_owned(),
        });
    };
    let module = ModuleFile::parse(content).map_err(module_error(package))?;
    let pulls: Vec<_> = module
        .calls_named("oci.pull")
        .filter(|call| call.str("name") == Some(package))
        .collect();
    let call = match *pulls.as_slice() {
        [] => {
            return Err(EditError::NotFound {
                manifest: "MODULE.bazel".to_owned(),
                package: package.to_owned(),
            });
        }
        [ref call] => call,
        ref many => {
            return Err(EditError::Ambiguous {
                manifest: "MODULE.bazel".to_owned(),
                package: package.to_owned(),
                count: many.len(),
            });
        }
    };
    let Some(literal) = call.arg("digest").and_then(|arg| match *arg {
        Value::Str(ref literal) => Some(literal),
        _ => None,
    }) else {
        return Err(EditError::UnsupportedManifest {
            manifest: "MODULE.bazel".to_owned(),
            reason: format!("oci.pull {package} has no literal digest"),
        });
    };
    module
        .replace(literal, digest)
        .map_err(module_error(package))
}

fn module_error(package: &str) -> impl Fn(ModuleError) -> EditError + '_ {
    move |error| match error {
        ModuleError::NotFound { .. } => EditError::NotFound {
            manifest: "MODULE.bazel".to_owned(),
            package: package.to_owned(),
        },
        ModuleError::Ambiguous { count, .. } => EditError::Ambiguous {
            manifest: "MODULE.bazel".to_owned(),
            package: package.to_owned(),
            count,
        },
        other @ (ModuleError::Syntax { .. }
        | ModuleError::StarlarkSyntax { .. }
        | ModuleError::ComputedName { .. }
        | ModuleError::MissingVersion { .. }
        | ModuleError::ComputedVersion { .. }
        | ModuleError::ComputedArtifacts { .. }
        | ModuleError::ComputedCargoHub { .. }
        | ModuleError::ComputedMavenHub { .. }
        | ModuleError::ComputedHub { .. }
        | ModuleError::UnsafeString { .. }
        | ModuleError::AlreadyDeclared { .. }
        | ModuleError::NoInsertPoint { .. }
        | ModuleError::OverrideNotFound { .. }
        | ModuleError::OverrideAmbiguous { .. }
        | ModuleError::OverrideComputedName { .. }
        | ModuleError::OverrideMissingVersion { .. }
        | ModuleError::OverrideComputedVersion { .. }
        | ModuleError::ItemNotListed { .. }) => EditError::UnsupportedManifest {
            manifest: "MODULE.bazel".to_owned(),
            reason: other.to_string(),
        },
    }
}

pub(super) fn plan_package_json(
    content: &str,
    package: &str,
    version: &WidenVersion,
) -> Result<String, EditError> {
    let new = match *version {
        WidenVersion::Semver(ref semver) => semver.to_string(),
        WidenVersion::GitTag(_)
        | WidenVersion::GitCommit(_)
        | WidenVersion::Gem(_)
        | WidenVersion::Cpan(_)
        | WidenVersion::Opam(_)
        | WidenVersion::Release(_)
        | WidenVersion::Digest(_) => {
            return Err(EditError::unsupported_manifest(
                "npm",
                "expected exact semver".to_owned(),
            ));
        }
    };
    let unsupported = |reason: String| EditError::unsupported_manifest("npm", reason);
    let root: serde_json::Value = serde_json::from_str(content)
        .map_err(|error| unsupported(format!("manifest is not valid JSON: {error}")))?;
    if !root.is_object() {
        return Err(unsupported("manifest root is not an object".to_owned()));
    }
    let mut scan = JsonScan {
        text: content,
        at: 0,
    };
    scan.skip_ws();
    let mut sections = Vec::new();
    let mut section_names = Vec::new();
    for (key, value_at) in scan.members()? {
        if NPM_SECTIONS.contains(&key.as_str()) {
            if section_names.contains(&key) {
                return Err(unsupported(format!("duplicate {key:?} section")));
            }
            section_names.push(key);
            sections.push(value_at);
        }
    }
    let mut spans = Vec::new();
    for value_at in sections {
        scan.at = value_at;
        if !scan.rest()?.starts_with('{') {
            return Err(unsupported(
                "dependency section is not an object".to_owned(),
            ));
        }
        for (key, at) in scan.members()? {
            if key == package {
                spans.push(at);
            }
        }
    }
    match (spans.len(), spans.first().copied()) {
        (0, _) => Err(EditError::NotFound {
            manifest: manifest_of("npm")?.to_owned(),
            package: package.to_owned(),
        }),
        (1, Some(span_at)) => {
            scan.at = span_at;
            if !scan.rest()?.starts_with('"') {
                return Err(unsupported(format!(
                    "{package:?} requirement is not a string"
                )));
            }
            let end = scan.string_end()?;
            let before = content.get(..span_at).ok_or_else(JsonScan::bad)?;
            let after = content.get(end..).ok_or_else(JsonScan::bad)?;
            Ok(format!("{before}\"{new}\"{after}"))
        }
        (count, _) => Err(EditError::Ambiguous {
            manifest: manifest_of("npm")?.to_owned(),
            package: package.to_owned(),
            count,
        }),
    }
}

pub(super) fn plan_go_mod(
    manifest: &str,
    content: &str,
    package: &str,
    version: &WidenVersion,
) -> Result<String, EditError> {
    let new = match *version {
        WidenVersion::Semver(ref semver) => format!("v{semver}"),
        WidenVersion::GitTag(_)
        | WidenVersion::GitCommit(_)
        | WidenVersion::Gem(_)
        | WidenVersion::Cpan(_)
        | WidenVersion::Opam(_)
        | WidenVersion::Release(_)
        | WidenVersion::Digest(_) => {
            return Err(EditError::UnsupportedManifest {
                manifest: manifest.to_owned(),
                reason: "expected exact semver".to_owned(),
            });
        }
    };
    let manifest_owned = manifest.to_owned();
    dx_gomod::set_require_version(content, package, &new).map_err(|error| match error {
        GoEditError::NotFound => EditError::NotFound {
            manifest: manifest_owned,
            package: package.to_owned(),
        },
        GoEditError::Ambiguous(count) => EditError::Ambiguous {
            manifest: manifest_owned,
            package: package.to_owned(),
            count,
        },
        GoEditError::Invalid(reason) => EditError::UnsupportedManifest {
            manifest: manifest_owned,
            reason,
        },
    })
}

pub(super) fn plan_gemfile(
    manifest: &str,
    content: &str,
    package: &str,
    version: &WidenVersion,
) -> Result<String, EditError> {
    let WidenVersion::Gem(ref new) = *version else {
        return Err(EditError::UnsupportedManifest {
            manifest: manifest.to_owned(),
            reason: "expected a gem version".to_owned(),
        });
    };
    let unsupported = |reason: &str| EditError::UnsupportedManifest {
        manifest: manifest.to_owned(),
        reason: reason.to_owned(),
    };
    let lines: Vec<&str> = content.split_inclusive('\n').collect();
    let hits: Vec<usize> = lines
        .iter()
        .enumerate()
        .filter(|entry| {
            literals(entry.1, "gem ")
                .first()
                .is_some_and(|left| left.text == package)
        })
        .map(|(idx, _)| idx)
        .collect();
    let index = match *hits.as_slice() {
        [] => {
            return Err(EditError::NotFound {
                manifest: manifest.to_owned(),
                package: package.to_owned(),
            });
        }
        [ref index] => *index,
        ref many => {
            return Err(EditError::Ambiguous {
                manifest: manifest.to_owned(),
                package: package.to_owned(),
                count: many.len(),
            });
        }
    };
    let Some(&line) = lines.get(index) else {
        return Err(unsupported("the gem line is missing"));
    };
    let requirements: Vec<Literal<'_>> = literals(line, "gem ")
        .into_iter()
        .skip(1)
        .take_while(|left| {
            left.text.starts_with(['>', '<', '=', '~'])
                || left.text.starts_with(|ch: char| ch.is_ascii_digit())
        })
        .collect();
    let [ref requirement] = *requirements.as_slice() else {
        return Err(unsupported(
            "the gem line needs exactly one literal version requirement",
        ));
    };
    let number = requirement
        .text
        .trim_start_matches(['>', '<', '=', '~', ' ']);
    let operator = requirement
        .text
        .strip_suffix(number)
        .ok_or_else(|| unsupported("the requirement has no version"))?;
    let mut edited = lines.concat();
    let offset: usize = lines.iter().take(index).map(|left| left.len()).sum();
    edited.replace_range(
        offset.saturating_add(requirement.start)..offset.saturating_add(requirement.end),
        &format!("{operator}{new}"),
    );
    Ok(edited)
}

pub(super) fn plan_composer_json(
    manifest: &str,
    content: &str,
    package: &str,
    version: &WidenVersion,
) -> Result<String, EditError> {
    let WidenVersion::Gem(ref new) = *version else {
        return Err(EditError::UnsupportedManifest {
            manifest: manifest.to_owned(),
            reason: "expected a composer version".to_owned(),
        });
    };
    let unsupported = |reason: &str| EditError::UnsupportedManifest {
        manifest: manifest.to_owned(),
        reason: reason.to_owned(),
    };
    let json: serde_json::Value =
        serde_json::from_str(content).map_err(|error| unsupported(&error.to_string()))?;
    let sections: Vec<&str> = ["require", "require-dev"]
        .into_iter()
        .filter(|section| {
            json.get(*section)
                .and_then(|text| text.get(package))
                .is_some()
        })
        .collect();
    let section = match *sections.as_slice() {
        [] => {
            return Err(EditError::NotFound {
                manifest: manifest.to_owned(),
                package: package.to_owned(),
            });
        }
        [section] => section,
        ref many => {
            return Err(EditError::Ambiguous {
                manifest: manifest.to_owned(),
                package: package.to_owned(),
                count: many.len(),
            });
        }
    };
    let constraint = json
        .get(section)
        .and_then(|text| text.get(package))
        .and_then(|value| value.as_str())
        .ok_or_else(|| unsupported("the constraint is not a string"))?;
    let number = constraint.trim_start_matches(['^', '~', '>', '<', '=', ' ']);
    let literal = number.strip_prefix('v').unwrap_or(number);
    let single = !literal.is_empty()
        && literal
            .split('.')
            .all(|part| !part.is_empty() && part.chars().all(|ch| ch.is_ascii_digit()));
    if !single {
        return Err(unsupported(
            "the constraint needs exactly one literal version",
        ));
    }
    let operator = constraint
        .strip_suffix(number)
        .ok_or_else(|| unsupported("the constraint has no version"))?;
    let key_start = content
        .find(&format!("\"{section}\""))
        .and_then(|at| {
            let rest = content.get(at..)?;
            let open = at.saturating_add(rest.find('{')?);
            Some(open)
        })
        .ok_or_else(|| unsupported("cannot find the section"))?;
    let section_end = content
        .get(key_start..)
        .ok_or_else(|| unsupported("cannot find the section"))?
        .find('}')
        .map_or(content.len(), |end| key_start.saturating_add(end));
    let key = format!("\"{package}\"");
    let found = content
        .get(key_start..section_end)
        .ok_or_else(|| unsupported("cannot find the section"))?
        .find(&key)
        .ok_or_else(|| unsupported("cannot find the package in its section"))?;
    let after_key = key_start.saturating_add(found).saturating_add(key.len());
    let value_start = after_key
        + content
            .get(after_key..section_end)
            .and_then(|value| value.find('"'))
            .ok_or_else(|| unsupported("cannot find the constraint"))?
        + 1;
    let value_end = value_start.saturating_add(constraint.len());
    if content.get(value_start..value_end) != Some(constraint) {
        return Err(unsupported("the constraint has escapes"));
    }
    let mut edited = content.to_owned();
    edited.replace_range(value_start..value_end, &format!("{operator}{new}"));
    Ok(edited)
}

fn literals<'a>(line: &'a str, keyword: &str) -> Vec<Literal<'a>> {
    let Some(rest) = line.trim_start().strip_prefix(keyword) else {
        return Vec::new();
    };
    let mut found = Vec::new();
    let mut cursor = line.len().saturating_sub(rest.len());
    loop {
        let Some(tail) = line.get(cursor..) else {
            return found;
        };
        let after = tail.trim_start_matches([' ', ',', '=', '>']);
        let start = line.len().saturating_sub(after.len());
        let Some(quote) = after
            .chars()
            .next()
            .filter(|cand| matches!(cand, '"' | '\''))
        else {
            return found;
        };
        let Some(close) = after.get(1..).and_then(|inner| inner.find(quote)) else {
            return found;
        };
        let Some(text) = after.get(1..close.saturating_add(1)) else {
            return found;
        };
        found.push(Literal {
            text,
            start: start.saturating_add(1),
            end: start.saturating_add(1).saturating_add(close),
        });
        cursor = start.saturating_add(close).saturating_add(2);
    }
}

pub(super) fn plan_cpanfile(
    manifest: &str,
    content: &str,
    package: &str,
    version: &WidenVersion,
) -> Result<String, EditError> {
    let WidenVersion::Cpan(ref new) = *version else {
        return Err(EditError::UnsupportedManifest {
            manifest: manifest.to_owned(),
            reason: "expected a cpan version".to_owned(),
        });
    };
    let lines: Vec<&str> = content.split_inclusive('\n').collect();
    let hits: Vec<usize> = lines
        .iter()
        .enumerate()
        .filter(|entry| {
            literals(entry.1, "requires ")
                .first()
                .is_some_and(|left| left.text == package)
        })
        .map(|(idx, _)| idx)
        .collect();
    let index = match *hits.as_slice() {
        [] => {
            return Err(EditError::NotFound {
                manifest: manifest.to_owned(),
                package: package.to_owned(),
            });
        }
        [ref index] => *index,
        ref many => {
            return Err(EditError::Ambiguous {
                manifest: manifest.to_owned(),
                package: package.to_owned(),
                count: many.len(),
            });
        }
    };
    let found = lines
        .get(index)
        .map(|line| literals(line, "requires "))
        .unwrap_or_default();
    let requirement = match *found.as_slice() {
        [_, ref requirement] if requirement.text.contains(|ch: char| ch.is_ascii_digit()) => {
            requirement
        }
        _ => {
            return Err(EditError::UnsupportedManifest {
                manifest: manifest.to_owned(),
                reason: "the requires line needs exactly one literal version requirement"
                    .to_owned(),
            });
        }
    };
    let number = requirement
        .text
        .trim_start_matches(['>', '<', '=', '!', ' ']);
    let operator =
        requirement
            .text
            .strip_suffix(number)
            .ok_or_else(|| EditError::UnsupportedManifest {
                manifest: manifest.to_owned(),
                reason: "the requirement has no version".to_owned(),
            })?;
    let mut edited = lines.concat();
    let offset: usize = lines.iter().take(index).map(|left| left.len()).sum();
    edited.replace_range(
        offset.saturating_add(requirement.start)..offset.saturating_add(requirement.end),
        &format!("{operator}{new}"),
    );
    Ok(edited)
}

pub(super) fn plan_cabal(
    manifest: &str,
    content: &str,
    package: &str,
    version: &WidenVersion,
) -> Result<String, EditError> {
    let WidenVersion::Gem(ref new) = *version else {
        return Err(EditError::UnsupportedManifest {
            manifest: manifest.to_owned(),
            reason: "expected a cabal version".to_owned(),
        });
    };
    let unsupported = |reason: &str| EditError::UnsupportedManifest {
        manifest: manifest.to_owned(),
        reason: reason.to_owned(),
    };
    let hits: Vec<_> = cabal::build_depends(content)
        .into_iter()
        .filter(|depend| depend.name == package)
        .collect();
    let depend = match *hits.as_slice() {
        [] => {
            return Err(EditError::NotFound {
                manifest: manifest.to_owned(),
                package: package.to_owned(),
            });
        }
        [ref depend] => depend,
        ref many => {
            return Err(EditError::Ambiguous {
                manifest: manifest.to_owned(),
                package: package.to_owned(),
                count: many.len(),
            });
        }
    };
    let bound = content
        .get(depend.bound.clone())
        .ok_or_else(|| unsupported("the bound is out of range"))?;
    let parts: Vec<&str> = bound.split("&&").map(str::trim).collect();
    let replaced = match *parts.as_slice() {
        [single] => single_bound(single, new),
        [ref lower, upper]
            if lower.starts_with(">=") && upper.starts_with('<') && !upper.starts_with("<=") =>
        {
            let major = next_major(new)
                .ok_or_else(|| unsupported("the new version is not dotted numbers"))?;
            Some(format!("{lower} && <{major}"))
        }
        _ => None,
    };
    let Some(present) = replaced else {
        return Err(unsupported(
            "the bound needs to be one of ^>=X, >=X, ==X, ==X.* or >=X && <Y",
        ));
    };
    let mut edited = content.to_owned();
    edited.replace_range(depend.bound.clone(), &present);
    Ok(edited)
}

fn single_bound(bound: &str, new: &str) -> Option<String> {
    let number_at = bound.find(|ch: char| ch.is_ascii_digit())?;
    let (operator, number) = bound.split_at(number_at);
    if !matches!(operator, "^>=" | ">=" | "==") {
        return None;
    }
    match number.strip_suffix(".*") {
        Some(prefix) if operator == "==" => {
            let keep = prefix.split('.').count();
            let cut: Vec<&str> = new.split('.').take(keep).collect();
            Some(format!("=={}.*", cut.join(".")))
        }
        None if number.chars().all(|ch| ch.is_ascii_digit() || ch == '.') => {
            Some(format!("{operator}{new}"))
        }
        Some(_) | None => None,
    }
}

fn next_major(version: &str) -> Option<String> {
    let parsed = Version::parse(version).ok()?;
    Some(if parsed.parts() == 1 {
        format!("{}", parsed.major() + 1)
    } else {
        format!("{}.{}", parsed.major(), parsed.minor() + 1)
    })
}

pub(super) fn plan_pubspec(
    manifest: &str,
    content: &str,
    package: &str,
    version: &WidenVersion,
) -> Result<String, EditError> {
    let WidenVersion::Semver(ref new) = *version else {
        return Err(EditError::UnsupportedManifest {
            manifest: manifest.to_owned(),
            reason: "expected exact semver".to_owned(),
        });
    };
    let unsupported = |reason: &str| EditError::UnsupportedManifest {
        manifest: manifest.to_owned(),
        reason: reason.to_owned(),
    };
    let mut section = "";
    let mut offset = 0usize;
    let mut hits = Vec::new();
    for line in content.split_inclusive('\n') {
        let text = line.trim_end_matches(['\n', '\r']);
        let trimmed = text.trim_start();
        if !trimmed.is_empty() && !trimmed.starts_with('#') {
            if text.len() == trimmed.len() {
                section = trimmed.split(':').next().unwrap_or("").trim();
            } else if matches!(section, "dependencies" | "dev_dependencies") {
                let entry = trimmed
                    .strip_prefix(package)
                    .and_then(|rest| rest.strip_prefix(':'));
                if let Some(value) = entry {
                    hits.push((
                        offset
                            .saturating_add(text.len())
                            .saturating_sub(value.len()),
                        value,
                    ));
                }
            }
        }
        offset = offset.saturating_add(line.len());
    }
    let (at, value) = match *hits.as_slice() {
        [] => {
            return Err(EditError::NotFound {
                manifest: manifest.to_owned(),
                package: package.to_owned(),
            });
        }
        [ref hit] => *hit,
        ref many => {
            return Err(EditError::Ambiguous {
                manifest: manifest.to_owned(),
                package: package.to_owned(),
                count: many.len(),
            });
        }
    };
    let constraint = value
        .split_once(" #")
        .map_or(value, |(constraint, _)| constraint);
    let lead = constraint
        .len()
        .saturating_sub(constraint.trim_start().len());
    let body = constraint.trim();
    let (quote, inner) = match body.chars().next() {
        Some(query @ ('"' | '\'')) => body
            .strip_prefix(query)
            .and_then(|rest| rest.strip_suffix(query))
            .map_or_else(|| (String::new(), body), |inner| (query.to_string(), inner)),
        _ => (String::new(), body),
    };
    let replaced = inner.strip_prefix('^').map_or_else(
        || {
            if inner.starts_with(|ch: char| ch.is_ascii_digit()) && !inner.contains(' ') {
                Some(new.to_string())
            } else if let Some(range) = inner.strip_prefix(">=") {
                let upper = range.split_once(' ').map_or("", |(_, upper)| upper);
                Some(if upper.is_empty() {
                    format!(">={new}")
                } else {
                    format!(">={new} {upper}")
                })
            } else {
                None
            }
        },
        |plain| {
            plain
                .chars()
                .next()
                .filter(char::is_ascii_digit)
                .map(|_| format!("^{new}"))
        },
    );
    let Some(present) = replaced else {
        return Err(unsupported(
            "the dependency needs a scalar `^x.y.z`, `x.y.z` or `>=x.y.z <a.b.c` constraint",
        ));
    };
    let mut edited = content.to_owned();
    let start = at.saturating_add(lead);
    edited.replace_range(
        start..start.saturating_add(body.len()),
        &format!("{quote}{present}{quote}"),
    );
    Ok(edited)
}

pub(super) fn plan_package_swift(
    manifest: &str,
    content: &str,
    package: &str,
    version: &WidenVersion,
) -> Result<String, EditError> {
    let WidenVersion::Semver(ref new) = *version else {
        return Err(EditError::UnsupportedManifest {
            manifest: manifest.to_owned(),
            reason: "expected exact semver".to_owned(),
        });
    };
    let unsupported = |reason: &str| EditError::UnsupportedManifest {
        manifest: manifest.to_owned(),
        reason: reason.to_owned(),
    };
    let mut hits = Vec::new();
    let mut from = 0;
    while let Some(found) = content.get(from..).and_then(|rest| rest.find(".package(")) {
        let start = from.saturating_add(found);
        let end = content
            .get(start..)
            .and_then(|rest| rest.find(')'))
            .map_or(content.len(), |num| start.saturating_add(num));
        from = end.max(start.saturating_add(1));
        let Some(call) = content.get(start..end) else {
            continue;
        };
        let Some(url) = swift_string_after(call, "url:") else {
            continue;
        };
        let identity = url
            .0
            .trim_end_matches('/')
            .rsplit('/')
            .next()
            .unwrap_or("")
            .trim_end_matches(".git")
            .to_ascii_lowercase();
        if identity == package.to_ascii_lowercase() {
            hits.push((start, call));
        }
    }
    let (start, call) = match *hits.as_slice() {
        [] => {
            return Err(EditError::NotFound {
                manifest: manifest.to_owned(),
                package: package.to_owned(),
            });
        }
        [ref hit] => *hit,
        ref many => {
            return Err(EditError::Ambiguous {
                manifest: manifest.to_owned(),
                package: package.to_owned(),
                count: many.len(),
            });
        }
    };
    if ["branch:", "revision:", "path:"]
        .iter()
        .any(|label| call.contains(label))
    {
        return Err(unsupported(
            "the package is pinned by branch, revision or path, not a version",
        ));
    }
    let Some((_, at, len)) = ["from:", "exact:"]
        .iter()
        .find_map(|label| swift_string_after(call, label))
    else {
        return Err(unsupported(
            "the package needs a `from:` or `exact:` version requirement",
        ));
    };
    let mut edited = content.to_owned();
    edited.replace_range(
        start.saturating_add(at)..start.saturating_add(at).saturating_add(len),
        &new.to_string(),
    );
    Ok(edited)
}

fn swift_string_after<'a>(call: &'a str, label: &str) -> Option<(&'a str, usize, usize)> {
    let rest = call
        .find(label)
        .map(|num| num.saturating_add(label.len()))?;
    let after = call.get(rest..)?;
    let (lead, _) = after.split_once('"')?;
    if !lead.trim().is_empty() {
        return None;
    }
    let open = rest.saturating_add(lead.len()).saturating_add(1);
    let len = call.get(open..)?.find('"')?;
    Some((call.get(open..open.saturating_add(len))?, open, len))
}

pub(super) fn plan_mix_exs(
    manifest: &str,
    content: &str,
    package: &str,
    version: &WidenVersion,
) -> Result<String, EditError> {
    let WidenVersion::Semver(ref new) = *version else {
        return Err(EditError::UnsupportedManifest {
            manifest: manifest.to_owned(),
            reason: "expected exact semver".to_owned(),
        });
    };
    let head = format!("{{:{package},");
    let mut offset = 0usize;
    let mut hits = Vec::new();
    for line in content.split_inclusive('\n') {
        if !line.trim_start().starts_with('#') {
            let mut from = 0usize;
            while let Some(found) = line.get(from..).and_then(|rest| rest.find(&head)) {
                hits.push(
                    offset
                        .saturating_add(from)
                        .saturating_add(found)
                        .saturating_add(head.len()),
                );
                from = from.saturating_add(found.saturating_add(head.len()));
            }
        }
        offset = offset.saturating_add(line.len());
    }
    let at = match *hits.as_slice() {
        [] => {
            return Err(EditError::NotFound {
                manifest: manifest.to_owned(),
                package: package.to_owned(),
            });
        }
        [ref at] => *at,
        ref many => {
            return Err(EditError::Ambiguous {
                manifest: manifest.to_owned(),
                package: package.to_owned(),
                count: many.len(),
            });
        }
    };
    let unsupported = || EditError::UnsupportedManifest {
        manifest: manifest.to_owned(),
        reason: "the dependency needs one literal requirement such as \"~> 1.2\"".to_owned(),
    };
    let rest = content.get(at..).ok_or_else(unsupported)?;
    let lead = rest.len().saturating_sub(rest.trim_start().len());
    let literal = rest
        .trim_start()
        .strip_prefix('"')
        .ok_or_else(unsupported)?;
    let (requirement, _) = literal.split_once('"').ok_or_else(unsupported)?;
    let number = requirement.trim_start_matches(['~', '>', '<', '=', ' ']);
    let operator = requirement.strip_suffix(number).ok_or_else(unsupported)?;
    let single = number.starts_with(|ch: char| ch.is_ascii_digit()) && !number.contains([' ', ',']);
    if !single {
        return Err(unsupported());
    }
    let start = at.saturating_add(lead).saturating_add(1);
    let mut edited = content.to_owned();
    edited.replace_range(
        start..start.saturating_add(requirement.len()),
        &format!("{operator}{new}"),
    );
    Ok(edited)
}

pub(super) fn plan_julia_project(
    manifest: &str,
    content: &str,
    package: &str,
    version: &WidenVersion,
) -> Result<String, EditError> {
    let WidenVersion::Semver(ref new) = *version else {
        return Err(EditError::UnsupportedManifest {
            manifest: manifest.to_owned(),
            reason: "expected exact semver".to_owned(),
        });
    };
    let unsupported = |reason: &str| EditError::UnsupportedManifest {
        manifest: manifest.to_owned(),
        reason: reason.to_owned(),
    };
    let julia_manifest = manifest_of("julia")?;
    let mut doc: toml_edit::DocumentMut = content
        .parse()
        .map_err(|error| unsupported(&format!("invalid {julia_manifest}: {error}")))?;
    let declared = doc
        .get("deps")
        .and_then(Item::as_table_like)
        .is_some_and(|deps| deps.contains_key(package));
    if !declared {
        return Err(EditError::NotFound {
            manifest: manifest.to_owned(),
            package: package.to_owned(),
        });
    }
    let value = match doc
        .get("compat")
        .and_then(Item::as_table_like)
        .and_then(|compat| compat.get(package))
    {
        None => new.to_string(),
        Some(old) => {
            let current = old
                .as_str()
                .ok_or_else(|| unsupported("the compat entry is not a string"))?
                .trim();
            if current.contains(',') {
                return Err(unsupported("the compat entry lists several ranges"));
            }
            match current.chars().next() {
                Some(prefix @ ('=' | '~')) => format!("{prefix}{new}"),
                Some('^' | '0'..='9') => new.to_string(),
                _ => return Err(unsupported("the compat entry is not a plain version")),
            }
        }
    };
    if doc.get("compat").is_none() {
        drop(doc.insert("compat", toml_edit::table()));
    }
    let compat = doc
        .get_mut("compat")
        .and_then(Item::as_table_like_mut)
        .ok_or_else(|| unsupported("compat is not a table"))?;
    match compat.get_mut(package) {
        Some(item) => {
            let decor = item
                .as_value()
                .map(|decor_value| decor_value.decor().clone());
            let mut replaced = toml_edit::value(value);
            if let (Some(kept_decor), Some(value_value)) = (decor, replaced.as_value_mut()) {
                *value_value.decor_mut() = kept_decor;
            }
            *item = replaced;
        }
        None => {
            drop(compat.insert(package, toml_edit::value(value)));
        }
    }
    Ok(doc.to_string())
}

pub(super) fn plan_maven_module_bazel(
    manifest: &str,
    content: &str,
    package: &str,
    version: &WidenVersion,
    install: Option<&str>,
) -> Result<String, EditError> {
    let new = match *version {
        WidenVersion::Semver(ref semver) => semver.to_string(),
        WidenVersion::GitTag(_)
        | WidenVersion::GitCommit(_)
        | WidenVersion::Gem(_)
        | WidenVersion::Cpan(_)
        | WidenVersion::Opam(_)
        | WidenVersion::Release(_)
        | WidenVersion::Digest(_) => {
            return Err(EditError::UnsupportedManifest {
                manifest: manifest.to_owned(),
                reason: "expected exact semver".to_owned(),
            });
        }
    };
    let module = ModuleFile::parse(content).map_err(module_error(package))?;
    let artifacts = install
        .map_or_else(
            || module.maven_artifacts(),
            |selected| module.maven_artifacts_of(selected),
        )
        .map_err(module_error(package))?;
    let mut selected = Vec::new();
    for literal in artifacts {
        let parts: Vec<&str> = literal.value.split(':').collect();
        let identity = matches!(parts.as_slice(), [group, artifact, ..] if format!("{group}:{artifact}") == package);
        if !identity {
            continue;
        }
        if !(3..=5).contains(&parts.len()) || parts.iter().any(|part| part.trim().is_empty()) {
            return Err(EditError::UnsupportedManifest {
                manifest: manifest.to_owned(),
                reason: format!("malformed Maven coordinate {:?}", literal.value),
            });
        }
        selected.push((literal, parts));
    }
    match *selected.as_slice() {
        [] => Err(EditError::NotFound {
            manifest: manifest.to_owned(),
            package: package.to_owned(),
        }),
        [(literal, ref parts)] => {
            let Some((_, kept)) = parts.split_last() else {
                return Err(EditError::UnsupportedManifest {
                    manifest: manifest.to_owned(),
                    reason: format!("{package:?} has no version"),
                });
            };
            let mut next = kept.join(":");
            next.push(':');
            next.push_str(&new);
            module
                .replace(literal, &next)
                .map_err(module_error(package))
        }
        ref many => Err(EditError::Ambiguous {
            manifest: manifest.to_owned(),
            package: package.to_owned(),
            count: many.len(),
        }),
    }
}

pub(super) fn plan_paket_dependencies(
    manifest: &str,
    content: &str,
    package: &str,
    version: &WidenVersion,
) -> Result<String, EditError> {
    let manifest_path = manifest;
    let new = match *version {
        WidenVersion::Semver(ref semver) => semver.to_string(),
        WidenVersion::GitTag(_)
        | WidenVersion::GitCommit(_)
        | WidenVersion::Gem(_)
        | WidenVersion::Cpan(_)
        | WidenVersion::Opam(_)
        | WidenVersion::Release(_)
        | WidenVersion::Digest(_) => {
            return Err(EditError::UnsupportedManifest {
                manifest: manifest_path.to_owned(),
                reason: "expected exact semver".to_owned(),
            });
        }
    };
    let mut targets = Vec::new();
    let mut offset = 0usize;
    for line in content.split_inclusive('\n') {
        if paket_line_targets_package(line, package) {
            targets.push((offset, line));
        }
        offset = offset.saturating_add(line.len());
    }
    let (at, line) = match *targets.as_slice() {
        [] => {
            return Err(EditError::NotFound {
                manifest: manifest_path.to_owned(),
                package: package.to_owned(),
            });
        }
        [ref one] => *one,
        ref many => {
            return Err(EditError::Ambiguous {
                manifest: manifest_path.to_owned(),
                package: package.to_owned(),
                count: many.len(),
            });
        }
    };
    let unsupported = |reason: String| EditError::UnsupportedManifest {
        manifest: manifest_path.to_owned(),
        reason: format!("{package:?}: {reason}"),
    };
    let decl = parse_paket_declaration(line).map_err(|error| unsupported(error.to_string()))?;
    let out_of_range = || unsupported("requirement is out of range".to_owned());
    let before = content
        .get(..at.saturating_add(decl.requirement.start))
        .ok_or_else(out_of_range)?;
    let after = content
        .get(at.saturating_add(decl.requirement.end)..)
        .ok_or_else(out_of_range)?;
    let mut out = String::with_capacity(content.len().saturating_add(new.len()));
    out.push_str(before);
    out.push_str(&new);
    out.push_str(after);

    let reparsed_at = at;
    let reparsed_line = out
        .get(reparsed_at..)
        .and_then(|rest| rest.split_inclusive('\n').next())
        .ok_or_else(out_of_range)?;
    let reparsed =
        parse_paket_declaration(reparsed_line).map_err(|error| unsupported(error.to_string()))?;
    let kept = reparsed_line.get(reparsed.requirement.clone()) == Some(new.as_str())
        && reparsed.id.eq_ignore_ascii_case(package)
        && reparsed_line
            .get(..reparsed.requirement.start)
            .is_some_and(|lead| line.get(..decl.requirement.start) == Some(lead))
        && reparsed_line
            .get(reparsed.requirement.end..)
            .is_some_and(|trail| line.get(decl.requirement.end..) == Some(trail));
    if !kept {
        return Err(unsupported("edit did not round-trip".to_owned()));
    }
    Ok(out)
}

pub(crate) fn paket_tokens(line: &str) -> Vec<(usize, usize, &str)> {
    let body = line.trim_end_matches(['\n', '\r']);
    let mut tokens: Vec<(usize, usize, &str)> = Vec::new();
    let mut start = None;
    for (index, ch) in body.char_indices().chain(iter::once((body.len(), ' '))) {
        match (start, ch.is_whitespace()) {
            (None, false) => start = Some(index),
            (Some(from), true) => {
                let Some(token) = body.get(from..index) else {
                    return tokens;
                };
                if token.starts_with('#') || token.starts_with("//") {
                    return tokens;
                }
                if let Some((lead, _)) = token.split_once('#') {
                    tokens.push((from, from.saturating_add(lead.len()), lead));
                    return tokens;
                }
                tokens.push((from, index, token));
                start = None;
            }
            _ => {}
        }
    }
    tokens
}

fn paket_line_targets_package(line: &str, package: &str) -> bool {
    let tokens = paket_tokens(line);
    match *tokens.as_slice() {
        [(_, _, kind), (_, _, id), ..] => {
            kind.eq_ignore_ascii_case("nuget") && id.eq_ignore_ascii_case(package)
        }
        _ => false,
    }
}

fn paket_operator_prefix(token: &str) -> Option<&str> {
    PAKET_OPERATORS
        .iter()
        .find(|op| token.starts_with(**op))
        .copied()
        .or_else(|| token.starts_with('=').then_some("="))
}

fn is_paket_version(token: &str) -> bool {
    token.starts_with(|ch: char| ch.is_ascii_digit())
        && token
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '-' | '+' | '_' | '*'))
}

fn parse_paket_declaration(line: &str) -> Result<PaketDeclaration<'_>, DxError> {
    let tokens = paket_tokens(line);
    let (id, rest) = match *tokens.as_slice() {
        [(_, _, kind), (_, _, id), ref rest @ ..] if kind.eq_ignore_ascii_case("nuget") => {
            (id, rest)
        }
        _ => return Err(DxError::failure("not a nuget declaration")),
    };
    let mut index = 0usize;
    let mut first = None;
    let mut last_end = 0usize;
    let mut expect_version = false;
    while let Some(&(from, to, token)) = rest.get(index) {
        let operand = match paket_operator_prefix(token) {
            Some(op) => {
                let Some(operand) = token.strip_prefix(op) else {
                    return Err(DxError::failure("operator is not a prefix of its token"));
                };
                if operand.is_empty() {
                    if expect_version {
                        return Err(DxError::failure("comparison operator without a version"));
                    }
                    expect_version = true;
                    None
                } else {
                    Some(operand)
                }
            }
            None if expect_version || is_paket_version(token) => Some(token),
            None => break,
        };
        if let Some(present_operand) = operand {
            if !is_paket_version(present_operand) {
                return Err(DxError::failure(format!(
                    "malformed version requirement {token:?}"
                )));
            }
            expect_version = false;
        }
        if first.is_none() {
            first = Some(from);
        }
        last_end = to;
        index += 1;
    }
    if expect_version {
        return Err(DxError::failure("comparison operator without a version"));
    }
    let Some(first_pin) = first else {
        return Err(DxError::failure("no version requirement to replace"));
    };
    for &(_, _, token) in rest.iter().skip(index) {
        if token.contains(':') {
            break;
        }
        if !token.chars().all(|ch| ch.is_ascii_alphabetic()) {
            return Err(DxError::failure(format!(
                "unsupported token {token:?} after requirement"
            )));
        }
    }
    Ok(PaketDeclaration {
        id,
        requirement: first_pin..last_end,
    })
}

pub(super) fn plan_github_workflow(
    content: &str,
    package: &str,
    version: &WidenVersion,
    tag: Option<&str>,
) -> Result<String, EditError> {
    match *version {
        WidenVersion::GitTag(ref git_tag) => Err(EditError::NeedsSha {
            package: package.to_owned(),
            tag: git_tag.clone(),
        }),
        WidenVersion::GitCommit(ref sha) => {
            let unsupported = |reason: String| EditError::UnsupportedManifest {
                manifest: WORKFLOW_DIR.to_owned(),
                reason,
            };
            let parsed = gha::parse_workflow_pins(content)
                .map_err(|error| unsupported(error.to_string()))?;
            let targets_package =
                |kind, value: &str| gha::pin_targets_package(kind, value, package);
            if parsed.indirect
                && parsed
                    .loose
                    .iter()
                    .any(|value| targets_package(UsesKind::Step, value))
            {
                return Err(unsupported(format!(
                    "{package:?} sits in a workflow with aliases or merge keys"
                )));
            }
            let matched: Vec<usize> = parsed
                .pins
                .iter()
                .enumerate()
                .filter(|entry| targets_package(entry.1.kind, &entry.1.value))
                .map(|(index, _)| index)
                .collect();
            match *matched.as_slice() {
                [] => Err(EditError::NotFound {
                    manifest: WORKFLOW_DIR.to_owned(),
                    package: package.to_owned(),
                }),
                [ref index] => {
                    let Some(pin) = parsed.pins.get(*index) else {
                        return Err(unsupported(format!(
                            "{package:?} has no replaceable @SHA pin"
                        )));
                    };
                    let no_pin = || unsupported(format!("{package:?} has no replaceable @SHA pin"));
                    let renamed =
                        tag.and_then(|wanted| gha::replace_version_comment(content, pin, wanted));
                    let base = renamed.as_deref().unwrap_or(content);
                    let out = gha::replace_pin_reference(base, pin, sha).ok_or_else(no_pin)?;
                    let reparsed = gha::parse_workflow_pins(&out)
                        .map_err(|error| unsupported(error.to_string()))?;
                    let (action, _) = gha::split_pin(&pin.value).ok_or_else(no_pin)?;
                    let expected = format!("{action}@{sha}");
                    let kept = reparsed.pins.len() == parsed.pins.len()
                        && reparsed.pins.iter().zip(&parsed.pins).enumerate().all(
                            |(at, (after, before))| {
                                if at == *index {
                                    after.value == expected
                                        && match (renamed.is_some(), tag) {
                                            (true, Some(wanted)) => after
                                                .comment
                                                .as_deref()
                                                .is_some_and(|cand| cand.starts_with(wanted)),
                                            _ => after.comment == before.comment,
                                        }
                                } else {
                                    after.value == before.value
                                }
                            },
                        );
                    if !kept {
                        return Err(unsupported("edit did not round-trip".to_owned()));
                    }
                    Ok(out)
                }
                ref many => Err(EditError::Ambiguous {
                    manifest: WORKFLOW_DIR.to_owned(),
                    package: package.to_owned(),
                    count: many.len(),
                }),
            }
        }
        WidenVersion::Semver(_)
        | WidenVersion::Gem(_)
        | WidenVersion::Cpan(_)
        | WidenVersion::Opam(_)
        | WidenVersion::Release(_)
        | WidenVersion::Digest(_) => Err(EditError::UnsupportedManifest {
            manifest: WORKFLOW_DIR.to_owned(),
            reason: "github-actions pins are tag/SHA-shaped, not semver".to_owned(),
        }),
    }
}

pub(super) fn is_target_shape(text: &str) -> Result<bool, EditError> {
    if text.starts_with("//") || text.starts_with('@') {
        return Ok(true);
    }
    if text.contains('/') && !text.contains(':') {
        return Ok(true);
    }
    if text.contains('/')
        && UpdateSet::parse(text.split_once(':').map_or("", |(head, _)| head)).is_none()
    {
        return Ok(true);
    }
    Ok(text == "..."
        || text == "MODULE.bazel"
        || text == ".bazelversion"
        || text == manifest_of("npm")?
        || text == manifest_of("cargo")?)
}

pub(super) fn validate_package(set: UpdateSet, package: &str) -> Result<(), EditError> {
    let invalid = |reason: &'static str| EditError::InvalidPackage {
        set: set.name(),
        package: package.to_owned(),
        reason,
    };
    let reason = match set {
        UpdateSet::Bazel => {
            if package == ".bazelversion" {
                Ok(())
            } else {
                identity::validate_dotted(package, BAZEL_CHARSET)
            }
        }
        UpdateSet::Cargo => identity::validate_cargo(package),
        UpdateSet::Npm => identity::validate_npm(package),
        UpdateSet::Go => identity::validate_go(package),
        UpdateSet::Maven => identity::validate_maven(package),
        UpdateSet::NuGet => identity::validate_nuget(package),
        UpdateSet::Composer => {
            let part = |text: &str| {
                !text.is_empty()
                    && text
                        .chars()
                        .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.'))
            };
            match package.split_once('/') {
                Some((vendor, name)) if part(vendor) && part(name) => Ok(()),
                _ => Err("composer packages are vendor/name"),
            }
        }
        UpdateSet::Ruby => {
            if !package.is_empty()
                && package
                    .chars()
                    .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.'))
            {
                Ok(())
            } else {
                Err("gem names use letters, digits, '-', '_' and '.'")
            }
        }
        UpdateSet::Cpan => {
            if !package.is_empty()
                && package.split("::").all(|part| {
                    !part.is_empty()
                        && part
                            .chars()
                            .all(|ch| ch.is_ascii_alphanumeric() || ch == '_')
                })
            {
                Ok(())
            } else {
                Err("cpan module names are words joined by '::'")
            }
        }
        UpdateSet::Cabal => {
            if !package.is_empty()
                && package
                    .chars()
                    .all(|ch| ch.is_ascii_alphanumeric() || ch == '-')
            {
                Ok(())
            } else {
                Err("cabal package names use letters, digits and '-'")
            }
        }
        UpdateSet::SwiftPm => {
            if !package.is_empty()
                && package
                    .chars()
                    .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.'))
            {
                Ok(())
            } else {
                Err("swiftpm package identities use letters, digits, '-', '_' and '.'")
            }
        }
        UpdateSet::Julia => {
            if !package.is_empty()
                && package.starts_with(|ch: char| ch.is_ascii_alphabetic())
                && package
                    .chars()
                    .all(|ch| ch.is_ascii_alphanumeric() || ch == '_')
            {
                Ok(())
            } else {
                Err("julia package names use letters, digits and '_'")
            }
        }
        UpdateSet::Pub => {
            if !package.is_empty()
                && package.starts_with(|ch: char| ch.is_ascii_lowercase())
                && package
                    .chars()
                    .all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '_')
            {
                Ok(())
            } else {
                Err("pub package names use lowercase letters, digits and '_'")
            }
        }
        UpdateSet::Opam => {
            if !package.is_empty()
                && package
                    .chars()
                    .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '+'))
            {
                Ok(())
            } else {
                Err("opam package names use letters, digits, '-', '_' and '+'")
            }
        }
        UpdateSet::Hex => {
            if !package.is_empty()
                && package.starts_with(|ch: char| ch.is_ascii_lowercase())
                && package
                    .chars()
                    .all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '_')
            {
                Ok(())
            } else {
                Err("hex package names use lowercase letters, digits and '_'")
            }
        }
        UpdateSet::Containers => {
            if !package.is_empty()
                && package
                    .chars()
                    .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.'))
            {
                Ok(())
            } else {
                Err("oci.pull names use letters, digits, '-', '_' and '.'")
            }
        }
        UpdateSet::Pins => {
            let (path, archive) = pins::split(package);
            let ok = path.ends_with("pins.json")
                && !path.starts_with('/')
                && path
                    .split('/')
                    .all(|part| !part.is_empty() && part != "." && part != "..")
                && path
                    .chars()
                    .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.' | '/'))
                && archive.is_none_or(|name| {
                    !name.is_empty()
                        && name
                            .chars()
                            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.'))
                });
            if ok {
                Ok(())
            } else {
                Err(
                    "pins identities are workspace-relative pins.json paths, optionally with #<archive>",
                )
            }
        }
        UpdateSet::GithubActions => match package.split_once('/') {
            None => Err("github-actions identities are owner/repo"),
            Some((owner, repo)) => {
                if owner.is_empty()
                    || repo.is_empty()
                    || repo.contains('/')
                    || repo.contains(' ')
                    || owner.contains(' ')
                {
                    Err("github-actions identities are owner/repo")
                } else {
                    identity::validate_dotted_pair(owner, repo, GITHUB_ACTIONS_CHARSET)
                }
            }
        },
    };
    reason.map_err(invalid)
}
