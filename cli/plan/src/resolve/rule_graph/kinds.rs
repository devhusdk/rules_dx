use super::RuleGraph;
use crate::resolve::ResolveError;
use crate::resolve::exclude::covered;

impl RuleGraph {
    #[inline]
    pub fn target_of_kind(
        &self,
        class: &str,
        excluded: &[String],
    ) -> Result<Option<&str>, ResolveError> {
        let found = self
            .kinds
            .iter()
            .filter(|(name, kind)| *kind == class && !covered(excluded, name))
            .map(|(name, _)| name.as_str())
            .min();
        if found.is_none() {
            self.require_scope(excluded)?;
        }
        Ok(found)
    }
}
