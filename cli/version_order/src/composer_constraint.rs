use crate::ComposerVersion;
use crate::composer::Stability;
use core::mem;

const BRANCH: u64 = 9_999_999;

const PARTS: usize = 4;

type Comparator = (Op, Point);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Op {
    Eq,
    Ge,
    Gt,
    Le,
    Lt,
    Ne,
}

#[derive(Clone, Debug, Eq, PartialEq)]
enum Point {
    Branch(String),
    Version(ComposerVersion),
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
struct Alternative {
    all: Vec<Comparator>,
    branch: Option<String>,
    flag: Option<Stability>,
    implied: Option<Stability>,
}

struct Bound {
    exact: ComposerVersion,
    lower: ComposerVersion,
    modified: bool,
    parts: Vec<u64>,
    series: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ComposerConstraint(Vec<Alternative>);

impl ComposerConstraint {
    #[must_use]
    #[inline]
    pub fn allows(&self, version: &ComposerVersion) -> bool {
        self.allows_point(&Point::Version(version.clone()))
    }

    #[must_use]
    #[inline]
    pub fn allows_locked(&self, locked: &str) -> Option<bool> {
        Some(self.allows_point(&Point::read(locked)?))
    }

    fn allows_point(&self, point: &Point) -> bool {
        self.0.iter().any(|alternative| {
            alternative
                .all
                .iter()
                .all(|comparator| holds(point, comparator.0, &comparator.1))
        })
    }

    #[must_use]
    #[inline]
    pub fn branch(&self) -> Option<&str> {
        self.0
            .iter()
            .find_map(|alternative| alternative.branch.as_deref())
    }

    #[must_use]
    #[inline]
    pub const fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    #[must_use]
    #[inline]
    pub fn overlaps(&self, other: &Self) -> bool {
        self.0.iter().any(|left| {
            other.0.iter().any(|right| {
                left.all
                    .iter()
                    .all(|one| right.all.iter().all(|two| compatible(one, two)))
            })
        })
    }

    #[inline]
    pub fn parse(text: &str) -> Result<Self, String> {
        let several = text.contains('|');
        text.replace("||", "|")
            .split('|')
            .map(|part| {
                if several && part.trim().is_empty() {
                    Err(format!("{text:?} has an empty alternative"))
                } else {
                    Alternative::parse(part)
                }
            })
            .collect::<Result<Vec<_>, _>>()
            .map(Self)
    }

    #[must_use]
    #[inline]
    pub fn prerelease(&self) -> Option<&'static str> {
        let flag = self.0.iter().filter_map(|found| found.flag).min();
        let implied = self.0.iter().filter_map(|found| found.implied).min();
        match flag.or(implied)? {
            Stability::Dev => Some("dev"),
            Stability::Alpha => Some("alpha"),
            Stability::Beta => Some("beta"),
            Stability::ReleaseCandidate => Some("RC"),
            Stability::Stable | Stability::Patch => None,
        }
    }

    #[must_use]
    #[inline]
    pub fn without_branches(mut self) -> Self {
        self.0.retain(|alternative| alternative.branch.is_none());
        self
    }
}

impl Alternative {
    fn parse(text: &str) -> Result<Self, String> {
        let words = words(text);
        let mut out = Self::default();
        let mut rest = words.as_slice();
        while let Some((first, tail)) = rest.split_first() {
            rest = match tail {
                [dash, last, after @ ..] if dash == "-" => {
                    let high = Bound::parse(last)?;
                    out.push(Op::Ge, Bound::parse(first)?.lower);
                    if high.parts.len() < 3 && !high.modified {
                        out.push(Op::Lt, above(&high.parts, high.parts.len()));
                    } else {
                        out.push(Op::Le, high.exact);
                    }
                    after
                }
                [alias, _, after @ ..] if alias == "as" => {
                    out.read(first)?;
                    after
                }
                _ => {
                    out.read(first)?;
                    tail
                }
            };
        }
        Ok(out)
    }

    fn imply(&mut self, version: &ComposerVersion) {
        let stability = version.stability();
        self.implied = Some(self.implied.map_or(stability, |known| known.min(stability)));
    }

