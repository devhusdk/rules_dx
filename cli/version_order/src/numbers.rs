#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct Numbers(Vec<u64>);

impl Numbers {
    pub(crate) fn new(mut parts: Vec<u64>) -> Self {
        while parts.last() == Some(&0) {
            let _last = parts.pop();
        }
        Self(parts)
    }

    #[must_use]
    #[inline]
    pub fn parse(text: &str, separators: &[char]) -> Option<Self> {
        text.split(separators)
            .map(|part| part.parse().ok())
            .collect::<Option<Vec<_>>>()
            .map(Self::new)
    }
}

#[cfg(test)]
mod tests {
    use super::Numbers;

    #[test]
    fn parts_compare_as_numbers_and_trailing_zeros_do_not_count() {
        let parse = |text| Numbers::parse(text, &['.', '-']).unwrap_or_else(|| panic!("{text}"));
        assert!(parse("1.9.3") < parse("1.10"));
        assert!(parse("1.2-3") < parse("1.2.9"));
        assert!(parse("1.0") < parse("1.0.1"));
        assert_eq!(parse("1.0"), parse("1.0.0.0"));
        for text in ["", "1.", "1..2", "1.x", "1_2", "99999999999999999999"] {
            assert_eq!(Numbers::parse(text, &['.', '-']), None, "{text:?}");
        }
    }
}
