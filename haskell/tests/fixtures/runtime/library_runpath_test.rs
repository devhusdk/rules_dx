#[cfg(test)]
mod tests {
    use dx_testing::env_file_ending;
    use dx_testing_artifacts::elf;

    #[test]
    fn shared_library_finds_its_dependencies_relative_to_itself() {
        let path = env_file_ending("LIBRARY", ".so");
        let found =
            elf::dynamic(&path).unwrap_or_else(|| panic!("{} is not an ELF file", path.display()));
        assert_eq!(found.rpath, Vec::<String>::new());
        assert!(
            !found.runpath.is_empty(),
            "{} has no RUNPATH",
            path.display()
        );
        let absolute: Vec<&String> = found
            .runpath
            .iter()
            .filter(|entry| !entry.starts_with("$ORIGIN"))
            .collect();
        assert_eq!(
            absolute,
            Vec::<&String>::new(),
            "{} names a directory of the machine that linked it",
            path.display()
        );
    }
}
