use crate::edit::request::EditError;
use crate::edit::request::WidenVersion;
use dx_adopt::lock_hubs::manifest_of;

pub(crate) const NPM_SECTIONS: [&str; 4] = [
    "dependencies",
    "devDependencies",
    "peerDependencies",
    "optionalDependencies",
];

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

pub(crate) fn plan_package_json(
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
        at: 0,
        text: content,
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
