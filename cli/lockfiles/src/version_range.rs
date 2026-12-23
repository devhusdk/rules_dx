use crate::is_version;

type Parsed<'text> = Option<(Vec<&'text str>, &'text str)>;

pub(crate) fn exact(text: &str) -> Option<Vec<&str>> {
    let (found, rest) = union(text.trim_start())?;
    rest.is_empty().then_some(found)
}

fn union(text: &str) -> Parsed<'_> {
    let (mut found, mut rest) = intersection(text)?;
    let mut pinned = !found.is_empty();
    while let Some(next) = rest.strip_prefix("||") {
        let (more, after) = intersection(next.trim_start())?;
        pinned &= !more.is_empty();
        found.extend(more);
        rest = after;
    }
    if !pinned {
        found.clear();
    }
    Some((found, rest))
}

fn intersection(text: &str) -> Parsed<'_> {
    let (mut found, mut rest) = factor(text)?;
    while let Some(next) = rest.strip_prefix("&&") {
        let (_, after) = factor(next.trim_start())?;
        found.clear();
        rest = after;
    }
    Some((found, rest))
}

fn factor(text: &str) -> Parsed<'_> {
    if let Some(inner) = text.strip_prefix('(') {
        let (found, rest) = union(inner.trim_start())?;
        return Some((found, rest.strip_prefix(')')?.trim_start()));
    }
    if let Some(rest) = ["-any", "-none"]
        .iter()
        .find_map(|word| text.strip_prefix(word))
    {
        return Some((Vec::new(), rest.trim_start()));
    }
    let (operator, operand) = ["^>=", "==", ">=", "<=", ">", "<"]
        .iter()
        .find_map(|&operator| Some((operator, text.strip_prefix(operator)?.trim_start())))?;
    let (versions, rest) = match operand.strip_prefix('{') {
        Some(list) if matches!(operator, "==" | "^>=") => {
            let (set, rest) = list.split_once('}')?;
            let versions: Vec<_> = set.split(',').map(str::trim).collect();
            (
                versions
                    .iter()
                    .all(|version| is_version(version))
                    .then_some(versions)?,
                rest,
            )
        }
        _ => {
            let end = operand
                .find(|ch: char| !(ch.is_ascii_alphanumeric() || matches!(ch, '.' | '*' | '-')))
                .unwrap_or(operand.len());
            let (written, rest) = operand.split_at_checked(end)?;
            (version(operator, written)?, rest)
        }
    };
    Some((
        if operator == "==" {
            versions
        } else {
            Vec::new()
        },
        rest.trim_start(),
    ))
}

fn version<'text>(operator: &str, written: &'text str) -> Option<Vec<&'text str>> {
    if let Some(prefix) = written.strip_suffix(".*") {
        return (operator == "==" && is_version(prefix)).then(Vec::new);
    }
    let mut parts = written.split('-');
    let number = parts.next().filter(|number| is_version(number))?;
    parts
        .all(|tag| !tag.is_empty() && tag.chars().all(|ch| ch.is_ascii_alphanumeric()))
        .then(|| vec![number])
}

#[cfg(test)]
mod tests {
    use super::exact;

    #[test]
    fn a_range_lists_the_versions_it_pins() {
        for (text, want) in [
            ("==1.0", Some(vec!["1.0"])),
            ("== 1.0-old", Some(vec!["1.0"])),
            ("(==1.0) || ==1.1", Some(vec!["1.0", "1.1"])),
            ("=={1.0, 1.1}", Some(vec!["1.0", "1.1"])),
            ("== { 1.0 } || ==2", Some(vec!["1.0", "2"])),
            ("==1.0 || >=2", Some(vec![])),
            ("==1.0 && >=1", Some(vec![])),
            ("==1.*", Some(vec![])),
            ("^>={1.0, 1.1}", Some(vec![])),
            (">=1 && (<2 || >3)", Some(vec![])),
            ("-any", Some(vec![])),
            ("-none", Some(vec![])),
            ("==1.0)", None),
            ("(==1.0", None),
            ("==1.0 ==1.1", None),
            ("==1.0 ||", None),
            ("&& ==1.0", None),
            ("=={1.0, 1.1", None),
            ("=={1.0,}", None),
            ("=={}", None),
            (">={1.0}", None),
            ("==*", None),
            (">=1.*", None),
            ("==1..0", None),
            ("==1.0-", None),
            ("===1.0", None),
            ("==", None),
            ("1.0", None),
            ("", None),
        ] {
            assert_eq!(exact(text), want, "{text}");
        }
    }
}
