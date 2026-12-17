use super::records::is_test_kind;
use super::scope::Scopes;
use super::{Reached, RuleGraph};
use crate::args::{TagFilter, takes_coverage};
use std::collections::HashSet;

impl RuleGraph {
    #[must_use]
    #[inline]
    pub fn admits_any(&self, tests: &[String], filter: &TagFilter) -> bool {
        tests.iter().any(|test| {
            self.test_tags
                .get(test)
                .is_none_or(|tags| filter.admits(tags))
        })
    }

    #[must_use]
    #[inline]
    pub fn affected_tests<'a>(
        &'a self,
        seeds: impl Into<Scopes<'a>>,
        rules: &[String],
    ) -> Vec<String> {
        let seeds = seeds.into();
        let reached = self.reach(seeds);
        self.collect_tests(rules, Some(&Reached { reached, seeds }))
    }

    fn collect_tests(&self, rules: &[String], reached: Option<&Reached<'_>>) -> Vec<String> {
        let mut tests: Vec<String> = rules
            .iter()
            .flat_map(|rule| self.expand_tests(rule, reached, &mut Vec::new()))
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

    #[must_use]
    #[inline]
    pub fn coverage_split(&self, tests: &[String]) -> (Vec<String>, Vec<String>) {
        tests.iter().cloned().partition(|test| {
            self.test_tags
                .get(test)
                .is_none_or(|tags| takes_coverage(tags))
        })
    }

    pub(super) fn expand_tests<'a>(
        &'a self,
        rule: &'a str,
        reached: Option<&Reached<'_>>,
        stack: &mut Vec<&'a str>,
    ) -> Vec<&'a str> {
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
        let reached = reached.filter(|reached| !reached.seeds.contains(rule));
        let suite_tags = self.filter_tags.get(rule).map_or(&[][..], Vec::as_slice);
        let mut tests = Vec::new();
        let members = self.inputs.get(rule).into_iter().flatten();
        for member in members
            .filter(|member| reached.is_none_or(|reached| reached.reached.contains(&***member)))
        {
            for test in self.expand_tests(member, reached, stack) {
                let tags = self.filter_tags.get(test).map_or(&[][..], Vec::as_slice);
                if suite_admits(suite_tags, tags) {
                    tests.push(test);
                }
            }
        }
        let _unused = stack.pop();
        tests
    }

    #[must_use]
    #[inline]
    pub fn tests_of(&self, rules: &[String]) -> Vec<String> {
        self.collect_tests(rules, None)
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
