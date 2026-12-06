use crate::vuln::VersionScope;
use core::cmp::Ordering;

#[derive(Clone, Debug, Eq, PartialEq)]
enum Segment {
    Num(u128),
    Text(String),
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct GemVersion {
    segments: Vec<Segment>,
}

impl GemVersion {
    fn bump(&self) -> Option<Self> {
        let mut segments = self.segments.clone();
        while matches!(segments.last(), Some(&Segment::Text(_))) {
            let _last = segments.pop();
        }
        if segments.len() > 1 {
            let _last = segments.pop();
        }
        match segments.last_mut()? {
            &mut Segment::Num(ref mut value) => *value = value.checked_add(1)?,
            &mut Segment::Text(_) => return None,
        }
        Some(Self { segments })
    }

    fn canonical(&self) -> Vec<Segment> {
        let split = self
            .segments
            .iter()
            .position(|segment| matches!(segment, &Segment::Text(_)))
            .unwrap_or(self.segments.len());
        let (head_part, tail_part) = self.segments.split_at_checked(split).unwrap_or_default();
        let mut head = head_part.to_vec();
        let mut tail = tail_part.to_vec();
        for part in [&mut head, &mut tail] {
            while matches!(part.last(), Some(&Segment::Num(0))) {
                let _last = part.pop();
            }
        }
        head.extend(tail);
        head
    }

