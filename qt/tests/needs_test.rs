//! Checks the pinned Qt library dependency tables against the shipped ELF files.

extern crate alloc;

#[cfg(test)]
mod tests {
    use alloc::collections::{BTreeMap, BTreeSet};
    use std::fs;
    use std::path::{Path, PathBuf};

    fn file_name(path: &str) -> &str {
        path.rsplit('/').next().unwrap_or(path)
    }

    fn le_field(bytes: &[u8], at: usize, width: usize) -> usize {
        let end = at.checked_add(width).expect("field end");
        bytes
            .get(at..end)
            .expect("field inside the file")
            .iter()
            .rev()
            .fold(0usize, |acc, &byte| {
                acc.saturating_mul(256).saturating_add(usize::from(byte))
            })
    }

    fn elf_needed(path: &Path) -> BTreeSet<String> {
        let bytes = fs::read(path).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
        assert_eq!(&bytes[..4], b"\x7fELF", "{}", path.display());
        let u16_at = |at: usize| le_field(&bytes, at, 2);
        let u32_at = |at: usize| le_field(&bytes, at, 4);
        let u64_at = |at: usize| le_field(&bytes, at, 8);
        let (table, size, count) = (u64_at(0x20), u16_at(0x36), u16_at(0x38));
        let headers: Vec<usize> = (0..count)
            .map(|index| table.saturating_add(index.saturating_mul(size)))
            .collect();
        let loads: Vec<(usize, usize, usize)> = headers
            .iter()
            .filter(|&&at| u32_at(at) == 1)
            .map(|&at| {
                (
                    u64_at(at.saturating_add(16)),
                    u64_at(at.saturating_add(8)),
                    u64_at(at.saturating_add(32)),
                )
            })
            .collect();
        let to_offset = |address: usize| {
            loads
                .iter()
                .find(|&&(base, _, length)| {
                    address >= base && address < base.saturating_add(length)
                })
                .map(|&(base, offset, _)| address.saturating_sub(base).saturating_add(offset))
                .expect("mapped address")
        };
        let dynamic = headers
            .iter()
            .find(|&&at| u32_at(at) == 2)
            .copied()
            .expect("dynamic segment");
        let (start, length) = (
            u64_at(dynamic.saturating_add(8)),
            u64_at(dynamic.saturating_add(32)),
        );
        let mut strings = 0usize;
        let mut names = Vec::new();
        for entry in (start..start.saturating_add(length)).step_by(16) {
            match u64_at(entry) {
                0 => break,
                1 => names.push(u64_at(entry.saturating_add(8))),
                5 => strings = to_offset(u64_at(entry.saturating_add(8))),
                _ => {}
            }
        }
        names
            .into_iter()
            .map(|name| {
                let from = strings.saturating_add(name);
                let end = bytes[from..]
                    .iter()
                    .position(|&byte| byte == 0)
                    .expect("NUL");
                String::from_utf8_lossy(&bytes[from..from.saturating_add(end)]).into_owned()
            })
            .collect()
    }

    fn pinned_needs(table: &str) -> BTreeMap<String, BTreeSet<String>> {
        let text = fs::read_to_string(dx_testing::env_file("DX_QT_NEEDS")).expect("needs tables");
        let tables: BTreeMap<String, BTreeMap<String, BTreeSet<String>>> =
            dx_testing::serde_json::from_str(&text).expect("needs JSON");
        tables.get(table).cloned().expect("table")
    }

    fn shared_objects(dir: &Path, found: &mut Vec<PathBuf>) {
        for entry in fs::read_dir(dir).expect("directory") {
            let path = entry.expect("entry").path();
            if path.is_dir() {
                shared_objects(&path, found);
            } else {
                found.push(path);
            }
        }
    }

    /// Returns the `name` directory of the one runfiles repository that ships it.
    fn tree(runfiles: &Path, name: &str) -> PathBuf {
        let found: Vec<PathBuf> = fs::read_dir(runfiles)
            .expect("runfiles")
            .map(|entry| entry.expect("entry").path().join(name))
            .filter(|path| path.is_dir())
            .collect();
        assert_eq!(found.len(), 1, "{name} in {found:?}");
        found.into_iter().next().expect("one tree")
    }

    #[test]
    fn the_pinned_dependency_tables_match_the_shipped_libraries() {
        let qmldir = dx_testing::env_file("DX_QT_QMLDIR_PATH");
        let runfiles = qmldir
            .ancestors()
            .nth(4)
            .expect("runfiles root")
            .to_path_buf();
        let lib = tree(&runfiles, "lib");
        let qml = tree(&runfiles, "qml");
        let plugins = tree(&runfiles, "plugins");
        let mut libraries = BTreeMap::new();
        for entry in fs::read_dir(&lib).expect("lib") {
            let path = entry.expect("entry").path();
            let name = file_name(&path.to_string_lossy()).to_owned();
            let suffix = name.rsplit_once(".so.").map(|(_, tail)| tail);
            if suffix.is_some_and(|tail| tail.chars().all(|digit| digit.is_ascii_digit())) {
                libraries.extend([(name, path)]);
            }
        }
        let known = |path: &Path| {
            elf_needed(path)
                .into_iter()
                .filter(|dep| libraries.contains_key(dep))
                .collect::<BTreeSet<_>>()
        };
        let want: BTreeMap<String, BTreeSet<String>> = libraries
            .iter()
            .map(|(name, path)| (name.clone(), known(path)))
            .collect();
        assert_eq!(pinned_needs("library"), want);

        let mut files = Vec::new();
        shared_objects(&qml, &mut files);
        let plugin_want: BTreeMap<String, BTreeSet<String>> = files
            .iter()
            .filter(|path| path.extension().is_some_and(|ext| ext == "so"))
            .map(|path| {
                let relative = path.strip_prefix(&qml).expect("below qml");
                (relative.to_string_lossy().into_owned(), known(path))
            })
            .collect();
        assert_eq!(pinned_needs("plugin"), plugin_want);

        let runtime_plugin_want: BTreeMap<String, BTreeSet<String>> = [
            "imageformats/libqgif.so",
            "imageformats/libqico.so",
            "imageformats/libqjpeg.so",
            "platforms/libqminimal.so",
            "platforms/libqoffscreen.so",
            "platforms/libqwayland.so",
            "platforms/libqxcb.so",
            "platformthemes/libqxdgdesktopportal.so",
            "tls/libqcertonlybackend.so",
            "tls/libqopensslbackend.so",
            "wayland-decoration-client/libbradient.so",
            "wayland-graphics-integration-client/libqt-plugin-wayland-egl.so",
            "wayland-shell-integration/libxdg-shell.so",
            "xcbglintegrations/libqxcb-egl-integration.so",
            "xcbglintegrations/libqxcb-glx-integration.so",
        ]
        .into_iter()
        .map(|name| (name.to_owned(), known(&plugins.join(name))))
        .collect();
        assert_eq!(pinned_needs("runtime_plugin"), runtime_plugin_want);
    }
}
