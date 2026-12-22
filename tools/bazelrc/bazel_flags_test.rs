#[cfg(test)]
mod tests {
    use base64::Engine as _;
    use base64::engine::general_purpose::STANDARD;
    use dx_nested as nested;
    use dx_plan::resolve::selection;
    use dx_testing::env_file;
    use std::collections::BTreeSet;
    use std::sync::OnceLock;

    const FLAG_INFOS: u64 = 1;
    const NAME: u64 = 1;
    const OLD_NAME: u64 = 11;
    const DEPRECATION_WARNING: u64 = 12;

    const VARINT: u64 = 0;
    const FIXED64: u64 = 1;
    const LENGTH_DELIMITED: u64 = 2;
    const FIXED32: u64 = 5;

    fn varint(bytes: &[u8], at: &mut usize) -> u64 {
        let mut value = 0_u64;
        for shift in (0..64).step_by(7) {
            let byte = *bytes
                .get(*at)
                .unwrap_or_else(|| panic!("the flag proto ends inside a varint at byte {at}"));
            *at = at.saturating_add(1);
            value |= u64::from(byte & 0x7f) << shift;
            if byte & 0x80 == 0 {
                return value;
            }
        }
        panic!("the flag proto has a varint longer than 64 bits")
    }

    fn length_delimited(bytes: &[u8]) -> Vec<(u64, &[u8])> {
        let mut fields = Vec::new();
        let mut at = 0;
        while at < bytes.len() {
            let key = varint(bytes, &mut at);
            let skip = match key & 7 {
                VARINT => {
                    let _value = varint(bytes, &mut at);
                    0
                }
                FIXED64 => 8,
                FIXED32 => 4,
                LENGTH_DELIMITED => {
                    let len = usize::try_from(varint(bytes, &mut at)).expect("length fits usize");
                    let end = at.saturating_add(len);
                    let value = bytes
                        .get(at..end)
                        .unwrap_or_else(|| panic!("the flag proto field at byte {at} overruns"));
                    fields.push((key >> 3, value));
                    len
                }
                wire => panic!("the flag proto has wire type {wire}"),
            };
            at = at.saturating_add(skip);
        }
        fields
    }

    fn text(bytes: &[u8]) -> String {
        String::from_utf8(bytes.to_vec()).expect("flag proto strings are UTF-8")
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
        for (field, info) in length_delimited(&collection) {
            if field != FLAG_INFOS {
                continue;
            }
            let fields = length_delimited(info);
            let name = fields
                .iter()
                .find(|(number, _)| *number == NAME)
                .map(|(_, value)| text(value))
                .expect("every flag has a name");
            for (number, value) in fields {
                match number {
                    OLD_NAME => {
                        flags.names.extend([text(value)]);
                        flags.deprecated.extend([text(value)]);
                    }
                    DEPRECATION_WARNING => flags.deprecated.extend([name.clone()]),
                    _ => {}
                }
            }
            flags.names.extend([name]);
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
                "selection::REPOSITORY_OPTIONS",
                selection::REPOSITORY_OPTIONS,
            ),
            (
                "selection::QUERY_ONLY_OPTIONS",
                selection::QUERY_ONLY_OPTIONS,
            ),
            (
                "selection::MODULE_FETCH_OPTIONS",
                selection::MODULE_FETCH_OPTIONS,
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
}
