use core::cmp::Ordering;

#[derive(Clone, Copy, Debug)]
pub struct OpamVersion<'a>(&'a str);

impl<'a> OpamVersion<'a> {
    #[must_use]
    #[inline]
    pub const fn new(text: &'a str) -> Self {
        Self(text)
    }
}

impl Ord for OpamVersion<'_> {
    #[inline]
    fn cmp(&self, other: &Self) -> Ordering {
        let (left, left_revision) = split_revision(self.0);
        let (right, right_revision) = split_revision(other.0);
        compare_part(left, right).then_with(|| compare_part(left_revision, right_revision))
    }
}

impl PartialOrd for OpamVersion<'_> {
    #[inline]
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl PartialEq for OpamVersion<'_> {
    #[inline]
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other).is_eq()
    }
}

impl Eq for OpamVersion<'_> {}

fn split_revision(version: &str) -> (&str, &str) {
    version.rsplit_once('-').unwrap_or((version, ""))
}

fn compare_part(mut left: &str, mut right: &str) -> Ordering {
    while !left.is_empty() || !right.is_empty() {
        let (left_text, left_tail) = split_run(left, |ch| !ch.is_ascii_digit());
        let (right_text, right_tail) = split_run(right, |ch| !ch.is_ascii_digit());
        let (left_digits, left_rest) = split_run(left_tail, |ch| ch.is_ascii_digit());
        let (right_digits, right_rest) = split_run(right_tail, |ch| ch.is_ascii_digit());
        let order = compare_text(left_text, right_text)
            .then_with(|| compare_digits(left_digits, right_digits));
        if order != Ordering::Equal {
            return order;
        }
        (left, right) = (left_rest, right_rest);
    }
    Ordering::Equal
}

#[derive(Eq, Ord, PartialEq, PartialOrd)]
enum Weight {
    Tilde,
    End,
    Letter(char),
    Other(char),
}

fn compare_text(left: &str, right: &str) -> Ordering {
    let weights = |text: &str| {
        text.chars()
            .map(|ch| match ch {
                '~' => Weight::Tilde,
                _ if ch.is_ascii_alphabetic() => Weight::Letter(ch),
                _ => Weight::Other(ch),
            })
            .chain([Weight::End])
            .collect::<Vec<_>>()
    };
    weights(left).cmp(&weights(right))
}

fn compare_digits(left: &str, right: &str) -> Ordering {
    let (left_number, right_number) = (left.trim_start_matches('0'), right.trim_start_matches('0'));
    left_number
        .len()
        .cmp(&right_number.len())
        .then_with(|| left_number.cmp(right_number))
}

fn split_run(text: &str, keep: impl Fn(char) -> bool) -> (&str, &str) {
    text.split_at(text.find(|ch| !keep(ch)).unwrap_or(text.len()))
}

#[cfg(test)]
mod tests {
    use super::OpamVersion;

    #[test]
    fn versions_order_as_in_opam() {
        for (lower, higher) in [
            ("0.8.5", "0.8.10"),
            ("1.0~rc1", "1.0"),
            ("1.0~~", "1.0~"),
            ("1.0~beta1", "1.0~rc1"),
            ("1.0", "1.0a"),
            ("1.0a", "1.0+x"),
            ("2.0", "2.0+dev"),
            ("2.0+dev", "2.1.0"),
            ("1.0-2", "1.0+x"),
            ("1.0-2", "1.0.1"),
            ("1.0-2", "1.0-10"),
            ("1.0-10", "1.0-9-1"),
            ("1.0-~rc1", "1.0"),
            ("1.0", "1.0-1"),
            ("v0.16.0", "v0.17.0"),
            ("1.99999999999999999999", "1.100000000000000000000"),
        ] {
            assert!(
                OpamVersion::new(lower) < OpamVersion::new(higher),
                "{lower} and {higher}"
            );
        }
        for (left, right) in [
            ("4.14.1", "4.14.1"),
            ("1.0", "1.00"),
            ("1.01", "1.1"),
            ("1.0-0", "1.0"),
        ] {
            assert_eq!(OpamVersion::new(left), OpamVersion::new(right));
        }
    }
}
