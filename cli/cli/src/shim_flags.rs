use std::path::Path;

use dx_plan::args::{BuildMode, Command};
use dx_plan::plan;
use dx_shim::spec::{Flags, Spec, VERB};

#[must_use]
#[inline]
pub fn own_build_flags() -> Flags {
    let options = vec![BuildMode::default_for(Command::Build).config_flag()];
    Flags::of_build(
        &dx_process::BazelHead::new(options, plan::shared_settings(VERB), Vec::new()).argv(VERB),
    )
}

#[must_use]
#[inline]
pub fn record(workspace: &Path) -> Option<String> {
    let spec = Spec::read(workspace).ok()?;
    spec.write_flags(workspace, &own_build_flags()).err()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn the_shim_builds_dx_with_the_flags_dx_itself_builds_with() {
        let scratch = dx_test_scratch::tempdir("dx-shim-flags-");
        let workspace = scratch.path();
        assert_eq!(record(workspace), None);
        assert!(!dx_path::state::local_dir(workspace).exists());
        let spec_file = workspace.join(dx_shim::spec::SPEC_FILE);
        fs::create_dir_all(spec_file.parent().expect("spec dir")).expect("spec dir");
        fs::write(
            &spec_file,
            r#"{"binary": "out/dx", "flags": "state/flags.json", "target": "//app:dx"}"#,
        )
        .expect("spec");
        assert_eq!(record(workspace), None);
        let spec = Spec::read(workspace).expect("spec");
        let flags = spec.flags(workspace).expect("flags");
        assert_eq!(flags, own_build_flags());
        let mut dx = dx_process::BazelHead::new(
            vec![BuildMode::default_for(Command::Build).config_flag()],
            plan::shared_settings(VERB),
            Vec::new(),
        )
        .argv(VERB);
        dx.push("//app:dx".to_owned());
        assert_eq!(dx.get(1..), Some(spec.build_args(&flags).as_slice()));
    }

    #[test]
    fn the_first_shim_build_has_the_options_dx_itself_builds_with() {
        let spec_file = dx_testing::env_file("DX_SHIM_SPEC");
        let spec: Spec =
            serde_json::from_slice(&fs::read(spec_file).expect("shim.json")).expect("spec");
        assert_eq!(spec.options, own_build_flags().options);
    }
}