    fn compare(&self, other: &Self) -> Ordering {
        let left = self.canonical();
        let right = other.canonical();
        let zero = Segment::Num(0);
        for index in 0..left.len().max(right.len()) {
            let left_seg = left.get(index).unwrap_or(&zero);
            let right_seg = right.get(index).unwrap_or(&zero);
            let order = match (left_seg, right_seg) {
                (&Segment::Num(lhs), &Segment::Num(rhs)) => lhs.cmp(&rhs),
                (Segment::Text(lhs), Segment::Text(rhs)) => lhs.cmp(rhs),
                (&Segment::Text(_), &Segment::Num(_)) => Ordering::Less,
                (&Segment::Num(_), &Segment::Text(_)) => Ordering::Greater,
            };
            if order != Ordering::Equal {
                return order;
            }
        }
        Ordering::Equal
    }
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum Op {
    Eq,
    Ge,
    Gt,
    Le,
    Lt,
    Ne,
    Pessimistic,
}

#[must_use]
pub(crate) fn split_gem_lock_version(text: &str) -> (&str, Option<&str>) {
    match text.split_once('-') {
        Some((version, platform)) if !platform.is_empty() => (version, Some(platform)),
        _ => (text, None),
    }
}

fn parse_gem_version(text: &str) -> Option<GemVersion> {
    let text_trimmed = text.trim();
    if text_trimmed.is_empty() || text_trimmed.len() > 256 {
        return None;
    }
    let (core, pre) = match text_trimmed.split_once('-') {
        Some((core, pre)) => (core, Some(pre)),
        None => (text_trimmed, None),
    };
    let mut pieces = core.split('.');
    let first = pieces.next()?;
    if first.is_empty() || !first.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let mut raw: Vec<&str> = vec![first];
    for piece in pieces {
        if piece.is_empty() || !piece.bytes().all(|byte| byte.is_ascii_alphanumeric()) {
            return None;
        }
        raw.push(piece);
    }
    let mut pre_pieces: Vec<&str> = Vec::new();
    if let Some(pre_text) = pre {
        for piece in pre_text.split('.') {
            if piece.is_empty()
                || !piece
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
            {
                return None;
            }
            pre_pieces.push(piece);
        }
    }
    let mut segments = Vec::new();
    for piece in &raw {
        push_segments(piece, &mut segments)?;
    }
    if pre.is_some() {
        segments.push(Segment::Text("pre".to_owned()));
        for piece in &pre_pieces {
            push_segments(piece, &mut segments)?;
        }
    }
    Some(GemVersion { segments })
}

fn push_segments(piece: &str, out: &mut Vec<Segment>) -> Option<()> {
    let bytes = piece.as_bytes();
    let mut start: usize = 0;
    while let Some(first) = bytes.get(start) {
        let digit = first.is_ascii_digit();
        let mut end = start;
        while bytes
            .get(end)
            .is_some_and(|byte| byte.is_ascii_digit() == digit)
        {
            end = end.saturating_add(1);
        }
        let run = piece.get(start..end)?;
        if digit {
            out.push(Segment::Num(run.parse().ok()?));
        } else if run.bytes().all(|byte| byte.is_ascii_alphabetic()) {
            out.push(Segment::Text(run.to_owned()));
        }
        start = end;
    }
    Some(())
}

fn parse_requirement(scope: &str) -> Option<Vec<(Op, GemVersion)>> {
    if scope.len() > 4096 {
        return None;
    }
    let mut out = Vec::new();
    for part in scope.split(',') {
        let part_trimmed = part.trim();
        if part_trimmed.is_empty() {
            return None;
        }
        let (op, rest) = if let Some(rest) = part_trimmed.strip_prefix(">=") {
            (Op::Ge, rest)
        } else if let Some(rest) = part_trimmed.strip_prefix("<=") {
            (Op::Le, rest)
        } else if let Some(rest) = part_trimmed.strip_prefix("!=") {
            (Op::Ne, rest)
        } else if let Some(rest) = part_trimmed.strip_prefix("~>") {
            (Op::Pessimistic, rest)
        } else if let Some(rest) = part_trimmed.strip_prefix('>') {
            (Op::Gt, rest)
        } else if let Some(rest) = part_trimmed.strip_prefix('<') {
            (Op::Lt, rest)
        } else if let Some(rest) = part_trimmed.strip_prefix('=') {
            (Op::Eq, rest)
        } else {
            (Op::Eq, part_trimmed)
        };
        out.push((op, parse_gem_version(rest)?));
    }
    Some(out)
}

fn satisfies(op: Op, bound: &GemVersion, version: &GemVersion) -> Option<bool> {
    let order = version.compare(bound);
    Some(match op {
        Op::Eq => order == Ordering::Equal,
        Op::Ne => order != Ordering::Equal,
        Op::Gt => order == Ordering::Greater,
        Op::Lt => order == Ordering::Less,
        Op::Ge => order != Ordering::Less,
        Op::Le => order != Ordering::Greater,
        Op::Pessimistic => {
            order != Ordering::Less && version.compare(&bound.bump()?) == Ordering::Less
        }
    })
}

#[must_use]
pub(crate) fn ruby_assess(scope: &str, version: &str, platform: Option<&str>) -> VersionScope {
    let scope_trimmed = scope.trim();
    let version_trimmed = version.trim();
    if scope_trimmed.is_empty() || version_trimmed.is_empty() {
        return VersionScope::Unaffected;
    }
    let display = match platform {
        Some(name) => format!("{version_trimmed}-{name}"),
        None => version_trimmed.to_owned(),
    };
    if scope_trimmed == version_trimmed || scope_trimmed == display {
        return VersionScope::Affected;
    }
    if scope_trimmed == "*" {
        return VersionScope::Affected;
    }
    let Some(requirement) = parse_requirement(scope_trimmed) else {
        return VersionScope::Incomplete;
    };
    let Some(locked) = parse_gem_version(version_trimmed) else {
        return VersionScope::Incomplete;
    };
    for entry in &requirement {
        let (op, bound) = (&entry.0, &entry.1);
        match satisfies(*op, bound, &locked) {
            Some(true) => {}
            Some(false) => return VersionScope::Unaffected,
            None => return VersionScope::Incomplete,
        }
    }
    VersionScope::Affected
}

#[cfg(test)]
#[must_use]
/// Ruby in scope.
#[inline]
pub(crate) fn ruby_in_scope(scope: &str, version: &str) -> bool {
    let (bare, platform) = split_gem_lock_version(version.trim());
    ruby_assess(scope, bare, platform) == VersionScope::Affected
}