    fn push(&mut self, op: Op, version: ComposerVersion) {
        self.all.push((op, Point::Version(version)));
    }

    fn read(&mut self, text: &str) -> Result<(), String> {
        let (head, flag) = text.split_once('@').unwrap_or((text, "stable"));
        let stability = match flag.to_ascii_lowercase().as_str() {
            "dev" => Stability::Dev,
            "alpha" => Stability::Alpha,
            "beta" => Stability::Beta,
            "rc" => Stability::ReleaseCandidate,
            "stable" => Stability::Stable,
            _ => return Err(format!("{text:?} does not name a stability after \"@\"")),
        };
        if text.contains('@') {
            self.flag = Some(self.flag.map_or(stability, |known| known.min(stability)));
        }
        if head.split('.').all(is_wildcard) || head.is_empty() {
            return Ok(());
        }
        for (prefix, op) in [
            (">=", Op::Ge),
            ("<=", Op::Le),
            ("!=", Op::Ne),
            ("<>", Op::Ne),
            (">", Op::Gt),
            ("<", Op::Lt),
        ] {
            if let Some(bound) = head.strip_prefix(prefix) {
                return self.compare(op, bound, flag);
            }
        }
        if let Some(rest) = head.strip_prefix('^') {
            let low = Bound::parse(rest)?;
            self.imply(&low.exact);
            let zeros = low.parts.iter().take_while(|&&part| part == 0).count();
            let fixed = zeros.saturating_add(1).min(low.parts.len()).min(3);
            self.push(Op::Lt, above(&low.parts, fixed));
            self.push(Op::Ge, low.lower);
            return Ok(());
        }
        if let Some(rest) = head.strip_prefix('~') {
            let low = Bound::parse(rest)?;
            self.imply(&low.exact);
            let open = usize::from(!low.series);
            let fixed = low.parts.len().saturating_sub(open).max(1);
            self.push(Op::Lt, above(&low.parts, fixed));
            self.push(Op::Ge, low.lower);
            return Ok(());
        }
        if let Some(series) = wildcard_series(head) {
            let low = Bound::parse(series)?;
            if low.modified || low.parts.len() == PARTS {
                return Err(format!("{head:?} is not a release version"));
            }
            self.push(Op::Lt, above(&low.parts, low.parts.len()));
            self.push(Op::Ge, low.lower);
            return Ok(());
        }
        let exact = head
            .strip_prefix("==")
            .or_else(|| head.strip_prefix('='))
            .unwrap_or(head);
        let point = if let Some(name) = branch_name(exact) {
            Point::Branch(name.to_owned())
        } else {
            let version = Bound::parse(without_reference(exact))?.exact;
            self.imply(&version);
            Point::Version(version)
        };
        if point.is_dev() {
            let _first = self.branch.get_or_insert_with(|| text.to_owned());
        }
        self.all.push((Op::Eq, point));
        Ok(())
    }

