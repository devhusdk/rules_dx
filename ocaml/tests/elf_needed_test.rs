//! The OCaml tools built from source run on hosts without the toolchain's shared libraries.

#[cfg(test)]
#[cfg(target_os = "linux")]
mod tests {
    use std::fs;
    use std::path::Path;

    use dx_testing::env_file;

    const SHT_DYNAMIC: usize = 6;
    const DT_NEEDED: usize = 1;
    const DT_RPATH: usize = 15;
    const DT_RUNPATH: usize = 29;

    struct Dynamic {
        needed: Vec<String>,
        search_paths: Vec<String>,
    }

    // Reads a little-endian unsigned field of `len` bytes, 8 at most.
    fn field(bytes: &[u8], at: usize, len: usize) -> usize {
        let end = at.checked_add(len).expect("ELF field offset");
        let slice = bytes.get(at..end).expect("ELF field within the file");
        // Most significant byte first; rotating never loses bits for at most 8 bytes.
        let value = slice
            .iter()
            .rev()
            .fold(0u64, |acc, byte| acc.rotate_left(8) | u64::from(*byte));
        usize::try_from(value).expect("field fits in usize")
    }

    fn slice(bytes: &[u8], start: usize, size: usize) -> &[u8] {
        let end = start.checked_add(size).expect("ELF range");
        bytes.get(start..end).expect("ELF range within the file")
    }

    fn string_at(table: &[u8], offset: usize) -> String {
        let tail = table.get(offset..).expect("string within its table");
        let end = tail.iter().position(|byte| *byte == 0).expect("terminated");
        String::from_utf8_lossy(tail.get(..end).expect("string end")).into_owned()
    }

    // Both Linux hosts are little-endian 64-bit, so the section headers are read directly.
    fn dynamic(path: &Path) -> Dynamic {
        let bytes = fs::read(path).expect("tool is readable");
        assert_eq!(bytes.get(..4), Some(&b"\x7fELF"[..]), "{}", path.display());
        assert_eq!(bytes.get(4), Some(&2), "ELF64 expected: {}", path.display());
        assert_eq!(bytes.get(5), Some(&1), "little-endian: {}", path.display());
        let table = field(&bytes, 0x28, 8);
        let entry_size = field(&bytes, 0x3A, 2);
        let count = field(&bytes, 0x3C, 2);
        let section = |index: usize| {
            let offset = index.checked_mul(entry_size).expect("section offset");
            slice(
                &bytes,
                table.checked_add(offset).expect("section"),
                entry_size,
            )
        };
        let contents =
            |header: &[u8]| slice(&bytes, field(header, 0x18, 8), field(header, 0x20, 8));
        let header = (0..count)
            .map(section)
            .find(|header| field(header, 4, 4) == SHT_DYNAMIC)
            .unwrap_or_else(|| panic!("{} is not dynamically linked", path.display()));
        let strings = contents(section(field(header, 0x28, 4)));
        let mut found = Dynamic {
            needed: Vec::new(),
            search_paths: Vec::new(),
        };
        let (entries, _rest) = contents(header).as_chunks::<16>();
        for entry in entries {
            let name = || string_at(strings, field(entry, 8, 8));
            match field(entry, 0, 8) {
                DT_NEEDED => found.needed.push(name()),
                DT_RPATH | DT_RUNPATH => found.search_paths.push(name()),
                _ => {}
            }
        }
        found
    }

    fn assert_self_contained(variable: &str) {
        let path = env_file(variable);
        let found = dynamic(&path);
        assert!(
            found.needed.iter().all(|name| !name.contains("zstd")),
            "{} needs a host libzstd: {:?}",
            path.display(),
            found.needed
        );
        assert!(
            found.search_paths.is_empty(),
            "{} has an RPATH or RUNPATH: {:?}",
            path.display(),
            found.search_paths
        );
    }

    #[test]
    fn zanuda_links_zstd_statically() {
        assert_self_contained("ZANUDA");
    }

    #[test]
    fn bisect_driver_links_zstd_statically() {
        assert_self_contained("BISECT_DRIVER");
    }

    #[test]
    fn bisect_report_links_zstd_statically() {
        assert_self_contained("BISECT_REPORT");
    }
}
