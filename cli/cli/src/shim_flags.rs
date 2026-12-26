use std::path::Path;

use dx_path::state::{quality_set_option, quality_set_path, read_quality_set};
use dx_plan::args::{BuildMode, Command};
use dx_plan::plan;
use dx_shim::spec::{Flags, Spec, VERB};

#[must_use]
#[inline]
pub fn own_build_flags(workspace: &Path) -> Flags {
    let mut options = vec![BuildMode::default_for(Command::Build).config_flag()];
    options.extend(
        read_quality_set(&quality_set_path(workspace))
            .map(|families| quality_set_option(&families)),
    );
    Flags::of_build(
        &dx_process::BazelHead::new(options, plan::shared_settings(VERB), Vec::new()).argv(VERB),
    )
}

#[must_use]
#[inline]
pub fn record(workspace: &Path) -> Option<String> {
    let spec = Spec::read(workspace).ok()?;
    spec.write_flags(workspace, &own_build_flags(workspace))
        .err()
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
        let set = quality_set_path(workspace);
        fs::create_dir_all(set.parent().expect("local dir")).expect("local dir");
        fs::write(&set, "rust,text\n").expect("set");
        assert_eq!(record(workspace), None);
        let spec = Spec::read(workspace).expect("spec");
        let flags = spec.flags(workspace).expect("flags");
        assert_eq!(flags, own_build_flags(workspace));
        let mut dx = dx_process::BazelHead::new(
            vec![
                BuildMode::default_for(Command::Build).config_flag(),
                quality_set_option("rust,text"),
            ],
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
        let scratch = dx_test_scratch::tempdir("dx-shim-flags-");
        assert_eq!(spec.options, own_build_flags(scratch.path()).options);
    }
}