    fn compare(&mut self, op: Op, text: &str, flag: &str) -> Result<(), String> {
        if op == Op::Ne
            && let Some(name) = branch_name(text)
        {
            self.all.push((op, Point::Branch(name.to_owned())));
            return Ok(());
        }
        let mut bound = Bound::parse(text)?;
        self.imply(&bound.exact);
        if !bound.modified && !flag.eq_ignore_ascii_case("stable") {
            bound = Bound::parse(&format!("{text}-{flag}"))?;
        }
        let version = if matches!(op, Op::Ge | Op::Lt) {
            bound.lower
        } else {
            bound.exact
        };
        self.push(op, version);
        Ok(())
    }
}

impl Bound {
    fn parse(text: &str) -> Result<Self, String> {
        let bare = text.strip_prefix(['v', 'V']).unwrap_or(text);
        let unread = || format!("{bare:?} is not a release version");
        let series = branch_series(bare);
        let version = bare.split('+').next().unwrap_or(bare);
        let end = version
            .find(|ch: char| ch != '.' && !ch.is_ascii_digit())
            .unwrap_or(version.len());
        let (digits, modifier) = version.split_at(end);
        let numbers = match series {
            Some(numbers) => numbers,
            None if modifier.is_empty() => digits,
            None => digits.strip_suffix('.').unwrap_or(digits),
        };
        let mut parts = numbers
            .split('.')
            .map(|part| part.parse().ok())
            .collect::<Option<Vec<u64>>>()
            .ok_or_else(unread)?;
        if parts.len().saturating_add(usize::from(series.is_some())) > PARTS {
            return Err(format!("{bare:?} has more than four parts"));
        }
        let (exact, lower) = if series.is_some() {
            let written = parts.len();
            parts.resize(PARTS, BRANCH);
            let newest = ComposerVersion::dev(parts.clone());
            parts.truncate(written);
            (newest.clone(), newest)
        } else {
            ComposerVersion::parse(bare)
                .zip(ComposerVersion::parse_lower_bound(bare))
                .ok_or_else(unread)?
        };
        Ok(Self {
            exact,
            lower,
            modified: series.is_some() || !modifier.is_empty(),
            parts,
            series: series.is_some(),
        })
    }
}

impl Point {
    const fn is_dev(&self) -> bool {
        match self {
            Self::Branch(_) => true,
            Self::Version(version) => version.is_dev(),
        }
    }

