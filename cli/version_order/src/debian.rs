use crate::OpamVersion;
use core::cmp::Ordering;

#[derive(Clone, Copy, Debug)]
pub struct DebianVersion<'a>(&'a str);

impl<'a> DebianVersion<'a> {
    #[must_use]
    #[inline]
    pub const fn new(text: &'a str) -> Self {
        Self(text)
    }

    fn parts(self) -> (OpamVersion<'a>, OpamVersion<'a>) {
        let (epoch, rest) = self.0.split_once(':').unwrap_or(("0", self.0));
        (OpamVersion::new(epoch), OpamVersion::new(rest))
    }
}

impl Ord for DebianVersion<'_> {
    #[inline]
    fn cmp(&self, other: &Self) -> Ordering {
        self.parts().cmp(&other.parts())
    }
}

impl PartialOrd for DebianVersion<'_> {
    #[inline]
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl PartialEq for DebianVersion<'_> {
    #[inline]
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other).is_eq()
    }
}

impl Eq for DebianVersion<'_> {}

#[cfg(test)]
mod tests {
    use super::DebianVersion;

    #[test]
    fn versions_order_as_in_dpkg() {
        for (lower, higher) in [
            ("2.35-0ubuntu3.4", "2.35-0ubuntu3.11"),
            ("2.35-0ubuntu3", "2.35-0ubuntu3.1"),
            ("9.9", "1:1.0"),
            ("1:2.0", "2:1.0"),
            ("9:1.0", "10:1.0"),
            ("12.3.0-1ubuntu1~22.04", "12.3.0-1ubuntu1"),
            ("12.3.0-1ubuntu1~22.04", "12.3.0-1ubuntu1~22.04.2"),
        ] {
            assert!(
                DebianVersion::new(lower) < DebianVersion::new(higher),
                "{lower} and {higher}"
            );
        }
        assert_eq!(DebianVersion::new("0:1.0-1"), DebianVersion::new("1.0-1"));
    }
}
