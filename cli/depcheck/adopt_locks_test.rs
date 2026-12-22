#[cfg(test)]
mod tests {
    use dx_testing::env_file;

    #[test]
    fn adopt_locks_consistent() {
        let bin = env_file("DX_DEPCHECK_BIN");
        for (ecosystem, manifest, lock) in [
            (
                "js",
                "DX_PRETTIER_FIXTURE_MANIFEST",
                "DX_PRETTIER_FIXTURE_LOCK",
            ),
            (
                "js",
                "DX_COMPONENT_FIXTURE_MANIFEST",
                "DX_COMPONENT_FIXTURE_LOCK",
            ),
            ("go", "DX_GO_MANIFEST", "DX_GO_LOCK"),
            ("ruby", "DX_RUBY_MANIFEST", "DX_RUBY_LOCK"),
            ("rust", "DX_RUST_MANIFEST", "DX_RUST_LOCK"),
            ("js", "DX_JS_MANIFEST", "DX_JS_LOCK"),
            ("python", "DX_PY_MANIFEST", "DX_PY_LOCK"),
        ] {
            let manifest = env_file(manifest);
            let lock = env_file(lock);
            let run = dx_testing::run(
                &bin,
                &[
                    "consistency",
                    "--ecosystem",
                    ecosystem,
                    "--manifest",
                    manifest.to_string_lossy().as_ref(),
                    "--lock",
                    lock.to_string_lossy().as_ref(),
                ],
                &[],
            )
            .expect("depcheck consistency must execute");
            assert!(
                run.status.success(),
                "{} and {} are inconsistent (repin the lock)\n{}",
                manifest.display(),
                lock.display(),
                run.combined()
            );
        }
    }
}
