/// Coverage excluded tags.
pub const COVERAGE_EXCLUDED_TAGS: [&str; 4] = [
    "no-coverage",
    "dx-no-coverage-collector",
    "manual",
    "resources:nested_bazel:1",
];

const TAG_FILTERS: &str = "--test_tag_filters";

/// Tag filter.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TagFilter {
    excluded: Vec<String>,
    included: Vec<String>,
}

impl TagFilter {
    /// Admits.
    #[must_use]
    #[inline]
    pub fn admits(&self, tags: &[String]) -> bool {
        let has = |wanted: &String| tags.iter().any(|tag| tag == wanted);
        (self.included.is_empty() || self.included.iter().any(has))
            && !self.excluded.iter().any(has)
    }
    /// From options.
    #[must_use]
    #[inline]
    pub fn from_options(options: &[String]) -> Self {
        let mut value: Option<&str> = None;
        let mut tokens = options.iter();
        while let Some(token) = tokens.next() {
            let inline = token
                .strip_prefix(TAG_FILTERS)
                .and_then(|rest| rest.strip_prefix('='));
            if inline.is_some() {
                value = inline;
            }
            if inline.is_none() && token == TAG_FILTERS {
                value = tokens.next().map(String::as_str);
            }
        }
        Self::parse(value.unwrap_or_default())
    }

    fn parse(value: &str) -> Self {
        let mut filter = Self::default();
        for tag in value
            .split(',')
            .map(str::trim)
            .filter(|tag| !tag.is_empty())
        {
            match tag.strip_prefix('-') {
                Some(excluded) => filter.excluded.push(excluded.to_owned()),
                None => filter.included.push(tag.to_owned()),
            }
        }
        filter
    }

    fn render(&self) -> String {
        self.included
            .iter()
            .cloned()
            .chain(self.excluded.iter().map(|tag| format!("-{tag}")))
            .collect::<Vec<_>>()
            .join(",")
    }
}

/// Takes coverage.
#[must_use]
#[inline]
pub fn takes_coverage(tags: &[String]) -> bool {
    !tags
        .iter()
        .any(|tag| COVERAGE_EXCLUDED_TAGS.contains(&tag.as_str()))
}

/// Exclude tags.
#[must_use]
#[inline]
pub fn exclude_tags(options: &[String], excluded: &[&str]) -> Vec<String> {
    let mut filter = TagFilter::from_options(options);
    for tag in excluded {
        if !filter.excluded.iter().any(|have| have == tag) {
            filter.excluded.push((*tag).to_owned());
        }
    }
    with_filter(options, &filter)
}

/// Require tags.
#[must_use]
#[inline]
pub fn require_tags(options: &[String], included: &[&str]) -> Option<Vec<String>> {
    let mut filter = TagFilter::from_options(options);
    if !filter.included.is_empty() {
        return None;
    }
    filter.included = included.iter().map(|tag| (*tag).to_owned()).collect();
    Some(with_filter(options, &filter))
}

fn with_filter(options: &[String], filter: &TagFilter) -> Vec<String> {
    let mut kept = Vec::with_capacity(options.len().saturating_add(1));
    let mut tokens = options.iter();
    while let Some(token) = tokens.next() {
        if token == TAG_FILTERS {
            let _skipped = tokens.next();
            continue;
        }
        if token
            .strip_prefix(TAG_FILTERS)
            .is_some_and(|rest| rest.starts_with('='))
        {
            continue;
        }
        kept.push(token.clone());
    }
    kept.push(format!("{TAG_FILTERS}={}", filter.render()));
    kept
}

#[cfg(test)]
mod tests {
    use super::*;

    fn strings(items: &[&str]) -> Vec<String> {
        items.iter().map(|item| (*item).to_owned()).collect()
    }

    #[test]
    fn coverage_skips_tests_with_an_excluded_tag() {
        assert!(takes_coverage(&strings(&["small", "network"])));
        for tag in COVERAGE_EXCLUDED_TAGS {
            assert!(!takes_coverage(&strings(&["a", tag])), "{tag}");
        }
        assert!(takes_coverage(&strings(&["no-coverage-please"])));
    }

    #[test]
    fn the_last_tag_filter_wins() {
        let filter = TagFilter::from_options(&strings(&[
            "--keep_going",
            "--test_tag_filters=-a",
            "--test_tag_filters",
            "b,-c",
        ]));
        assert!(filter.admits(&strings(&["b"])));
        assert!(!filter.admits(&strings(&["b", "c"])));
        assert!(!filter.admits(&strings(&["a"])));
        assert!(TagFilter::from_options(&[]).admits(&[]));
    }

    #[test]
    fn excluded_tags_merge_into_one_filter_after_the_other_options() {
        let merged = exclude_tags(
            &strings(&[
                "--test_tag_filters=-network-consumer,-audit",
                "--keep_going",
                "--test_tag_filters",
                "smoke,-audit",
            ]),
            &["manual", "audit"],
        );
        assert_eq!(
            merged,
            strings(&["--keep_going", "--test_tag_filters=smoke,-audit,-manual"])
        );
        assert_eq!(
            exclude_tags(&strings(&["--jobs=4"]), &["manual"]),
            strings(&["--jobs=4", "--test_tag_filters=-manual"])
        );
    }

    #[test]
    fn requiring_tags_replaces_exclusions_and_refuses_a_user_include_filter() {
        for (name, options, expected) in [
            (
                "no filter",
                strings(&["--keep_going"]),
                Some(strings(&["--keep_going", "--test_tag_filters=manual,slow"])),
            ),
            (
                "exclusions only",
                strings(&["--test_tag_filters=-audit", "--keep_going"]),
                Some(strings(&[
                    "--keep_going",
                    "--test_tag_filters=manual,slow,-audit",
                ])),
            ),
            ("inline include", strings(&["--test_tag_filters=foo"]), None),
            (
                "split include",
                strings(&["--test_tag_filters", "foo,-audit"]),
                None,
            ),
        ] {
            assert_eq!(
                require_tags(&options, &["manual", "slow"]),
                expected,
                "{name}"
            );
        }
    }
}
