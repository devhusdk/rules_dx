use core::cmp::Ordering;
use dx_module_bazel::compare_module_versions;

const REBUILD: &str = ".bcr.";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Limit {
    Above,
    AtLeast,
    AtMost,
    Below,
    Same,
}

type Bound = (Limit, String);

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Range(Vec<Vec<Bound>>);

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum Want {
    At(String),
    Newest,
    Within(Range),
}

pub(crate) fn upstream(version: &str) -> &str {
    version
        .split_once(REBUILD)
        .map_or(version, |(upstream, _)| upstream)
}

fn key(version: &str) -> &str {
    let mut key = upstream(version.trim_start_matches('v'));
    while let Some(shorter) = key.strip_suffix(".0") {
        key = shorter;
    }
    key
}

pub(crate) fn compare(left: &str, right: &str) -> Ordering {
    compare_module_versions(key(left), key(right))
}

pub(crate) fn is_ordered(version: &str) -> bool {
    let version = version.trim_start_matches('v');
    version.starts_with(|ch: char| ch.is_ascii_digit())
        && version
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == '.')
}

fn next(version: &str, place: usize) -> Option<String> {
    let mut parts: Vec<u64> = version
        .split('.')
        .map(str::parse)
        .collect::<Result<_, _>>()
        .ok()?;
    parts.truncate(place.saturating_add(1));
    let last = parts.last_mut()?;
    *last = last.saturating_add(1);
    Some(
        parts
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join("."),
    )
}

fn bounds(term: &str) -> Option<Vec<Bound>> {
    let (mark, version) = [">=", "<=", ">", "<", "=", "~", "^"]
        .into_iter()
        .find_map(|mark| Some((mark, term.strip_prefix(mark)?)))
        .unwrap_or(("=", term));
    let version = version.trim();
    if !is_ordered(version) {
        return None;
    }
    let own = |limit| Some(vec![(limit, version.to_owned())]);
    let below = |place| {
        Some(vec![
            (Limit::AtLeast, version.to_owned()),
            (Limit::Below, next(version, place)?),
        ])
    };
    let places = version.split('.').count();
    match mark {
        ">=" => own(Limit::AtLeast),
        "<=" => own(Limit::AtMost),
        ">" => own(Limit::Above),
        "<" => own(Limit::Below),
        "~" => below(places.saturating_sub(1).min(1)),
        "^" => below(
            version
                .split('.')
                .position(|part| part != "0")
                .unwrap_or_else(|| places.saturating_sub(1)),
        ),
        _ => own(Limit::Same),
    }
}

impl Range {
    pub(crate) fn conan(text: &str) -> Option<Self> {
        let wanted = text.split(',').next().unwrap_or_default();
        wanted
            .split("||")
            .map(|either| {
                let mut all = Vec::new();
                for term in joined(either) {
                    if term != "*" {
                        all.extend(bounds(&term)?);
                    }
                }
                Some(all)
            })
            .collect::<Option<_>>()
            .map(Self)
    }

    fn holds(&self, version: &str) -> bool {
        self.0.iter().any(|all| {
            all.iter().all(|(limit, bound)| {
                let order = compare(version, bound);
                match limit {
                    Limit::Above => order.is_gt(),
                    Limit::AtLeast => order.is_ge(),
                    Limit::AtMost => order.is_le(),
                    Limit::Below => order.is_lt(),
                    Limit::Same => order.is_eq(),
                }
            })
        })
    }
}

fn joined(either: &str) -> Vec<String> {
    let mut terms: Vec<String> = Vec::new();
    for word in either.split_whitespace() {
        match terms.last_mut() {
            Some(open) if open.ends_with(['<', '>', '=', '~', '^']) => open.push_str(word),
            _ => terms.push(word.to_owned()),
        }
    }
    terms
}

pub(crate) struct Pick {
    pub(crate) is_asked: bool,
    pub(crate) version: String,
}

pub(crate) fn pick(versions: &[String], want: &Want) -> Option<Pick> {
    let mut sorted: Vec<&String> = versions
        .iter()
        .filter(|version| !version.contains('-'))
        .collect();
    if sorted.is_empty() {
        sorted.extend(versions);
    }
    sorted.sort_by(|left, right| compare_module_versions(left, right));
    let newest = |is_asked| {
        Some(Pick {
            is_asked,
            version: (*sorted.last()?).clone(),
        })
    };
    match want {
        Want::Newest => newest(true),
        Want::Within(range) => sorted
            .iter()
            .rfind(|version| range.holds(version))
            .map(|version| Pick {
                is_asked: true,
                version: (*version).clone(),
            })
            .or_else(|| newest(false)),
        Want::At(wanted) => {
            let first = is_ordered(wanted)
                .then(|| {
                    sorted
                        .iter()
                        .find(|version| compare(version, wanted).is_ge())
                })
                .flatten();
            let Some(first) = first else {
                return newest(false);
            };
            sorted
                .iter()
                .rfind(|version| compare(version, first).is_eq())
                .map(|version| Pick {
                    is_asked: compare(version, wanted).is_eq(),
                    version: (*version).clone(),
                })
        }
    }
}
