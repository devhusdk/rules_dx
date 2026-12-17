use super::RuleGraph;
use super::records::is_test_kind;
use std::collections::HashSet;

impl RuleGraph {
    #[must_use]
    #[inline]
    pub fn tests_of(&self, rules: &[String]) -> Vec<String> {
        let mut tests: Vec<String> = rules
            .iter()
            .flat_map(|rule| self.expand_tests(rule, &mut Vec::new()))
            .map(str::to_owned)
            .collect();
        tests.sort();
        tests.dedup();
        let forwarded: HashSet<&str> = tests
            .iter()
            .filter_map(|test| self.upstreams.get(test))
            .flatten()
            .map(String::as_str)
            .collect();
        tests.retain(|test| !(self.manual.contains(test) && forwarded.contains(test.as_str())));
        tests
    }

    fn expand_tests<'a>(&'a self, rule: &'a str, stack: &mut Vec<&'a str>) -> Vec<&'a str> {
        let Some(kind) = self.kinds.get(rule) else {
            return Vec::new();
        };
        if is_test_kind(kind) {
            return vec![rule];
        }
        if kind != "test_suite" || stack.contains(&rule) {
            return Vec::new();
        }
        stack.push(rule);
        let suite_tags = self.filter_tags.get(rule).map_or(&[][..], Vec::as_slice);
        let mut tests = Vec::new();
        for member in self.inputs.get(rule).into_iter().flatten() {
            for test in self.expand_tests(member, stack) {
                let tags = self.filter_tags.get(test).map_or(&[][..], Vec::as_slice);
                if suite_admits(suite_tags, tags) {
                    tests.push(test);
                }
            }
        }
        let _unused = stack.pop();
        tests
    }
}

fn suite_admits(suite_tags: &[String], tags: &[String]) -> bool {
    suite_tags
        .iter()
        .filter(|tag| tag.as_str() != "manual")
        .all(|tag| match tag.strip_prefix('-') {
            Some(excluded) => !tags.iter().any(|have| have == excluded),
            None => tags.iter().any(|have| have == tag),
        })
}
