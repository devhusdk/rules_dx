#[cfg(test)]
mod tests {
    use dx_testing::env_file;
    use std::fs;

    #[test]
    fn devcontainer_parity() {
        let expected = env_file("DX_DEVCONTAINER_EXPECTED");
        let planned = dx_adopt::scaffold::plan_init_files("parity")
            .expect("init plan")
            .into_iter()
            .find(|file| file.path == ".devcontainer/devcontainer.json")
            .expect("dx init scaffolds a devcontainer.json");

        let scratch = dx_test_scratch::tempdir("devcontainer-parity-");
        let actual = scratch.path().join("devcontainer.json");
        fs::write(&actual, planned.content).expect("write the scaffold");
        dx_testing::assert_valid_json(&actual).expect("scaffolded devcontainer.json");
        dx_testing::snapshot_diff(&expected, &actual, Some(".devcontainer/devcontainer.json"))
            .expect("devcontainer parity snapshot");
    }
}
