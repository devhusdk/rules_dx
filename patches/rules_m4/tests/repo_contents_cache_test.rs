//! `repo_contents_cache.patch` makes `m4_repository` mark itself reproducible, so the repository
//! contents cache keeps the GNU M4 source it downloads.

#[cfg(test)]
mod tests {
    const MARKER: &str = "return ctx.repo_metadata(reproducible = True)";

    fn marks_reproducible(source: &str) -> bool {
        matches!(
            (source.find(MARKER), source.find("m4_repository = repository_rule(")),
            (Some(returned), Some(declared)) if returned < declared
        )
    }

    #[test]
    fn m4_repository_is_reproducible() {
        let path = dx_testing::env_file("DX_M4_REPOSITORY_BZL");
        assert!(
            marks_reproducible(&dx_testing::read_text(&path)),
            "{} must return repo_metadata(reproducible = True) from the m4_repository implementation",
            path.display()
        );
    }

    #[test]
    fn marker_must_precede_the_rule_declaration() {
        assert!(marks_reproducible(
            "def _impl(ctx):\n    return ctx.repo_metadata(reproducible = True)\n\nm4_repository = repository_rule(\n"
        ));
        assert!(!marks_reproducible(
            "def _impl(ctx):\n    pass\n\nm4_repository = repository_rule(\n"
        ));
    }
}
