use core::cmp::Ordering;

#[must_use]
#[inline]
pub fn compare_module_versions(left_value: &str, second: &str) -> Ordering {
    fn split(version: &str) -> (Vec<&str>, Option<Vec<&str>>) {
        let core = version.split_once('+').map_or(version, |(head, _)| head);
        let (release, pre) = match core.split_once('-') {
            Some((release, pre)) => (release, Some(pre.split('.').collect())),
            None => (core, None),
        };
        (release.split('.').collect(), pre)
    }
    fn identifier(left_value: &str, second: &str) -> Ordering {
        let digits = |text_value: &str| {
            !text_value.is_empty() && text_value.bytes().all(|ch| ch.is_ascii_digit())
        };
        match (digits(left_value), digits(second)) {
            (true, true) => {
                let (left_digits, right_digits) = (
                    left_value.trim_start_matches('0'),
                    second.trim_start_matches('0'),
                );
                left_digits
                    .len()
                    .cmp(&right_digits.len())
                    .then_with(|| left_digits.cmp(right_digits))
                    .then_with(|| left_value.cmp(second))
            }
            (true, false) => Ordering::Less,
            (false, true) => Ordering::Greater,
            (false, false) => left_value.cmp(second),
        }
    }
    fn identifiers(left_value: &[&str], second: &[&str]) -> Ordering {
        for (x, y) in left_value.iter().zip(second) {
            let order = identifier(x, y);
            if order != Ordering::Equal {
                return order;
            }
        }
        left_value.len().cmp(&second.len())
    }
    match (left_value.is_empty(), second.is_empty()) {
        (true, true) => return Ordering::Equal,
        (true, false) => return Ordering::Greater,
        (false, true) => return Ordering::Less,
        (false, false) => {}
    }
    let (release_a, pre_a) = split(left_value);
    let (release_b, pre_b) = split(second);
    identifiers(&release_a, &release_b).then_with(|| match (pre_a, pre_b) {
        (None, None) => Ordering::Equal,
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (Some(x), Some(y)) => identifiers(&x, &y),
    })
}
