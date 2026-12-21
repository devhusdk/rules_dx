#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use dx_testing::{env_file_ending, read};

    #[derive(Debug, PartialEq, Eq)]
    struct Build {
        archive: Vec<String>,
        compiler_id: String,
        compilers: BTreeSet<String>,
        tools_outside_the_toolchains: Vec<String>,
        unflagged_compiles: usize,
    }

    fn file_name(tool: &str) -> String {
        tool.rsplit('/').next().unwrap_or(tool).to_owned()
    }

    fn build(var: &str, name: &str) -> Build {
        let log = read(&env_file_ending(var, name));
        let lines: Vec<&str> = log.lines().collect();
        let root = lines
            .iter()
            .find_map(|line| line.strip_prefix("EXT_BUILD_ROOT="))
            .expect("the log lists EXT_BUILD_ROOT");
        let external = format!("{root}/external/");
        let commands: Vec<Vec<&str>> = lines
            .iter()
            .filter_map(|line| line.strip_prefix('['))
            .filter_map(|line| line.split_once("] "))
            .filter(|(progress, _)| {
                progress.split_once('/').is_some_and(|(done, total)| {
                    done.parse::<u32>().is_ok() && total.parse::<u32>().is_ok()
                })
            })
            .flat_map(|(_, step)| step.split(" && "))
            .map(|command| command.split_whitespace().collect::<Vec<_>>())
            .filter(|argv| argv.first().is_some_and(|tool| *tool != ":"))
            .collect();
        let compiles: Vec<&Vec<&str>> = commands
            .iter()
            .filter(|argv| argv.contains(&"-c"))
            .collect();
        Build {
            archive: commands
                .iter()
                .filter(|argv| !argv.contains(&"-c") && argv.contains(&"libz.a"))
                .filter(|argv| file_name(argv[0]) != "cmake")
                .flat_map(|argv| {
                    let mut head = vec![file_name(argv[0])];
                    head.extend(argv.iter().skip(1).take(2).map(|arg| (*arg).to_owned()));
                    head
                })
                .collect(),
            compiler_id: lines
                .iter()
                .find_map(|line| line.strip_prefix("-- The C compiler identification is "))
                .and_then(|id| id.split(' ').next())
                .unwrap_or_default()
                .to_owned(),
            compilers: compiles.iter().map(|argv| file_name(argv[0])).collect(),
            tools_outside_the_toolchains: commands
                .iter()
                .map(|argv| argv[0])
                .filter(|tool| !tool.starts_with(&external))
                .map(str::to_owned)
                .collect(),
            unflagged_compiles: compiles
                .iter()
                .filter(|argv| !argv.contains(&"-DDX_FOREIGN_CMAKE_FLAG=1"))
                .count(),
        }
    }

    fn expected(compiler_id: &str, compiler: &str, archiver: &str) -> Build {
        Build {
            archive: vec![archiver.to_owned(), "qcD".to_owned(), "libz.a".to_owned()],
            compiler_id: compiler_id.to_owned(),
            compilers: BTreeSet::from([compiler.to_owned()]),
            tools_outside_the_toolchains: Vec::new(),
            unflagged_compiles: 0,
        }
    }

    #[test]
    fn each_compiler_configures_fresh_and_builds_with_its_toolchain_and_flags() {
        assert_eq!(
            [
                build("DX_FOREIGN_CMAKE_LOG", "CMake.log"),
                build("DX_FOREIGN_CMAKE_LOG_GCC", "gcc_configure.log"),
            ],
            [
                expected("Clang", "clang", "llvm-ar"),
                expected("GNU", "gcc", "ar"),
            ]
        );
    }

    #[test]
    fn the_generated_zconf_header_is_installed() {
        let path = env_file_ending("DX_FOREIGN_CMAKE_INCLUDE", "include").join("zconf.h");
        let text = read(&path);
        let lines: Vec<&str> = text.lines().collect();
        assert!(lines.contains(&"#define HAVE_UNISTD_H 1"), "{text}");
        assert!(lines.contains(&"/* #undef Z_PREFIX */"), "{text}");
        assert!(
            !lines.iter().any(|line| line.starts_with("#cmakedefine")),
            "{text}"
        );
    }
}
