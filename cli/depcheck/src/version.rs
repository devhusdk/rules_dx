use crate::ecosystem::{dotnet, python, ruby};
use dx_ecosystems::Language;
use dx_semver::Version;
use dx_version_order::{ComposerConstraint, CpanVersion};

const PRERELEASE_MARKERS: [&str; 9] = [
    "alpha",
    "beta",
    "rc",
    "cr",
    "pre",
    "preview",
    "snapshot",
    "dev",
    "milestone",
];

pub(crate) fn comma_bounds(spec: &str) -> String {
    let mut out = String::new();
    for word in spec.split_whitespace() {
        let bound = word.starts_with(['<', '>', '=', '~']);
        if !out.is_empty() && bound {
            out.push_str(", ");
        } else if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(word);
    }
    out
}

fn is_full_version(text: &str) -> bool {
    version_of(text).is_some_and(|version| version.parts() >= 3)
}

fn normalize(spec: &str) -> String {
    let mut text = spec
        .trim()
        .trim_matches(|ch| ch == '"' || ch == '\'')
        .trim()
        .to_owned();
    if let Some(head) = text.split(';').next() {
        text = head.trim().to_owned();
    }
    strip_v_prefix(&text)
}

#[must_use]
#[inline]
pub fn satisfies_for(eco: Language, spec: &str, locked: &str) -> bool {
    if eco == Language::Python
        && let Some(matched) = python::satisfies_py(spec, locked)
    {
        return matched;
    }
    match eco {
        Language::Csharp | Language::Fsharp => return dotnet::satisfies_paket(spec, locked),
        Language::Php => return satisfies_php(spec, locked),
        Language::Perl => return satisfies_perl(spec, locked),
        Language::Ruby => return ruby::satisfies_ruby(spec, locked),
        _ => {}
    }
    if eco.uses_semver_grammar() {
        let spec = if eco == Language::Dart {
            comma_bounds(spec)
        } else {
            spec.to_owned()
        };
        if let Some(matched) = satisfies_semver(&spec, locked) {
            return matched;
        }
    }
    satisfies_non_semver(spec, locked)
}

pub(crate) fn satisfies_non_semver(spec: &str, locked: &str) -> bool {
    let mut text = normalize(spec);
    if text.contains(',') {
        return text
            .split(',')
            .all(|bound| satisfies_non_semver(bound, locked));
    }
    let locked_norm = strip_v_prefix(locked.trim());
    let mut exact = false;
    if let Some(rest) = text.strip_prefix("==") {
        text = rest.trim().to_owned();
        exact = true;
    } else if let Some(rest) = text.strip_prefix('=') {
        text = rest.trim().to_owned();
        exact = true;
    } else if let Some(rest) = text.strip_prefix('^') {
        text = rest.trim().to_owned();
    } else if let Some(rest) = text.strip_prefix('~') {
        let rest = rest.trim().to_owned();
        return version_of(&locked_norm)
            .and_then(|parsed| satisfies_tilde(&rest, &parsed))
            .unwrap_or(rest == locked_norm);
    } else if text.starts_with(['<', '>', '!']) {
        return version_of(&locked_norm)
            .and_then(|parsed| satisfies_range(&text, &parsed, version_of))
            .unwrap_or(text == locked_norm);
    }
    if text == "*" || text.is_empty() {
        return true;
    }
    if exact || is_full_version(&text) {
        return versions_equal(&text, locked_norm.trim());
    }
    let smajor = text.split('.').next().unwrap_or("").trim().to_owned();
    let lmajor = locked_norm
        .split('.')
        .next()
        .unwrap_or("")
        .trim()
        .to_owned();
    if !smajor.is_empty() && smajor.chars().all(|ch| ch.is_ascii_digit()) {
        return smajor == lmajor;
    }
    smajor == lmajor
}

pub(crate) fn same_version(left: &str, right: &str) -> bool {
    version_of(left).is_some_and(|version| version_of(right) == Some(version))
}

fn satisfies_perl(spec: &str, locked: &str) -> bool {
    let version = if locked == "undef" { "0" } else { locked };
    spec == "*"
        || CpanVersion::parse(version)
            .and_then(|parsed| satisfies_range(spec, &parsed, CpanVersion::parse))
            .unwrap_or(false)
}

fn satisfies_php(spec: &str, locked: &str) -> bool {
    ComposerConstraint::parse(spec)
        .ok()
        .and_then(|constraint| constraint.allows_locked(locked))
        .unwrap_or(spec == locked)
}

fn satisfies_range<V: PartialOrd>(
    spec: &str,
    locked: &V,
    read: impl Fn(&str) -> Option<V>,
) -> Option<bool> {
    for part in spec.split(',') {
        let part = part.trim();
        let (op, rest) = ["<=", ">=", "!=", "==", "<", ">"]
            .iter()
            .find_map(|op| part.strip_prefix(op).map(|rest| (*op, rest)))?;
        let want = read(rest.trim())?;
        let holds = match op {
            ">=" => *locked >= want,
            "<=" => *locked <= want,
            ">" => *locked > want,
            "!=" => *locked != want,
            "==" => *locked == want,
            _ => *locked < want,
        };
        if !holds {
            return Some(false);
        }
    }
    Some(true)
}

fn satisfies_semver(spec: &str, locked: &str) -> Option<bool> {
    let requirement = semver::VersionReq::parse(normalize(spec).as_str()).ok()?;
    let version = semver::Version::parse(strip_v_prefix(locked.trim()).as_str()).ok()?;
    Some(requirement.matches(&version))
}

fn satisfies_tilde(spec: &str, locked: &Version) -> Option<bool> {
    let (pessimistic, rest) = match spec.strip_prefix('>') {
        Some(rest) => (true, rest),
        None => (false, spec),
    };
    let want = version_of(rest.trim())?;
    let keep = match (want.parts(), pessimistic) {
        (0 | 1, _) => 1,
        (len, true) => len - 1,
        (_, false) => 2,
    };
    Some(*locked >= want && locked.same_prefix(&want, keep))
}

fn strip_v_prefix(value: &str) -> String {
    match value.strip_prefix('v') {
        Some(rest) if rest.starts_with(|ch: char| ch.is_ascii_digit()) => rest.to_owned(),
        _ => value.to_owned(),
    }
}

fn version_of(value: &str) -> Option<Version> {
    let base = value.split('+').next().unwrap_or(value);
    let mut numbers = Vec::new();
    let mut suffix = "";
    for segment in base.split(['.', '-']) {
        let tail = segment.trim_start_matches(|ch: char| ch.is_ascii_digit());
        let digits = segment.strip_suffix(tail).unwrap_or_default();
        if !digits.is_empty() {
            numbers.push(digits);
        }
        if digits.is_empty() || !tail.is_empty() {
            suffix = tail;
            break;
        }
    }
    let release = numbers.join(".");
    let suffix = suffix.to_ascii_lowercase();
    match PRERELEASE_MARKERS
        .iter()
        .find(|marker| suffix.starts_with(**marker))
    {
        Some(marker) => Version::parse(&format!("{release}-{marker}")).ok(),
        None => Version::parse(&release).ok(),
    }
}

pub(crate) fn versions_equal(spec: &str, locked: &str) -> bool {
    match (Version::parse(spec), Version::parse(locked)) {
        (Ok(left), Ok(right)) => left == right && left.build() == right.build(),
        (Ok(_) | Err(_), _) => spec == locked,
    }
}