    fn read(text: &str) -> Option<Self> {
        if let Some(name) = branch_name(text) {
            return Some(Self::Branch(name.to_owned()));
        }
        let version = without_reference(text);
        if branch_series(version).is_some() {
            return Bound::parse(version)
                .ok()
                .map(|bound| Self::Version(bound.exact));
        }
        ComposerVersion::parse(version).map(Self::Version)
    }
}

fn above(parts: &[u64], fixed: usize) -> ComposerVersion {
    let mut next: Vec<u64> = parts.iter().copied().take(fixed).collect();
    if let Some(last) = next.last_mut() {
        *last = last.saturating_add(1);
    }
    ComposerVersion::dev(next)
}

fn branch_name(text: &str) -> Option<&str> {
    let name = without_reference(text);
    if let Some(branch) = name.strip_prefix("dev-") {
        return Some(branch);
    }
    name.strip_suffix("-dev").filter(|branch| {
        !branch
            .strip_prefix(['v', 'V'])
            .unwrap_or(branch)
            .starts_with(|ch: char| ch.is_ascii_digit())
    })
}

fn branch_series(text: &str) -> Option<&str> {
    let series = text.strip_suffix("dev")?;
    series
        .strip_suffix(['.', '-'])
        .unwrap_or(series)
        .strip_suffix(['*', 'x', 'X'])?
        .strip_suffix('.')
}

fn compatible(left: &Comparator, right: &Comparator) -> bool {
    match (left.0, right.0) {
        (Op::Eq, op) => holds(&left.1, op, &right.1),
        (op, Op::Eq) => holds(&right.1, op, &left.1),
        (Op::Ge, Op::Le) => holds(&left.1, Op::Le, &right.1),
        (Op::Le, Op::Ge) => holds(&left.1, Op::Ge, &right.1),
        (Op::Ge | Op::Gt, Op::Le | Op::Lt) => holds(&left.1, Op::Lt, &right.1),
        (Op::Le | Op::Lt, Op::Ge | Op::Gt) => holds(&left.1, Op::Gt, &right.1),
        (Op::Ne, _)
        | (_, Op::Ne)
        | (Op::Ge | Op::Gt, Op::Ge | Op::Gt)
        | (Op::Le | Op::Lt, Op::Le | Op::Lt) => true,
    }
}

fn holds(left: &Point, op: Op, right: &Point) -> bool {
    match (op, left, right) {
        (Op::Eq, _, _) => left == right,
        (Op::Ne, _, _) => left != right,
        (_, Point::Branch(_), _) | (_, _, Point::Branch(_)) => false,
        (Op::Ge, Point::Version(one), Point::Version(two)) => one >= two,
        (Op::Gt, Point::Version(one), Point::Version(two)) => one > two,
        (Op::Le, Point::Version(one), Point::Version(two)) => one <= two,
        (Op::Lt, Point::Version(one), Point::Version(two)) => one < two,
    }
}

fn is_wildcard(part: &str) -> bool {
    matches!(part, "*" | "x" | "X")
}

fn wildcard_series(text: &str) -> Option<&str> {
    let (mut series, last) = text.rsplit_once('.')?;
    if !is_wildcard(last) {
        return None;
    }
    while let Some((shorter, part)) = series.rsplit_once('.')
        && is_wildcard(part)
    {
        series = shorter;
    }
    Some(series)
}

fn without_reference(text: &str) -> &str {
    text.split_once('#').map_or(text, |(name, _)| name)
}

fn words(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut pending = String::new();
    for word in text
        .split(|ch: char| ch == ',' || ch.is_whitespace())
        .filter(|word| !word.is_empty())
    {
        pending.push_str(word);
        if !word.chars().all(|ch| matches!(ch, '<' | '>' | '=' | '!')) {
            out.push(mem::take(&mut pending));
        }
    }
    if !pending.is_empty() {
        out.push(pending);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::ComposerConstraint;
    use crate::ComposerVersion;

    fn parse(text: &str) -> ComposerConstraint {
        ComposerConstraint::parse(text).unwrap_or_else(|error| panic!("{text}: {error}"))
    }

    fn release(text: &str) -> ComposerVersion {
        ComposerVersion::parse(text).unwrap_or_else(|| panic!("{text}"))
    }

    #[test]
    fn constraints_split_like_composer() {
        for (text, allowed, refused) in [
            ("^1.0|^2.0", ["1.5", "2.1"], ["0.9", "3.0"]),
            ("^1.0 | ^2.0", ["1.5", "2.1"], ["0.9", "3.0"]),
            ("^1.0 || ^2.0", ["1.5", "2.1"], ["0.9", "3.0"]),
            (">= 1.0 < 2.0", ["1.0", "1.9"], ["0.9", "2.0"]),
            (">=1.0, <2.0", ["1.0", "1.9"], ["0.9", "2.0"]),
            ("!= 1.5 , ^1.0", ["1.0", "1.6"], ["1.5", "2.0"]),
            ("1.0 - 2.0", ["1.0", "2.0.9"], ["0.9", "2.1"]),
            ("1.0 - 2.0.0", ["1.0", "2.0.0"], ["0.9", "2.0.1"]),
            ("^1.2.3", ["1.2.3", "1.9"], ["1.2.2", "2.0"]),
            ("^0.3", ["0.3.0", "0.3.9"], ["0.2.9", "0.4.0"]),
            ("^0.0.3", ["0.0.3", "0.0.3.1"], ["0.0.2", "0.0.4"]),
            ("~1", ["1.0", "1.9"], ["0.9", "2.0"]),
            ("~1.2", ["1.2", "1.9"], ["1.1", "2.0"]),
            ("~1.2.3", ["1.2.3", "1.2.9"], ["1.2.2", "1.3"]),
            ("1.2.*", ["1.2.0", "1.2.9"], ["1.1.9", "1.3"]),
            ("1.x", ["1.0", "1.9"], ["0.9", "2.0"]),
            (">=1.0-dev <2.0-dev", ["1.0", "1.9"], ["0.9", "2.0"]),
            (">1.0 <=2.0", ["1.0.1", "2.0"], ["1.0", "2.0.1"]),
            ("<>1.5 ^1.0", ["1.4", "1.6"], ["1.5", "2.0"]),
            ("v1.2 || ==1.4", ["1.2.0", "1.4.0"], ["1.2.1", "1.5"]),
            ("^1.0@stable", ["1.0", "1.9"], ["0.9", "2.0"]),
            ("^1.0 | 2.0.*@dev", ["1.0", "2.0.9"], ["0.9", "2.1"]),
            ("^8.0.x-dev", ["8.1", "8.9.1"], ["8.0.9", "9.0"]),
            ("^8.0.*-dev", ["8.1", "8.9.1"], ["8.0.9", "9.0"]),
            ("^0.3.x-dev | 2.0", ["2.0", "2.0.0"], ["0.3.9", "0.4"]),
            ("~3.x-dev | 5.*", ["5.0", "5.1"], ["3.9", "4.0"]),
            ("~3.0.x-dev | 5.*", ["5.0", "5.1"], ["3.0.9", "3.1"]),
            (">=3.0.x-dev", ["3.1", "4.0"], ["2.9", "3.0.9"]),
            ("<3.0.x-dev", ["2.9", "3.0.9"], ["3.1", "4.0"]),
            (">=2.4.5,<3.0.x-dev", ["2.4.5", "3.0.1"], ["2.4.4", "3.1"]),
            ("!=1.0.x-dev <2.0", ["1.0.5", "1.1"], ["2.0", "3.0"]),
            ("!=dev-main ^1.0", ["1.0", "1.9"], ["0.9", "2.0"]),
            ("1.0 - 2.0.x-dev", ["1.0", "2.0.9"], ["0.9", "2.1"]),
            ("1.0.x-dev - 2.0", ["1.1", "2.0.9"], ["1.0.9", "2.1"]),
            ("^1.2", ["1.2.0", "1.9.9.9.9"], ["1.1", "2.0-beta1"]),
            ("^1.2", ["1.2-beta1", "1.2-p1"], ["1.1-p1", "2.0-dev"]),
            ("^2.0-beta2", ["2.0-beta2", "2.1"], ["2.0-beta1", "3.0-RC1"]),
            ("~2.0.1-RC1", ["2.0.1-RC1", "2.0.9"], ["2.0.1-b1", "2.1-a1"]),
            ("^0.0.0.5", ["0.0.0.5", "0.0.0.9"], ["0.0.0.4", "0.0.1"]),
            ("^0", ["0.0.1", "0.9"], ["1.0", "1.0-beta1"]),
            (">1.0", ["1.0-p1", "1.0.1"], ["1.0", "1.0-RC1"]),
            ("<=1.0", ["1.0", "1.0-RC1"], ["1.0-p1", "1.0.1"]),
            (">=1.0", ["1.0-alpha1", "1.0"], ["0.9", "0.9-p1"]),
            ("<1.0", ["0.9", "0.9-p1"], ["1.0-alpha1", "1.0"]),
            (
                ">=1.0@beta",
                ["1.0-beta1", "1.0"],
                ["1.0-dev", "1.0-alpha1"],
            ),
            ("1.0 - 2.0-p1", ["1.0-beta1", "2.0-p1"], ["2.0-p2", "2.0.1"]),
            ("1.x.x", ["1.0-beta1", "1.9-p1"], ["0.9", "2.0-beta1"]),
            ("1.0-p1 as 2.0", ["1.0-p1", "1.0.0-pl1"], ["1.0", "2.0"]),
        ] {
            let constraint = parse(text);
            for version in allowed {
                assert!(
                    constraint.allows(&release(version)),
                    "{text} allows {version}"
                );
            }
            for version in refused {
                assert!(
                    !constraint.allows(&release(version)),
                    "{text} refuses {version}"
                );
            }
        }
    }

    #[test]
    fn text_that_composer_cannot_read_is_an_error() {
        for (text, want) in [
            (">dev-main", "\"dev-main\" is not a release version"),
            ("^1.x.x-dev", "\"1.x.x-dev\" is not a release version"),
            ("^1.x", "\"1.x\" is not a release version"),
            ("1.2.*-beta1", "\"1.2.*-beta1\" is not a release version"),
            ("1.2.3.4.*", "\"1.2.3.4.*\" is not a release version"),
            ("1.x.5", "\"1.x.5\" is not a release version"),
            ("~>1.0", "\">1.0\" is not a release version"),
            (
                "^1.2.3.4.x-dev",
                "\"1.2.3.4.x-dev\" has more than four parts",
            ),
            ("1.2.3.4.5", "\"1.2.3.4.5\" has more than four parts"),
            ("^1.0 ||", "\"^1.0 ||\" has an empty alternative"),
            ("^one", "\"one\" is not a release version"),
            (">=", "\"\" is not a release version"),
            ("^1.0-foo", "\"1.0-foo\" is not a release version"),
            (
                "^1.0@soon",
                "\"^1.0@soon\" does not name a stability after \"@\"",
            ),
        ] {
            assert_eq!(
                ComposerConstraint::parse(text),
                Err(want.to_owned()),
                "{text}"
            );
        }
    }

    #[test]
    fn a_branch_is_named_and_can_be_left_out() {
        for (text, branch, only) in [
            ("dev-main", Some("dev-main"), true),
            ("2.0.x-dev", Some("2.0.x-dev"), true),
            ("=2.0.x-dev", Some("=2.0.x-dev"), true),
            ("2.0-dev", Some("2.0-dev"), true),
            ("dev-main#0a1b2c", Some("dev-main#0a1b2c"), true),
            ("2.0.x-dev as 2.0.0", Some("2.0.x-dev"), true),
            ("^1.0 || feature-dev", Some("feature-dev"), false),
            ("^2.0.x-dev", None, false),
            ("!=dev-main", None, false),
            ("2.0-beta1", None, false),
            ("*", None, false),
        ] {
            let constraint = parse(text);
            assert_eq!(constraint.branch(), branch, "{text}");
            assert_eq!(constraint.without_branches().is_empty(), only, "{text}");
        }
    }

    #[test]
    fn a_constraint_asks_for_its_least_stable_flag_or_else_its_least_stable_version() {
        for (text, want) in [
            ("^1.0", None),
            ("^1.0@stable", None),
            ("1.0-p1", None),
            ("1.2.*", None),
            ("@dev", Some("dev")),
            ("^1.0@DEV", Some("dev")),
            ("^1.0@alpha", Some("alpha")),
            ("*@beta", Some("beta")),
            ("^1.0@RC", Some("RC")),
            ("^1.0@rc || ^2.0@beta", Some("beta")),
            ("^1.0 || 2.0.*@RC", Some("RC")),
            ("^1.0-beta1", Some("beta")),
            ("~1.0.1-a2", Some("alpha")),
            ("1.0-RC1", Some("RC")),
            (">=1.0 <2.0-dev", Some("dev")),
            ("^1.0.x-dev", Some("dev")),
            ("^1.0-RC1 || ^2.0-beta1", Some("beta")),
            ("^1.0-beta1@stable", None),
            ("^1.0-beta1 || ^2.0@RC", Some("RC")),
            ("1.0-beta1 - 2.0", None),
        ] {
            assert_eq!(parse(text).prerelease(), want, "{text}");
        }
    }

    #[test]
    fn a_locked_branch_meets_only_its_own_name_or_a_range_of_its_series() {
        for (text, locked, want) in [
            ("dev-main", "dev-main", Some(true)),
            ("main-dev", "dev-main", Some(true)),
            ("dev-main#0a1b2c", "dev-main", Some(true)),
            ("dev-main", "dev-next", Some(false)),
            (">=1.0", "dev-main", Some(false)),
            ("!=dev-main", "dev-main", Some(false)),
            ("!=1.0", "dev-main", Some(true)),
            ("*", "dev-main", Some(true)),
            ("2.0.x-dev", "2.0.x-dev", Some(true)),
            ("^2.0", "2.1.x-dev", Some(true)),
            ("^2.0", "3.x-dev", Some(false)),
            ("^2.0", "v2.1.0", Some(true)),
            ("*", "main", None),
        ] {
            assert_eq!(parse(text).allows_locked(locked), want, "{text} {locked}");
        }
    }

    #[test]
    fn ranges_overlap_when_a_version_meets_both() {
        for (left, right, want) in [
            ("^1.0", "1.2", true),
            ("^1.0", "2.0-beta1", false),
            ("^1.0", ">=2.0", false),
            ("<=1.0", ">=1.0", true),
            ("<=1.0", ">1.0", false),
            ("!=1.0", "1.0", false),
            ("^1.0 || ^3.0", "3.1.*", true),
            ("dev-main", "dev-main", true),
            ("dev-main", ">=1.0", false),
        ] {
            assert_eq!(parse(left).overlaps(&parse(right)), want, "{left} {right}");
            assert_eq!(parse(right).overlaps(&parse(left)), want, "{right} {left}");
        }
    }
}
