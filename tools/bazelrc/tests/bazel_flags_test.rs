#[cfg(test)]
mod tests {
    use base64::Engine as _;
    use base64::engine::general_purpose::STANDARD;
    use dx_nested_core as nested;
    use dx_plan::resolve::fetch_options;
    use dx_testing::env_file;
    use prost::Message;
    use std::collections::BTreeSet;
    use std::sync::OnceLock;

    #[derive(Clone, PartialEq, Message)]
    struct FlagCollection {
        #[prost(message, repeated, tag = "1")]
        flag_infos: Vec<FlagInfo>,
    }

    #[derive(Clone, PartialEq, Message)]
    struct FlagInfo {
        #[prost(string, required, tag = "1")]
        name: String,
        #[prost(string, optional, tag = "11")]
        old_name: Option<String>,
        #[prost(string, optional, tag = "12")]
        deprecation_warning: Option<String>,
    }

    #[derive(Default)]
    struct Flags {
        names: BTreeSet<String>,
        deprecated: BTreeSet<String>,
    }

    fn holds(set: &BTreeSet<String>, flag: &str) -> bool {
        set.contains(flag)
            || flag
                .strip_prefix("no")
                .is_some_and(|positive| set.contains(positive))
    }

    fn bazel_flags() -> &'static Flags {
        static FLAGS: OnceLock<Flags> = OnceLock::new();
        FLAGS.get_or_init(read_bazel_flags)
    }

    fn read_bazel_flags() -> Flags {
        let case = nested::case("bazel_flags");
        case.write("MODULE.bazel", "module(name = \"bazel_flags\")\n");
        let run = case.bazel(&["help", "flags-as-proto"]);
        assert!(
            run.status.success(),
            "bazel help flags-as-proto: {}",
            run.combined()
        );
        let collection = STANDARD
            .decode(run.stdout.trim())
            .expect("bazel help flags-as-proto prints base64");
        let mut flags = Flags::default();
        let infos = FlagCollection::decode(collection.as_slice())
            .expect("bazel help flags-as-proto prints a flag collection")
            .flag_infos;
        for info in infos {
            if info.deprecation_warning.is_some() {
                flags.deprecated.extend([info.name.clone()]);
            }
            flags.deprecated.extend(info.old_name.clone());
            flags.names.extend(info.old_name);
            flags.names.extend([info.name]);
        }
        flags
    }

    fn native_flags(rc: &str) -> BTreeSet<String> {
        rc.lines()
            .map(str::trim)
            .filter(|line| !line.starts_with('#'))
            .flat_map(|line| line.split_whitespace().skip(1))
            .filter_map(|word| word.strip_prefix("--"))
            .filter(|flag| !flag.starts_with("//") && !flag.starts_with('@'))
            .map(|flag| {
                flag.split_once('=')
                    .map_or(flag, |(name, _)| name)
                    .to_owned()
            })
            .collect()
    }

    fn assert_current(source: &str, used: &BTreeSet<String>) {
        let flags = bazel_flags();
        let unknown: Vec<&String> = used
            .iter()
            .filter(|flag| !holds(&flags.names, flag))
            .collect();
        assert!(
            unknown.is_empty(),
            "{source} passes flags Bazel lacks: {unknown:?}"
        );
        let deprecated: Vec<&String> = used
            .iter()
            .filter(|flag| holds(&flags.deprecated, flag))
            .collect();
        assert!(
            deprecated.is_empty(),
            "{source} passes deprecated flags: {deprecated:?}"
        );
    }

    fn names(list: &[&str]) -> BTreeSet<String> {
        list.iter()
            .map(|flag| flag.trim_start_matches("--").to_owned())
            .collect()
    }

    #[test]
    fn the_preset_and_root_bazelrc_pass_only_current_bazel_flags() {
        let preset = dx_preset::render(dx_preset::DEFAULT_REPO);
        let root = dx_testing::read(&env_file("DX_ROOT_BAZELRC"));
        for (file, rc) in [(dx_preset::PRESET_FILE, preset), (".bazelrc", root)] {
            assert_current(file, &native_flags(&rc));
        }
    }

    #[test]
    fn the_flag_lists_dx_forwards_name_only_current_bazel_flags() {
        for (list, flags) in [
            (
                "fetch_options::REPOSITORY_OPTIONS",
                fetch_options::REPOSITORY_OPTIONS,
            ),
            (
                "fetch_options::MODULE_FETCH_OPTIONS",
                fetch_options::MODULE_FETCH_OPTIONS,
            ),
            ("dx_process::STARTUP_OPTIONS", dx_process::STARTUP_OPTIONS),
            (
                "dx_process::QUALIFIED_STARTUP_OPTIONS",
                dx_process::QUALIFIED_STARTUP_OPTIONS,
            ),
            (
                "dx_process::WORKFLOW_STARTUP_OPTS",
                dx_process::WORKFLOW_STARTUP_OPTS,
            ),
        ] {
            assert_current(list, &names(flags));
        }
    }

    #[test]
    fn info_finds_the_preset_platforms_in_the_main_module() {
        let case = nested::case("info_main_module_platform");
        case.write("MODULE.bazel", "module(name = \"rules_dx\")\n");
        case.write(
            "tools/platforms/BUILD.bazel",
            "[platform(name = name) for name in [\"host\", \"host_platform\", \"windows_msvc_host\", \"windows_mingw_host\", \"windows_x86_64\", \"windows_arm64\"]]\n",
        );
        let preset = dx_preset::render(dx_preset::DEFAULT_REPO);
        let platform_flags: Vec<String> = dx_preset::rendered_flag_lines(&preset)
            .into_iter()
            .filter(|line| {
                line.contains("@rules_dx//tools/platforms:")
                    || line.ends_with("--enable_platform_specific_config")
            })
            .collect();
        case.write(".bazelrc", &format!("{}\n", platform_flags.join("\n")));
        let run = case.bazel(&["info", "bazel-bin"]);
        assert!(
            run.status.success(),
            "bazel info bazel-bin: {}",
            run.combined()
        );
    }
}
