pub const COVERAGE_EXCLUDED_TAGS: [&str; 4] = [
    "no-coverage",
    "dx-no-coverage-collector",
    "manual",
    "resources:nested_bazel:1",
];

const TAG_FILTERS: &str = "--test_tag_filters";

#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct TagFilter {
    excluded: Vec<String>,
    included: Vec<String>,
}

impl TagFilter {
    fn from_options(options: &[String]) -> Self {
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

#[must_use]
#[inline]
pub fn with_tags_of(options: &[String], filtered: &[String]) -> Vec<String> {
    let filter = TagFilter::from_options(filtered);
    if filter == TagFilter::from_options(options) {
        return options.to_vec();
    }
    with_filter(options, &filter)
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
    use dx_testing::cli::strings;

    #[test]
    fn the_last_tag_filter_wins() {
        let filter = TagFilter::from_options(&strings(&[
            "--keep_going",
            "--test_tag_filters=-a",
            "--test_tag_filters",
            "b,-c",
        ]));
        assert_eq!(
            filter,
            TagFilter {
                excluded: strings(&["c"]),
                included: strings(&["b"]),
            }
        );
        assert_eq!(TagFilter::from_options(&[]), TagFilter::default());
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
    fn options_take_over_another_tag_filter_only_when_it_differs() {
        let options = strings(&["--test_tag_filters=-audit", "--jobs=4"]);
        assert_eq!(with_tags_of(&options, &options), options);
        assert_eq!(
            with_tags_of(&options, &strings(&["--test_tag_filters=manual,-audit"])),
            strings(&["--jobs=4", "--test_tag_filters=manual,-audit"])
        );
        assert_eq!(with_tags_of(&[], &[]), Vec::<String>::new());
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
