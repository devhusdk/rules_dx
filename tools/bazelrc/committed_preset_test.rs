#[cfg(test)]
mod tests {
    use dx_testing::env_file;

    #[test]
    fn the_committed_root_preset_starts_with_the_rendered_preset() {
        let committed = dx_testing::read(&env_file("DX_COMMITTED_PRESET"));
        let rendered = dx_preset::render_with(dx_preset::DEFAULT_REPO, Some(true));
        if committed.starts_with(&rendered) {
            return;
        }
        let first_difference = rendered
            .lines()
            .zip(committed.lines())
            .enumerate()
            .find(|(_, (want, got))| want != got)
            .map_or_else(
                || "the committed file ends before the rendered preset".to_owned(),
                |(index, (want, got))| {
                    format!(
                        "line {}: want {want:?}, got {got:?}",
                        index.saturating_add(1)
                    )
                },
            );
        panic!(
            "{} differs from its generator, run dx generate instead of editing it; {first_difference}",
            dx_preset::PRESET_FILE
        );
    }
}
