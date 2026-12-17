use super::RuleGraph;

impl RuleGraph {
    pub(super) fn is_kind(&self, rule: &str, kind: &str) -> bool {
        self.kinds.get(rule).is_some_and(|class| class == kind)
    }
}
