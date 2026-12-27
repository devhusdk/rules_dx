use core::fmt;
use dx_semver::Version;

#[derive(Clone, Debug)]
struct Bound {
    inclusive: bool,
    version: Version,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Range {
    max: Option<Bound>,
    min: Option<Bound>,
    text: String,
}

impl Range {
    pub(crate) fn exact(version: &str) -> Option<Self> {
        Self::between(Some(version), Some(version), version)
    }

    pub(crate) fn between(min: Option<&str>, max: Option<&str>, text: &str) -> Option<Self> {
        let bound = |version: Option<&str>| match version {
            Some(found) => Version::parse(found).ok().map(|parsed| {
                Some(Bound {
                    inclusive: true,
                    version: parsed,
                })
            }),
            None => Some(None),
        };
        Some(Self {
            max: bound(max)?,
            min: bound(min)?,
            text: text.to_owned(),
        })
    }

    pub(crate) fn nuget(text: &str) -> Option<Self> {
        let trimmed = text.trim();
        let Some(body) = trimmed.strip_prefix(['[', '(']) else {
            return Self::between(Some(trimmed), None, trimmed);
        };
        let inner = body.strip_suffix([']', ')'])?;
        let Some((low, high)) = inner.split_once(',') else {
            return (trimmed.starts_with('[') && trimmed.ends_with(']'))
                .then(|| Self::between(Some(inner), Some(inner), trimmed))
                .flatten();
        };
        let side = |version: &'_ str| Some(version.trim().to_owned()).filter(|at| !at.is_empty());
        let mut range = Self::between(side(low).as_deref(), side(high).as_deref(), trimmed)?;
        if let Some(min) = &mut range.min {
            min.inclusive = trimmed.starts_with('[');
        }
        if let Some(max) = &mut range.max {
            max.inclusive = trimmed.ends_with(']');
        }
        Some(range)
    }

    pub(crate) fn pin(&self) -> Option<&Version> {
        match (&self.min, &self.max) {
            (Some(min), Some(max)) if min.version == max.version => Some(&min.version),
            _ => None,
        }
    }

    pub(crate) fn allows(&self, version: &Version) -> bool {
        let above = self
            .min
            .as_ref()
            .is_none_or(|min| *version > min.version || (min.inclusive && *version == min.version));
        let below = self
            .max
            .as_ref()
            .is_none_or(|max| *version < max.version || (max.inclusive && *version == max.version));
        above && below
    }
}

impl fmt::Display for Range {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.text)
    }
}
